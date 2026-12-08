//! DAG scheduler with a dynamic ready queue.
//!
//! Each node is dispatched as soon as its dependencies finish, up to the concurrency cap. The
//! scheduler persists the per-node state and halts dispatch on a failure, a pause, a stop or a
//! gate; whatever is already in flight finishes. It accepts all the pieces of a combination:
//! fan-outs, instruments, mutation, experiments, structures and deliverables.

pub(super) mod error;

use super::control::Control;
use super::growth;
use super::logs::runs;
use super::persistence::modify;
use super::read::approved_plan;
use super::snapshots::snapshot;
use super::types::{
    BaselineFailure, Environment as EnvironmentHalt, Gate, Halt, QuestionCause, Stoppage,
};
use super::verification::{forget_baselines, measure_start, verify_pending_baselines};
use crate::baselines;
use crate::decisions as decisions_engine;
use orquesta_core::JobId;
use orquesta_core::paths::Project;
use orquesta_domain::baselines::Outcome;
use orquesta_domain::combination::{Combination, StepKind};
use orquesta_domain::dag::Graph;
use orquesta_domain::run::Run;
use orquesta_domain::{decisions, roles};
use orquesta_env::environment::Environment;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread::Scope;
use std::time::Duration;

struct NodeOutcome {
    run: Result<Run, Halt>,
    request: Option<growth::Request>,
    unchanged: bool,
}

mod apply_growth;
mod executor;
mod planner;
mod processing;
mod support;
mod validation;

use super::progress::{DagState, NodeState, all_done, keep_only_retained, waits_for_questions};
use super::read::is_writer;
use apply_growth::finish_pending;
use orquesta_core::{Discard, Discardable, Text};
use planner::{Events, HaltReason, RunState};
use support::{
    baseline_agents, persist, persist_with, skip_instrument, steps_with_questions, unchanged_of,
};

/// What does not change during a run: the root, the job, the approved plan and the control.
#[derive(Clone, Copy)]
pub(super) struct DagEnv<'a> {
    pub root: &'a Path,
    pub id: &'a JobId,
    pub c: &'a Combination,
    pub approved: &'a [u8],
    pub control: &'a Control,
    pub catalog: &'a [roles::Role],
    pub environment: &'a Environment,
}

/// Runs an already approved DAG plan with a **dynamic ready queue**: each node that becomes free
/// is dispatched as soon as its dependencies finish, without waiting for the independent branches.
/// It respects the cap, the global halt on failure/pause, and the gates. The state and the marks
/// stay in the job so it can resume.
pub(super) fn run_dag(
    owner: &orquesta_core::Owner,
    dag_env: &DagEnv<'_>,
    total: &mut Run,
) -> Result<bool, Halt> {
    let mut driver = Loop::new(owner, dag_env)?;
    if driver.active_baselines {
        let e = dag_env;
        measure_start(
            owner,
            e.root,
            e.id,
            e.c,
            &driver.state,
            &e.environment.origin,
        )
        .map_err(Halt::failure)?;
    }
    let (tx, rx) = mpsc::channel::<(usize, NodeOutcome)>();
    let end = std::thread::scope(|s| -> Result<bool, Halt> {
        let mut failure = None;
        loop {
            let step = driver
                .round_start()
                .and_then(|()| driver.verify_baselines(owner, total))
                .and_then(|()| driver.dispatch(owner, s, &tx));
            if let Err(f) = step {
                failure = Some(f);
                break;
            }
            if driver.in_flight == 0 {
                match driver.none_ready(owner, total) {
                    Ok(Round::FollowUp) => continue,
                    Ok(Round::Finish) => break,
                    Ok(Round::End) => return Ok(true),
                    Err(f) => {
                        failure = Some(f);
                        break;
                    }
                }
            }
            match driver.wait(&rx) {
                Ok((i, node)) => {
                    if let Err(f) = driver.process(owner, i, node, total) {
                        failure = Some(f);
                        break;
                    }
                }
                Err(f) => {
                    failure = Some(f);
                    break;
                }
            }
        }
        let Some(f) = failure else {
            return Ok(false);
        };
        // On error, dispatch stops, but what is already in flight finishes: its results must be read
        // and stored in the state before the error is returned.
        while driver.in_flight > 0 {
            match rx.recv().discard(Discard::Cleanup) {
                Some((i, node)) => {
                    // ignored: the run is aborting; the original error wins and the node is not reused
                    driver
                        .process(owner, i, node, total)
                        .ignore(Discard::Cleanup);
                }
                None => break,
            }
        }
        // ignored: the run is aborting; the original error is not overwritten
        persist(owner, driver.env.root, driver.env.id, &driver.state).ignore(Discard::Cleanup);
        Err(f)
    })?;
    if end {
        return Ok(false);
    }
    driver.finish(owner, total)
}

