//! Pure planning of the DAG: given the run's state, the state of the nodes, the graph and the events
//! of the round, it decides what can be dispatched and when what is in flight must drain.
//!
//! It neither reads nor writes files and does not spawn threads. The events that come from outside
//! (pause, stop, combination changed, questions that block) are gathered by the loop before calling
//! in here.

use super::super::progress::{DagState, ready_nodes};
use super::super::types::Halt;
use orquesta_domain::combination::{Combination, StepKind};
use orquesta_domain::dag::Graph;
use std::collections::BTreeSet;

/// Why the run stopped dispatching. What is already in flight finishes.
#[derive(Debug)]
pub(super) enum HaltReason {
    Stop,
    CombinationChanged,
    Failure(usize, Halt),
    BaselinesFailed(Halt),
    Grew,
    Gate(usize),
}

impl HaltReason {
    pub(super) fn is_grew(&self) -> bool {
        matches!(self, HaltReason::Grew)
    }

    /// The higher the priority, the earlier it is reported when two reasons coincide in the same
    /// round. It reproduces the order of the `if`s at the end of the previous run.
    fn priority(&self) -> u8 {
        match self {
            HaltReason::Stop => 6,
            HaltReason::CombinationChanged => 5,
            HaltReason::BaselinesFailed(_) => 4,
            HaltReason::Failure(_, _) => 3,
            HaltReason::Grew => 2,
            HaltReason::Gate(_) => 1,
        }
    }
}

/// The run's explicit state: it dispatches, drains what is in flight, or has finished.
#[derive(Debug)]
pub(super) enum RunState {
    Dispatching,
    Draining(HaltReason),
    Finished,
}

impl RunState {
    pub(super) fn dispatching(&self) -> bool {
        matches!(self, RunState::Dispatching)
    }

    #[cfg(test)]
    pub(super) fn draining(&self) -> bool {
        matches!(self, RunState::Draining(_))
    }

    /// Moves to draining for `reason` if there is not already one of higher priority. Among reasons
    /// of equal priority the first one wins (the first failure of a round), as in the previous run.
    /// So a pause requested while a failure already existed is reported as a pause.
    pub(super) fn halt(&mut self, reason: HaltReason) {
        let replace = match self {
            RunState::Dispatching => true,
            RunState::Draining(current) => reason.priority() > current.priority(),
            RunState::Finished => false,
        };
        if replace {
            *self = RunState::Draining(reason);
        }
    }

    pub(super) fn reason(self) -> Option<HaltReason> {
        match self {
            RunState::Draining(m) => Some(m),
            RunState::Dispatching | RunState::Finished => None,
        }
    }
}

/// What happened since the previous round, already read from disk and from control.
#[derive(Debug, Default, Clone)]
pub(super) struct Events {
    pub stop: bool,
    pub combination_changed: bool,
    pub grew: bool,
    pub with_questions: BTreeSet<String>,
}

impl Events {
    pub(super) fn apply(&self, state: &mut RunState) {
        if self.stop {
            state.halt(HaltReason::Stop);
        }
        if self.combination_changed {
            state.halt(HaltReason::CombinationChanged);
        }
        if self.grew {
            state.halt(HaltReason::Grew);
        }
    }
}

/// What the mark of an instrument that already ran says, already read from disk by the loop.
#[derive(Debug, PartialEq)]
pub(super) enum InstrumentMark {
    NoMark,
    OtherRun,
    Valid,
    Invalid,
}

/// What to do with an instrument that is ready to dispatch.
#[derive(Debug, PartialEq)]
pub(super) enum InstrumentDecision {
    Execute,
    Skip,
    DeclarationChange,
    NameChange,
}

pub(super) fn decide_instrument(mark: InstrumentMark) -> InstrumentDecision {
    match mark {
        InstrumentMark::NoMark => InstrumentDecision::Execute,
        InstrumentMark::OtherRun => InstrumentDecision::NameChange,
        InstrumentMark::Valid => InstrumentDecision::Skip,
        InstrumentMark::Invalid => InstrumentDecision::DeclarationChange,
    }
}

