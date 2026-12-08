//! How each node that comes back from its thread is processed: success, failure, and the stage the run closes with.

use super::super::approval::save_output;
use super::super::growth;
use super::super::logs::last_step_log;
use super::super::logs::step_rejection;
use super::super::persistence::transaction;
use super::super::progress::step_fingerprint;
use super::super::progress::{NodeState, all_done, started_of};
use super::super::questions::{answer_delegated, apply_discovery, return_to_person};
use super::super::read::is_writer;
use super::super::snapshots::save_changes;
use super::super::types::{CombinationChanged, Gate, Halt, PauseCause, Stoppage};
use super::apply_growth::{GrowthAloneInputs, apply_growth_alone, discard_request};
use super::planner::{HaltReason, RunState};
use super::support::{persist, persist_in, persist_with};
use super::{Loop, NodeOutcome};
use crate::decisions as decisions_engine;
use orquesta_core::file::write_atomic;
use orquesta_core::paths::Project;
use orquesta_core::{Discard, Discardable, Locale, Text};
use orquesta_domain::combination::{self, StepKind};
use orquesta_domain::job::Job;
use orquesta_domain::run::{Run, StepRun};

impl<'a> Loop<'a> {
    pub(super) fn process(
        &mut self,
        owner: &orquesta_core::Owner,
        i: usize,
        node: NodeOutcome,
        total: &mut Run,
    ) -> Result<(), Halt> {
        self.in_flight -= 1;
        self.active.remove(&i);
        let decl = &self.env.c.steps()[i];
        if node.run.as_ref().discard(Discard::NotTheShape).is_some() {
            self.process_success(owner, (i, decl), node, total)
        } else {
            let f = node
                .run
                .expect_err("procesar_fallo solo recibe corridas fallidas");
            self.process_failure(owner, (i, decl), f)
        }
    }

    fn process_success(
        &mut self,
        owner: &orquesta_core::Owner,
        (i, decl): (usize, &combination::Step),
        node: NodeOutcome,
        total: &mut Run,
    ) -> Result<(), Halt> {
        let NodeOutcome {
            run,
            request,
            unchanged,
        } = node;
        let Some(mut run) = run.discard(Discard::NotTheShape) else {
            unreachable!("procesar_exito solo recibe corridas buenas");
        };
        let root = self.env.root;
        let id = self.env.id;
        if let (Some(session), Some(session_total)) = (run.session.clone(), run.session_cost) {
            let before = self
                .totals_by_session
                .insert(session, session_total)
                .unwrap_or(0.0);
            run.cost_usd = (session_total - before).max(0.0);
        }
        total.steps.push(StepRun {
            name: decl.name.clone(),
            run: run.clone(),
        });
        if !self.discovery_and_delegated(owner, i, decl, total)? {
            return Ok(());
        }
        if let Err(f) = save_output(root, id, decl) {
            if let Some(n) = self.state.nodes.get_mut(&decl.name) {
                n.state = NodeState::Failed;
                n.reason = Some(orquesta_core::Text::new(
                    "could not close the step's output",
                    "no se pudo cerrar la salida del paso",
                ));
            }
            self.run_state.halt(HaltReason::Failure(i, f));
            return persist(owner, root, id, &self.state);
        }
        if !run.rejections.is_empty() {
            let r = step_rejection(&Project::new(root).job(id), &decl.name);
            write_atomic(
                // ignored: the evidence is best-effort; the permissions halt takes precedence
                &r,
                &format!("paso `{}`: {}\n", decl.name, run.rejections.join("\n")),
            )
            .ignore(Discard::Accessory);
            let reason = Gate::PermissionsRejected {
                name: decl.name.clone(),
                id: id.to_string(),
                count: run.rejections.len(),
                detail: run.rejections.clone(),
            };
            if let Some(n) = self.state.nodes.get_mut(&decl.name) {
                n.state = NodeState::Failed;
                n.reason = Some(orquesta_core::Text::new(
                    "permissions rejected",
                    "permisos rechazados",
                ));
            }
            self.run_state.halt(HaltReason::Failure(
                i,
                Halt::Stopped(Stoppage::Gate(reason)),
            ));
            return persist(owner, root, id, &self.state);
        }
        self.close_success(owner, decl, &run, request, unchanged, total)
    }