/// What one round left with no nodes in flight.
enum Round {
    FollowUp,
    Finish,
    End,
}

/// Everything the loop needs between rounds. The context is copied (it is only references); the
/// executor of each node does not borrow this struct.
struct Loop<'a> {
    env: DagEnv<'a>,
    d: PathBuf,
    graph: Graph,
    state: DagState,
    author: Option<String>,
    cap: usize,
    totals_by_session: BTreeMap<String, f64>,
    run_state: RunState,
    events: Events,
    /// A growth alone already rewrote `combination.yaml` and the approved one. It is kept apart from
    /// the halt reason (which may be a higher-priority failure) so it is not confused with an
    /// external edit of the plan.
    grew_applied: bool,
    /// An external edit of the plan was seen. It is kept apart from the halt reason: a higher-priority
    /// pause cannot erase that the plan changed while a step was running, because that decides
    /// whether its growth request is discarded.
    combination_changed: bool,
    in_flight: usize,
    active: BTreeSet<usize>,
    current: Combination,
    snapshot_before: Option<BTreeMap<String, u64>>,
    active_baselines: bool,
}

impl<'a> Loop<'a> {
    fn new(owner: &orquesta_core::Owner, ctx: &DagEnv<'a>) -> Result<Self, Halt> {
        let DagEnv {
            root,
            id,
            c,
            control,
            ..
        } = *ctx;
        let graph = c.graph().clone();
        if !graph.errors.is_empty() {
            return Err(crate::job::dag_run::error::Error::DagInvalid {
                id: id.to_string(),
                errors: graph
                    .errors
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("; "),
            }
            .into());
        }
        let d = Project::new(root).job(id).dir();
        let verifies = baselines::read(root)?.is_some_and(|b| b.verifies());
        if !verifies {
            forget_baselines(owner, root, id)?;
        }
        // A job that requires verification keeps the writers' baselines pending even when the project
        // declares none: `verify_pending_baselines` then pauses it with the reason.
        let active_baselines = verifies || crate::job::read::load(root, id)?.require_verification;
        let state = crate::store::read(&Project::new(root).job(id))
            .map_err(Halt::failure)?
            .progress
            .dag
            .on_resume(c);
        let author = c
            .steps()
            .iter()
            .find(|p| p.is_author())
            .map(|p| p.name.clone());
        // If the job lost the author's session, the per-node state keeps it.
        if let Some(name) = author.as_ref()
            && let Some(n) = state.nodes.get(name)
            && n.state == NodeState::Done
        {
            let session = n.session.clone().unwrap_or_default();
            modify(owner, root, id, |t| {
                if t.author_session.is_empty() {
                    t.author_session = session;
                }
                Ok(())
            })?;
        }
        crate::job::progress::save_alone(owner, &state, &Project::new(root).job(id))?;
        // Each step's own cost comes from what its session grew since the last run.
        let totals_by_session = runs(root, id)
            .into_iter()
            .filter_map(|(_, c)| Some((c.session?, c.session_cost?)))
            .collect();
        Ok(Loop {
            env: *ctx,
            d,
            graph,
            state,
            author,
            cap: control.cap.max(1),
            totals_by_session,
            run_state: RunState::Dispatching,
            events: Events::default(),
            grew_applied: false,
            combination_changed: false,
            in_flight: 0,
            active: BTreeSet::new(),
            current: c.clone(),
            snapshot_before: None,
            active_baselines,
        })
    }