/// Whether the baselines left pending must be verified before dispatching anything new.
pub(super) fn should_verify_baselines(state: &RunState, dag: &DagState, in_flight: usize) -> bool {
    state.dispatching() && in_flight == 0 && !dag.pending_baselines.is_empty()
}

/// The gate that halts everything, if there is one ready. No other node is dispatched even if it is
/// independent; what is already in flight finishes.
pub(super) fn gate_ready(c: &Combination, ready_nodes: &[usize]) -> Option<usize> {
    ready_nodes
        .iter()
        .copied()
        .find(|&i| matches!(c.steps()[i].kind, StepKind::Approval { .. }))
}

/// The next node to launch, in plan order. With baselines pending, only reads are allowed.
pub(super) fn choose(
    c: &Combination,
    ready_nodes: &[usize],
    with_pending_baselines: bool,
) -> Option<usize> {
    if with_pending_baselines {
        ready_nodes
            .iter()
            .copied()
            .find(|&i| !super::super::read::is_writer(&c.steps()[i]))
    } else {
        ready_nodes
            .iter()
            .copied()
            .find(|&i| !matches!(c.steps()[i].kind, StepKind::Instrument { .. }))
            .or_else(|| ready_nodes.first().copied())
    }
}

pub(super) fn ready_of(
    c: &Combination,
    graph: &Graph,
    dag: &DagState,
    active: &BTreeSet<usize>,
    events: &Events,
) -> Vec<usize> {
    ready_nodes(c, graph, dag, active, &events.with_questions)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn halt(text: &str) -> Halt {
        Halt::Stopped(crate::job::Stoppage::Gate(crate::job::Gate::Baselines {
            failure: crate::job::BaselineFailure::Remembered {
                reason: orquesta_core::Text::same(text),
            },
        }))
    }

    use orquesta_domain::combination::{AgentDecl, DeclaredShape, Session, Step, StepData};
    use orquesta_domain::harness::Harness;

    // In-memory fixtures: these tests neither read nor write disk.

    fn agent() -> AgentDecl {
        AgentDecl {
            harness: Harness::Claude,
            model: "m".into(),
            session: Session::New,
            task: "t".into(),
            role: None,
        }
    }

    fn step(name: &str, kind: StepKind, depends_on: &[&str]) -> StepData {
        StepData {
            name: name.into(),
            depends_on: Some(depends_on.iter().map(|s| (*s).into()).collect()),
            writes: Some(vec![format!(".orquesta-{name}/")]),
            produces: vec![],
            reads: vec![],
            focus: None,
            decision: None,
            freezes: vec![],
            before: vec![],
            after: vec![],
            shape: DeclaredShape::Free,
            kind,
        }
    }

    fn combination(data: Vec<StepData>) -> (Combination, Graph) {
        let mut steps: Vec<Step> = Vec::new();
        for d in data {
            let p = Step::validate(d, &steps, &[]).unwrap();
            steps.push(p);
        }
        let c = Combination::from_steps(steps).unwrap();
        let g = c.graph().clone();
        (c, g)
    }

    fn empty_state(c: &Combination) -> DagState {
        let mut e = DagState::default();
        for p in c.steps() {
            e.nodes.entry(p.name.clone()).or_default();
        }
        e
    }

    fn chain() -> (Combination, Graph, DagState) {
        let (c, g) = combination(vec![
            step("a", StepKind::Agent(agent()), &[]),
            step("b", StepKind::Agent(agent()), &["a"]),
        ]);
        let e = empty_state(&c);
        (c, g, e)
    }

    #[test]
    fn ready_ones_come_out_in_plan_order() {
        let (c, g, e) = chain();
        let events = Events::default();
        let ready_nodes = ready_of(&c, &g, &e, &BTreeSet::new(), &events);
        assert_eq!(ready_nodes, vec![0]);
        assert_eq!(choose(&c, &ready_nodes, false), Some(0));
    }

    #[test]
    fn a_gate_halts_dispatch_and_drains_in_flight() {
        // The gate approves what `a` produces: an approval step without `produces` to show, nor one
        // that writes, cannot be built (review 8, A2).
        let a = StepData {
            produces: vec![".orquesta-a/salida.md".into()],
            ..step("a", StepKind::Agent(agent()), &[])
        };
        let (c, _) = combination(vec![
            a,
            StepData {
                writes: None,
                ..step(
                    "g",
                    StepKind::Approval {
                        approves: "a".into(),
                    },
                    &["a"],
                )
            },
        ]);
        let mut state = RunState::Dispatching;
        let tabla = empty_state(&c);
        let g = gate_ready(&c, &[1]);
        assert_eq!(g, Some(1));
        state.halt(HaltReason::Gate(1));
        assert!(!state.dispatching());
        assert!(state.draining());
        // With a node in flight nothing new is dispatched or verified; when it finishes, the state
        // keeps draining and the run reports the gate.
        assert!(!should_verify_baselines(&state, &tabla, 1));
        assert!(!should_verify_baselines(&state, &tabla, 0));
        assert!(matches!(state.reason(), Some(HaltReason::Gate(1))));
    }

    #[test]
    fn growth_halts_and_does_not_let_dispatch() {
        let mut state = RunState::Dispatching;
        let events = Events {
            grew: true,
            ..Events::default()
        };
        events.apply(&mut state);
        assert!(state.draining());
        assert!(!state.dispatching());
        assert!(matches!(state.reason(), Some(HaltReason::Grew)));
    }

    #[test]
    fn growth_does_not_overwrite_previous_failure() {
        let mut state = RunState::Dispatching;
        state.halt(HaltReason::Failure(2, halt("boom")));
        let events = Events {
            grew: true,
            ..Events::default()
        };
        events.apply(&mut state);
        match state.reason() {
            Some(HaltReason::Failure(i, f)) => {
                assert_eq!(i, 2);
                assert_eq!(f.to_string(), "boom");
            }
            other => panic!("expected a failure: {other:?}"),
        }
    }

    #[test]
    fn among_equal_failures_first_wins() {
        let mut state = RunState::Dispatching;
        state.halt(HaltReason::Failure(2, halt("primero")));
        state.halt(HaltReason::Failure(1, halt("segundo")));
        match state.reason() {
            Some(HaltReason::Failure(i, f)) => {
                assert_eq!(i, 2);
                assert_eq!(f.to_string(), "primero");
            }
            other => panic!("expected a failure: {other:?}"),
        }
    }

    #[test]
    fn instrument_already_run_is_skipped_if_mark_holds() {
        assert_eq!(
            decide_instrument(InstrumentMark::Valid),
            InstrumentDecision::Skip
        );
        assert_eq!(
            decide_instrument(InstrumentMark::Invalid),
            InstrumentDecision::DeclarationChange
        );
        assert_eq!(
            decide_instrument(InstrumentMark::OtherRun),
            InstrumentDecision::NameChange
        );
        assert_eq!(
            decide_instrument(InstrumentMark::NoMark),
            InstrumentDecision::Execute
        );
    }

    #[test]
    fn pause_halts_even_if_previous_failure() {
        let mut state = RunState::Dispatching;
        state.halt(HaltReason::Failure(2, halt("boom")));
        let events = Events {
            stop: true,
            ..Events::default()
        };
        events.apply(&mut state);
        assert!(matches!(state.reason(), Some(HaltReason::Stop)));
    }

    #[test]
    fn pause_and_plan_change_halt_but_pause_is_reported() {
        let mut state = RunState::Dispatching;
        let events = Events {
            stop: true,
            combination_changed: true,
            ..Events::default()
        };
        events.apply(&mut state);
        assert!(matches!(state.reason(), Some(HaltReason::Stop)));
    }

    #[test]
    fn baselines_checked_only_at_zero_in_flight_and_without_halt() {
        let (c, _) = combination(vec![step("a", StepKind::Agent(agent()), &[])]);
        let mut dag = empty_state(&c);
        let mut state = RunState::Dispatching;
        assert!(!should_verify_baselines(&state, &dag, 0));
        dag.pending_baselines.push("a".into());
        assert!(!should_verify_baselines(&state, &dag, 1));
        assert!(should_verify_baselines(&state, &dag, 0));
        state.halt(HaltReason::Grew);
        assert!(!should_verify_baselines(&state, &dag, 0));
    }
}