    /// What an author step leaves resolved before it is considered done: discovered questions and
    /// decisions that the person had delegated. Returns `false` if the node was left failed.
    fn discovery_and_delegated(
        &mut self,
        owner: &orquesta_core::Owner,
        i: usize,
        decl: &combination::Step,
        total: &mut Run,
    ) -> Result<bool, Halt> {
        let root = self.env.root;
        let id = self.env.id;
        if let Some(n) = decl.name.strip_prefix("discover-q-") {
            let pid = format!("Q-{n}");
            if let Err(e) = apply_discovery(owner, root, id, &pid) {
                // Without this the question would stay pending discovery forever: the step is done and
                // nobody else takes it out.
                return_to_person(
                    owner,
                    // ignored: the step already failed; returning the question does not change the error
                    root,
                    id,
                    &pid,
                    None,
                    format!("could not apply the findings: {e}"),
                )
                .ignore(Discard::Accessory);
                total.notes.push(orquesta_core::Text::of(&e));
            }
        }
        if !decl.is_authoring() {
            return Ok(true);
        }
        if let Some(m) =
            decisions_engine::marks_without_assumption(root, id).discard(Discard::Accessory)
            && !m.is_empty()
        {
            total.notes.push(orquesta_core::Text::new(
                format!(
                    "step `{}`: SUPUESTO marks the person did not choose: {}",
                    decl.name,
                    m.join("; ")
                ),
                format!(
                    "paso `{}`: marcas SUPUESTO que la persona no eligió: {}",
                    decl.name,
                    m.join("; ")
                ),
            ));
        }
        let questions = Project::new(root).job(id).questions(&decl.name);
        if let Err(e) = answer_delegated(owner, root, id, &decl.name, &questions) {
            if let Some(n) = self.state.nodes.get_mut(&decl.name) {
                n.state = NodeState::Failed;
                n.reason = Some(orquesta_core::Text::of(&e));
            }
            self.run_state
                .halt(HaltReason::Failure(i, Halt::failure(e)));
            persist(owner, root, id, &self.state)?;
            return Ok(false);
        }
        Ok(true)
    }

    /// Marks the node as done, adds its run to the total and applies the growth request.
    fn close_success(
        &mut self,
        owner: &orquesta_core::Owner,
        decl: &combination::Step,
        run: &Run,
        request: Option<growth::Request>,
        unchanged: bool,
        total: &mut Run,
    ) -> Result<(), Halt> {
        let root = self.env.root;
        let id = self.env.id;
        let author = self.author.clone();
        let c = self.env.c;
        {
            // Progress and the job go in the same transaction.
            let state = &mut self.state;
            let active_baselines = self.active_baselines;
            transaction(owner, root, id, |s| {
                s.progress(|p| {
                    if matches!(decl.kind, StepKind::Instrument { .. }) {
                        p.instruments
                            .insert(decl.name.clone(), step_fingerprint(decl));
                    }
                    // The mutation's snapshot has already served; a later retry takes a new one.
                    p.snapshots.remove(&decl.name);
                });
                state.meet(c, &decl.name);
                if let Some(n) = state.nodes.get_mut(&decl.name) {
                    n.session = run.session.clone();
                }
                // Only the canonical author feeds the session that corrections resume; if it ran
                // again, its new session replaces the old one.
                let is_author = author.as_deref() == Some(decl.name.as_str());
                total.seconds += run.seconds;
                total.cost_usd += run.cost_usd;
                if run.session_cost.is_some() {
                    total.session_cost = run.session_cost;
                }
                total.rejections.extend(run.rejections.clone());
                total.notes.extend(run.notes.clone());
                if !run.final_text.is_empty() {
                    total.final_text = run.final_text.clone();
                }
                total.closed |= run.closed;
                // A step that only writes its own `.orquesta-*` folder (an audit, a report) cannot
                // break the project: measuring it again only burns time.
                if active_baselines
                    && decl.is_authoring()
                    && is_writer(decl)
                    && !state.pending_baselines.contains(&decl.name)
                {
                    state.pending_baselines.push(decl.name.clone());
                }
                persist_in(s, state, |t| {
                    if is_author {
                        t.author_session = run.session.clone().unwrap_or_default();
                    }
                })
            })?;
        }
        if let Some(request) = request {
            self.apply_request(owner, decl, request, unchanged)?;
        }
        Ok(())
    }

