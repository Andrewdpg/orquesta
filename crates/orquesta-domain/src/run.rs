//! What is derived from a harness log: cost, session, rejections, progress and what was touched. These
//! are pure data; the parsing of each harness lives in `orquesta-environment::arnes`.

use crate::baselines::Outcome;
use serde::{Deserialize, Serialize};

/// What is known about a run from reading its log.
#[derive(Debug, Default, PartialEq, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Run {
    pub session: Option<String>,
    /// This run alone. With Claude, `runs` computes it by subtracting the session's previous accumulated
    /// total; read on its own, a Claude run does not know how much of it is its share.
    pub cost_usd: f64,
    /// The session's accumulated total that Claude reports in its last `result`.
    pub session_cost: Option<f64>,
    pub seconds: u64,
    pub rejections: Vec<String>,
    pub final_text: String,
    /// Claude reports the accumulated cost of the whole session, teammates included, and also the cost of
    /// earlier runs that resumed it. OpenCode reports only the cost of this run.
    pub accumulated_cost: bool,
    /// What orquesta has to say besides the result: what was kept from an earlier attempt.
    #[cfg_attr(feature = "ts", ts(type = "Array<{ en: string, es: string }>"))]
    pub notes: Vec<orquesta_core::Text>,
    /// The log managed to close its result. A run without a close is one that may have been cut off.
    pub closed: bool,
    /// The final baselines outcome of this command, if the project declares them.
    pub baselines: Option<Outcome>,
    /// The steps that ran in this command, in the order they finished. Empty when the run did not go
    /// through the scheduler.
    pub steps: Vec<StepRun>,
}

/// The run of a step with its name, to report one step per line.
#[derive(Debug, Default, PartialEq, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct StepRun {
    pub name: String,
    pub run: Run,
}

impl Run {
    /// A Claude run without `result` (e.g. the computer was turned off) does not say how much it spent.
    pub fn no_cost_data(&self) -> bool {
        self.accumulated_cost && self.session_cost.is_none()
    }

    /// Folds another attempt of the same step into this one: the time is added and what it rejected is
    /// kept, without repeating what this one already rejected.
    pub fn absorb(&mut self, other: Run) {
        self.seconds += other.seconds;
        for r in other.rejections {
            if !self.rejections.contains(&r) {
                self.rejections.push(r);
            }
        }
    }
}

/// The cost of the last step, computed the same way as in `state` so that the two match.
#[derive(Debug, Default, PartialEq)]
pub struct StepCost {
    /// `None` if the step did not report its cost.
    pub usd: Option<f64>,
    pub session_usd: Option<f64>,
    /// Runs without data from the same session just before the step: what they spent was added to it.
    pub no_data_before: usize,
}

/// What can be counted from a stream-json log without interpreting cost or session.
#[derive(Debug, Default, PartialEq)]
pub struct Progress {
    /// Lines that parse as JSON.
    pub events: usize,
    /// `tool_use` seen in `assistant` events (Claude) or as its own event (OpenCode).
    pub tools: usize,
    /// Events with `is_error: true`, `type: "error"`, or a tool's `state.error`.
    pub errors: usize,
    /// The `type` of the last event that carries it; empty if none.
    pub last: String,
    /// A `result` closes Claude's run. `state` does not use this field: a team emits one per wake-up
    /// and OpenCode does not emit one; for the view, the `hecho-` mark is what counts.
    pub ready: bool,
}

/// What an agent wrote and the commands it ran: the material of the "ahora" view.
#[derive(Debug, Default, PartialEq, Serialize)]
pub struct Touches {
    pub files: Vec<String>,
    pub commands: Vec<String>,
}

/// The trail of a subagent for the detail of an intervention: text and tools, in order, without raw
/// results or thinking.
#[derive(Debug, Default, PartialEq)]
pub struct Trace {
    pub events: Vec<TraceEvent>,
    /// How many events were in the log, even those that did not make it into `events`.
    pub total: usize,
}

/// An event of a trace. OpenCode reports the state and error of each tool; Claude does not.
#[derive(Debug, PartialEq)]
pub enum TraceEvent {
    Text {
        text: String,
    },
    Tool {
        tool: String,
        summary: String,
        state: Option<String>,
        error: Option<bool>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn absorbing_adds_time_and_keeps_each_rejection_once() {
        let mut a = Run {
            seconds: 2,
            rejections: vec!["x".into()],
            ..Run::default()
        };
        a.absorb(Run {
            seconds: 3,
            rejections: vec!["x".into(), "y".into()],
            ..Run::default()
        });
        assert_eq!((a.seconds, a.rejections), (5, vec!["x".into(), "y".into()]));
    }
}