    /// Reads the round's events: pause/stop, combination changed, and questions that block.
    /// If the draft is no longer the approved one. Missing or unreadable counts as a change: it is
    /// the safe side (nothing new is dispatched), and it is a decision, not a swallowed error.
    fn plan_changed(&self) -> bool {
        let t = Project::new(self.env.root).job(self.env.id);
        match crate::store::plan(&t, crate::store::Plan::Draft).discard(Discard::SafeSide) {
            Some(Some(current)) => current.as_bytes() != self.env.approved,
            Some(None) | None => true,
        }
    }

    fn round_start(&mut self) -> Result<(), Halt> {
        if self.env.control.stopped() || self.env.control.paused() {
            self.run_state.halt(HaltReason::Stop);
        }
        // Recalculated on each round: what the person decides while it runs releases right away.
        let with_questions =
            steps_with_questions(self.env.root, self.env.id).map_err(Halt::failure)?;
        // Editing the plan while it runs cannot mix two versions: what is already in flight is left to
        // finish, and no new node is dispatched. An applied growth rewrote the plan and the approved
        // one, so in the meantime it does not count as an external edit.
        if !self.grew_applied && !self.combination_changed && self.plan_changed() {
            self.combination_changed = true;
        }
        let events = Events {
            stop: false,
            combination_changed: self.combination_changed,
            grew: self.grew_applied,
            with_questions,
        };
        events.apply(&mut self.run_state);
        self.events = events;
        Ok(())
    }

    /// The baselines of a batch wait until no writer is left in flight: measuring a tree that is
    /// still being written is not the fault of any of the steps that touched it.
    fn verify_baselines(
        &mut self,
        owner: &orquesta_core::Owner,
        total: &mut Run,
    ) -> Result<(), Halt> {
        if !planner::should_verify_baselines(&self.run_state, &self.state, self.in_flight) {
            return Ok(());
        }
        let verified = baseline_agents(
            owner,
            self.env.root,
            self.env.id,
            self.env.c,
            self.env.catalog,
            &self.state,
        )
        .and_then(|agents| {
            verify_pending_baselines(
                self.env.root,
                self.env.id,
                &mut *total,
                &agents,
                self.snapshot_before.as_ref(),
                self.env.environment,
            )
        });
        match verified {
            Ok((outcome, failure)) => {
                if let Some(reason) = outcome.reason().cloned() {
                    let failure = failure
                        .map_or(BaselineFailure::Remembered { reason }, |failure| {
                            BaselineFailure::Measured(Box::new(failure))
                        });
                    self.run_state.halt(HaltReason::BaselinesFailed(
                        if matches!(outcome, Outcome::CouldNot { .. }) {
                            Halt::Stopped(Stoppage::Environment(EnvironmentHalt::Baselines {
                                failure,
                            }))
                        } else {
                            Halt::Stopped(Stoppage::Gate(Gate::Baselines { failure }))
                        },
                    ));
                } else {
                    self.state.pending_baselines.clear();
                }
                self.snapshot_before = None;
            }
            Err(e) => {
                self.run_state
                    .halt(HaltReason::BaselinesFailed(Halt::failure(e)));
                self.snapshot_before = None;
            }
        }
        persist(owner, self.env.root, self.env.id, &self.state)
    }