    /// Applies the growth request of a step that finished. If the combination changed while it
    /// ran, the request is discarded.
    fn apply_request(
        &mut self,
        owner: &orquesta_core::Owner,
        decl: &combination::Step,
        request: growth::Request,
        unchanged: bool,
    ) -> Result<(), Halt> {
        let root = self.env.root;
        let id = self.env.id;
        let c = self.env.c;
        let d = self.d.clone();
        if self.combination_changed {
            discard_request(
                owner,
                root,
                id,
                &decl.name,
                Some(&request),
                orquesta_core::Text::new(
                    "the combination changed while the step was running; the request is not applied",
                    "la combinación cambió mientras corría el paso; la solicitud no se aplica",
                ),
            );
        } else {
            let started = started_of(c, &d, &self.active, None);
            let ctx = GrowthAloneInputs {
                request: &request,
                asked: &decl.name,
                unchanged,
                started: &started,
            };
            match apply_growth_alone(owner, root, id, &mut self.current, &mut self.state, &ctx) {
                Ok(true) => self.grew_applied = true,
                Ok(false) => {
                    persist(owner, root, id, &self.state)?;
                }
                Err(e) => {
                    discard_request(
                        owner,
                        root,
                        id,
                        &decl.name,
                        Some(&request),
                        orquesta_core::Text::of(&e),
                    );
                }
            }
        }
        Ok(())
    }

    fn process_failure(
        &mut self,
        owner: &orquesta_core::Owner,
        (i, decl): (usize, &combination::Step),
        f: Halt,
    ) -> Result<(), Halt> {
        let root = self.env.root;
        let id = self.env.id;
        let d = self.d.clone();
        let mut author_session = None;
        if self.env.control.stopped() || self.env.control.paused() {
            self.run_state.halt(HaltReason::Stop);
        } else {
            // A step that is cut short by a question has already written its session to the log:
            // saving it lets one continue or fix without starting over. What it managed to write
            // also stays in `changes`, as in the linear path from before.
            if let Some((log, session)) = last_step_log(&d, self.env.c, &decl.name) {
                if let Some(s) = session {
                    if let Some(n) = self.state.nodes.get_mut(&decl.name) {
                        n.session = Some(s.clone());
                    }
                    if self.author.as_deref() == Some(decl.name.as_str()) {
                        author_session = Some(s);
                    }
                }
                let previous = crate::store::progress_of(&Project::new(root).job(id).dir())
                    .snapshots
                    .remove(&decl.name);
                save_changes(root, id, &decl.name, &log, previous.as_ref(), &[])
                    .ignore(Discard::Cleanup); // ignored: the node already failed; the changes do not hide the error
            }
            if let Some(n) = self.state.nodes.get_mut(&decl.name) {
                n.state = NodeState::Failed;
                n.reason = Some(orquesta_core::Text::of(&f));
            }
            self.run_state.halt(HaltReason::Failure(i, f));
        }
        persist_with(owner, root, id, &self.state, |t| {
            if let Some(s) = author_session {
                t.author_session = s;
            }
        })
    }

    /// Notes in the job the reason a failed node halted, and saves the job.
    fn note_failure(
        &mut self,
        owner: &orquesta_core::Owner,
        i: usize,
        f: &Halt,
    ) -> Result<(), Halt> {
        let root = self.env.root;
        let id = self.env.id;
        let n = &self.env.c.steps()[i].name;
        let reason = match f {
            Halt::Stopped(Stoppage::Gate(m)) => Text::of(m),
            Halt::Stopped(Stoppage::Check(c)) => Text::of(c),
            _ => Text::new(
                format!("node `{n}` failed: {}", f.message(Locale::En)),
                format!("el nodo `{n}` falló: {}", f.message(Locale::Es)),
            ),
        };
        // Same as the previous run: an agent failure already saved the state in `process_failure`,
        // and a shaping error does not reach `state.json` (the node is failed only in memory).
        // Only the job is persisted.
        super::super::persistence::modify(owner, root, id, |t| {
            t.halt(reason);
            Ok(())
        })?;
        Ok(())
    }

    /// Leaves the stage and the error that correspond to the reason it was drained, or success if
    /// there was no halt.
    pub(super) fn finish(
        &mut self,
        owner: &orquesta_core::Owner,
        total: &mut Run,
    ) -> Result<bool, Halt> {
        let root = self.env.root;
        let id = self.env.id;
        let reason = std::mem::replace(&mut self.run_state, RunState::Finished);
        if matches!(reason, RunState::Finished) {
            // A growth pending item already left the stage and the state as it should be.
            return Ok(false);
        }
        let reason = reason.reason();
        if reason.as_ref().is_some_and(HaltReason::is_grew) {
            persist(owner, root, id, &self.state)?;
            return Ok(true);
        }
        match reason {
            Some(HaltReason::Stop) => {
                persist_with(owner, root, id, &self.state, Job::pause)?;
                Err(Halt::pause_file(PauseCause::NodesInFlight {
                    id: id.to_string(),
                    stopped: self.env.control.stopped(),
                }))
            }
            Some(HaltReason::CombinationChanged) => {
                persist_with(owner, root, id, &self.state, Job::propose)?;
                Err(Halt::combination_changed(CombinationChanged::Changed {
                    id: id.to_string(),
                }))
            }
            Some(HaltReason::BaselinesFailed(f)) => {
                let reason = Text::of(&f);
                persist_with(owner, root, id, &self.state, |t| t.halt(reason))?;
                Err(f)
            }
            Some(HaltReason::Failure(i, f)) => {
                self.note_failure(owner, i, &f)?;
                Err(f)
            }
            Some(HaltReason::Gate(i)) => {
                let p = &self.env.c.steps()[i];
                let approves = match &p.kind {
                    StepKind::Approval { approves } => approves.as_str(),
                    _ => "",
                };
                persist_with(owner, root, id, &self.state, Job::wait)?;
                let output = Project::new(root).job(id).output(approves);
                Err(Halt::Stopped(Stoppage::Wait {
                    id: id.to_string(),
                    step: p.name.clone(),
                    approves: approves.to_string(),
                    output,
                }))
            }
            Some(m) => {
                debug_assert!(m.is_grew());
                persist(owner, root, id, &self.state)?;
                Ok(true)
            }
            None => {
                if !all_done(self.env.c, &self.state) {
                    return Err(crate::job::dag_run::error::Error::DagIncomplete {
                        id: id.to_string(),
                    }
                    .into());
                }
                let mut baselines = None;
                persist_with(owner, root, id, &self.state, |t| {
                    t.run();
                    baselines = t.baselines.as_ref().map(|u| u.outcome.clone());
                })?;
                // An old red baselines result is not reported if the project no longer declares baselines to check.
                total.baselines = baselines.filter(|_| self.active_baselines);
                Ok(false)
            }
        }
    }
}