    /// Hands out ready nodes while there is no halt. A ready gate halts everything: no other node is
    /// dispatched, even if it is independent. What is already in flight finishes.
    fn dispatch<'scope>(
        &mut self,
        owner: &'scope orquesta_core::Owner,
        s: &'scope Scope<'scope, '_>,
        tx: &Sender<(usize, NodeOutcome)>,
    ) -> Result<(), Halt>
    where
        'a: 'scope,
    {
        if !self.run_state.dispatching() {
            return Ok(());
        }
        loop {
            if !self.run_state.dispatching() {
                break;
            }
            let ready_nodes = planner::ready_of(
                self.env.c,
                &self.graph,
                &self.state,
                &self.active,
                &self.events,
            );
            if let Some(g) = planner::gate_ready(self.env.c, &ready_nodes) {
                self.run_state.halt(HaltReason::Gate(g));
                self.state.wait = Some(self.env.c.steps()[g].name.clone());
                break;
            }
            // With pending baselines, no new writer is dispatched: only reads.
            let with_pending_baselines = !self.state.pending_baselines.is_empty();
            let Some(i) = planner::choose(self.env.c, &ready_nodes, with_pending_baselines) else {
                break;
            };
            let decl = &self.env.c.steps()[i];
            if matches!(decl.kind, StepKind::Instrument { .. }) {
                match skip_instrument(
                    owner,
                    self.env.root,
                    self.env.id,
                    &self.d,
                    (self.env.c, decl),
                    &mut self.state,
                ) {
                    Ok(true) => continue,
                    Ok(false) => {}
                    Err(f) => {
                        if let Some(n) = self.state.nodes.get_mut(&decl.name) {
                            n.state = NodeState::Failed;
                            n.reason = Some(orquesta_core::Text::of(&f));
                        }
                        self.run_state.halt(HaltReason::Failure(i, f));
                        break;
                    }
                }
            }
            if self.in_flight >= self.cap {
                break;
            }
            if self.active_baselines
                && self.snapshot_before.is_none()
                && decl.is_authoring()
                && is_writer(decl)
            {
                self.snapshot_before = snapshot(self.env.root, &[]).discard(Discard::SafeSide);
            }
            if !self.launch(owner, s, tx, i) {
                break;
            }
            if self.in_flight >= self.cap {
                break;
            }
        }
        Ok(())
    }

    /// Prepares node `i` and sends it to its thread. If the preparation fails, the node is marked
    /// failed and the halt cuts the dispatch: returns `false`.
    fn launch<'scope>(
        &mut self,
        owner: &'scope orquesta_core::Owner,
        s: &'scope Scope<'scope, '_>,
        tx: &Sender<(usize, NodeOutcome)>,
        i: usize,
    ) -> bool
    where
        'a: 'scope,
    {
        let decl = &self.env.c.steps()[i];
        let prepared = match executor::prepare(
            owner,
            executor::Entry {
                root: self.env.root,
                id: self.env.id,
                c: self.env.c,
                i,
                catalog: self.env.catalog,
                active: &self.active,
            },
        ) {
            Ok(p) => p,
            Err(e) => {
                if let Some(n) = self.state.nodes.get_mut(&decl.name) {
                    n.state = NodeState::Failed;
                    n.reason = Some(orquesta_core::Text::of(&e));
                }
                self.run_state
                    .halt(HaltReason::Failure(i, Halt::failure(e)));
                return false;
            }
        };
        let root = self.env.root;
        let id = self.env.id;
        let c = self.env.c;
        let control = self.env.control;
        let environment = self.env.environment;
        let tx_env = tx.clone();
        s.spawn(move || {
            let assignment = executor::Assignment {
                root,
                id,
                c,
                decl,
                step: &prepared.step,
                log: prepared.log.as_deref(),
                control,
                environment,
                started: &prepared.started,
                previous_alone: prepared.previous_alone,
                with_max_cost: prepared.with_max_cost,
            };
            let node = executor::execute(owner, &assignment);
            // ignored: the receiver is gone; there is no one left to deliver the result to
            tx_env.send((i, node)).ignore(Discard::Cleanup);
        });
        self.in_flight += 1;
        self.active.insert(i);
        true
    }

    /// When nothing is left in flight: closes pending items, detects halts, and decides whether the
    /// run has finished or must look again.
    fn none_ready(&mut self, owner: &orquesta_core::Owner, total: &mut Run) -> Result<Round, Halt> {
        if !self.run_state.dispatching() {
            return Ok(Round::Finish);
        }
        let has_pending = !growth::read_pending(self.env.root, self.env.id)
            .map_err(Halt::failure)?
            .is_empty();
        if has_pending
            && (all_done(self.env.c, &self.state) || keep_only_retained(self.env.c, &self.state))
        {
            match finish_pending(
                owner,
                self.env.root,
                self.env.id,
                self.env.c,
                &mut self.state,
                &self.d,
            ) {
                Ok(Some(message)) => {
                    total.notes.push(message);
                    return Ok(Round::End);
                }
                Ok(None) => {
                    if !all_done(self.env.c, &self.state) {
                        return Ok(Round::FollowUp);
                    }
                }
                Err(f) => return Err(f),
            }
        }
        if all_done(self.env.c, &self.state) {
            return Ok(Round::Finish);
        }
        let pending: Vec<String> = self
            .env
            .c
            .steps()
            .iter()
            .filter(|p| self.state.nodes.get(&p.name).map(|n| n.state) != Some(NodeState::Done))
            .map(|p| p.name.clone())
            .collect();
        // What waits for a decision from the person halts the job: it still has to run.
        let retained: Vec<&String> = pending
            .iter()
            .filter(|p| !self.expected_of(p).is_empty())
            .collect();
        if !retained.is_empty() {
            let steps: BTreeSet<&String> =
                retained.iter().flat_map(|p| self.expected_of(p)).collect();
            // ponytail: re-reads decisions only when halting, to name the ids.
            let approved = approved_plan(self.env.root, self.env.id).map_err(Halt::failure)?;
            let ids: Vec<String> = decisions_engine::current(self.env.root, self.env.id)
                .discard(Discard::View)
                .unwrap_or_default()
                .into_iter()
                .filter(|x| steps.contains(&x.step) && decisions::blocks(x, approved.as_ref()))
                .map(|x| x.id)
                .collect();
            let cause = QuestionCause::Waiting {
                ids: ids.join(", "),
                retained: retained.iter().map(|s| s.to_string()).collect(),
            };
            let reason = Text::of(&cause);
            persist_with(owner, self.env.root, self.env.id, &self.state, |t| {
                t.halt(reason)
            })?;
            return Err(Halt::question(cause));
        }
        Err(crate::job::dag_run::error::Error::DagNoneReady {
            id: self.env.id.to_string(),
            pending: pending.join(", "),
        }
        .into())
    }

    /// The steps `p` depends on that left a blocking question: `p` waits for them.
    fn expected_of(&self, p: &str) -> Vec<&String> {
        if !waits_for_questions(p) {
            return vec![];
        }
        self.graph
            .dependencies
            .get(p)
            .into_iter()
            .flatten()
            .filter(|d| self.events.with_questions.contains(*d))
            .collect()
    }

    /// Waits for a node, but checks pause and stop on each round: it does not block until the slowest
    /// one finishes. What is already in flight is not killed, as before.
    fn wait(
        &mut self,
        rx: &mpsc::Receiver<(usize, NodeOutcome)>,
    ) -> Result<(usize, NodeOutcome), Halt> {
        loop {
            match rx.recv_timeout(Duration::from_millis(500)) {
                Ok(node) => return Ok(node),
                Err(RecvTimeoutError::Timeout) => {
                    if self.env.control.stopped() || self.env.control.paused() {
                        self.run_state.halt(HaltReason::Stop);
                    }
                }
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(crate::job::dag_run::error::Error::DagWithoutThreads {
                        id: self.env.id.to_string(),
                    }
                    .into());
                }
            }
        }
    }
}
