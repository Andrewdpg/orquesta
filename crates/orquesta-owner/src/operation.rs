//! The state of a launched operation (an action that runs in the background): which phase it is in and
//! which controls the person asked for, and the in-memory registry of a process's operations with its
//! threads ([`Registry`]). It lives in the owning process, not in HTTP: any edge that launches
//! operations applies the same rules and uses the same registry.

mod registry;

pub use registry::{
    Description, Execution, Operation, OperationDetail, OperationKind, Outcome, Registry,
    SyncOperation, Title,
};

/// The controls an operation accepts. The view and the endpoint use the same rule,
/// [`Operation::allowed`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum Control {
    Pause,
    Stop,
    Resume,
}

/// What the registry rejects: a busy project or a control that the operation does not accept.
#[derive(Debug, thiserror::Error, orquesta_macros::ErrorKind)]
#[kind(code = "owner.operation")]
pub enum Error {
    #[error(
        "project `{project}` already has an action in progress ({action}: {}); wait for it to finish",
        .message.get(orquesta_core::Locale::En)
    )]
    #[es(
        "el proyecto `{project}` ya tiene una acción en curso ({action}: {}); espera a que termine",
        .message.get(orquesta_core::Locale::Es)
    )]
    #[kind(Busy)]
    ProjectBusy {
        project: String,
        action: String,
        message: orquesta_core::Text,
    },

    #[error("operation `{operation}` does not exist")]
    #[es("no existe la operación `{operation}`")]
    #[kind(Invalid)]
    OperationNotFound { operation: String },

    #[error("operation `{operation}` is not running")]
    #[es("la operación `{operation}` no está corriendo")]
    #[kind(Busy)]
    OperationNotRunning { operation: String },

    #[error("this operation has no job to pause yet")]
    #[es("esta operación todavía no tiene una tarea que pausar")]
    #[kind(Invalid)]
    OperationWithoutJobToPause,

    #[error("this operation cannot be paused; it can be stopped")]
    #[es("esta operación no se puede pausar; se puede detener")]
    #[kind(Busy)]
    OperationNotPausable,

    #[error("this operation cannot be stopped")]
    #[es("esta operación no se puede detener")]
    #[kind(Busy)]
    OperationNotStoppable,

    #[error("operation `{operation}` was already resumed by another action")]
    #[es("la operación `{operation}` ya fue reanudada por otra acción")]
    #[kind(Busy)]
    OperationAlreadyResumed { operation: String },

    #[error("operation `{operation}` has not finished yet; it cannot be resumed")]
    #[es("la operación `{operation}` todavía no terminó; no se puede reanudar")]
    #[kind(Busy)]
    OperationNotFinished { operation: String },

    #[error("the operation has no job to resume")]
    #[es("la operación no tiene una tarea para reanudar")]
    #[kind(Invalid)]
    OperationWithoutJobToResume,

    #[error("this operation cannot be resumed")]
    #[es("esta operación no se puede reanudar")]
    #[kind(Busy)]
    OperationNotResumable,
}

/// Which phase the operation is in. Each phase carries only what belongs to it.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Phase {
    Running,
    /// Ended because of a pause request. `replaced`: another action on the same job replaced it.
    Paused {
        end: u64,
        replaced: bool,
    },
    /// Ended because of a stop request.
    Stopped {
        end: u64,
        replaced: bool,
    },
    Done {
        end: u64,
    },
    Failed {
        end: u64,
    },
}

/// The state of an operation: its phase and the control requests that arrived. A request can arrive
/// after the operation has ended (the control read it running and arrived late); it is recorded anyway,
/// as always. The fields are private: "pausada" and "pausa pedida" cannot contradict each other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct State {
    phase: Phase,
    pause_file: bool,
    stop: bool,
    reason: Option<String>,
}

impl State {
    /// An operation that is running, with the requests it already carries.
    pub fn running(pause_file: bool, stop: bool, reason: Option<String>) -> Self {
        Self {
            phase: Phase::Running,
            pause_file,
            stop,
            reason,
        }
    }

    /// A stopped operation.
    pub fn stopped(reason: Option<String>, end: u64, replaced: bool, pause_file: bool) -> Self {
        Self {
            phase: Phase::Stopped { end, replaced },
            pause_file,
            stop: true,
            reason,
        }
    }

    /// An operation that finished successfully, with no requests.
    pub fn done(end: u64) -> Self {
        Self {
            phase: Phase::Done { end },
            pause_file: false,
            stop: false,
            reason: None,
        }
    }

    pub fn name(&self) -> &'static str {
        match self.phase {
            Phase::Running => "running",
            Phase::Paused { .. } => "paused",
            Phase::Stopped { .. } => "stopped",
            Phase::Done { .. } => "done",
            Phase::Failed { .. } => "error",
        }
    }

    pub fn end(&self) -> Option<u64> {
        match self.phase {
            Phase::Running => None,
            Phase::Paused { end, .. }
            | Phase::Stopped { end, .. }
            | Phase::Done { end }
            | Phase::Failed { end } => Some(end),
        }
    }

    pub fn reason(&self) -> Option<&str> {
        self.reason.as_deref()
    }

    /// Whether a pause was requested: a paused operation always requested it.
    pub fn pause_requested(&self) -> bool {
        self.pause_file || matches!(self.phase, Phase::Paused { .. })
    }

    /// Whether a stop was requested: a stopped operation always requested it.
    pub fn stop_requested(&self) -> bool {
        self.stop || matches!(self.phase, Phase::Stopped { .. })
    }

    pub fn replaced(&self) -> bool {
        matches!(
            self.phase,
            Phase::Paused { replaced: true, .. } | Phase::Stopped { replaced: true, .. }
        )
    }

    pub fn in_progress(&self) -> bool {
        self.phase == Phase::Running
    }

    /// Whether it ended because of a pause or stop request (which can be resumed).
    pub fn halted(&self) -> bool {
        matches!(self.phase, Phase::Paused { .. } | Phase::Stopped { .. })
    }

    /// Another action on the same job replaced this one, if it was halted.
    pub fn mark_replaced(&mut self) {
        if let Phase::Paused { replaced, .. } | Phase::Stopped { replaced, .. } = &mut self.phase {
            *replaced = true;
        }
    }

    /// Records a pause request, even if the operation has already ended.
    pub fn request_pause(&mut self, reason: Option<String>) {
        self.pause_file = true;
        self.reason = reason;
    }

    /// Records a stop request, even if the operation has already ended.
    pub fn request_stop(&mut self, reason: Option<String>) {
        self.stop = true;
        self.reason = reason;
    }

    /// An operation on a job that is a run (`run`/`resume`) and is still running with no requests
    /// can be paused.
    pub fn can_pause(&self, is_job_run: bool) -> bool {
        self.phase == Phase::Running && !self.pause_file && !self.stop && is_job_run
    }

    /// An operation that is running and has no stop request can be stopped.
    pub fn can_stop(&self) -> bool {
        self.phase == Phase::Running && !self.stop
    }

    /// A halted job run that nobody replaced can be resumed.
    pub fn can_resume(&self, is_job_run: bool) -> bool {
        self.halted() && !self.replaced() && is_job_run
    }

    /// Closes the operation with its result. What was requested before it ended decides the phase of
    /// an error: with a stop, stopped; with a pause, paused; otherwise, failed. Returns the message that
    /// goes with it when it closed with an error (the error text, with the request in front).
    pub fn close(&mut self, error: Option<String>, end: u64) -> Option<orquesta_core::Text> {
        let (stop, pause_file) = (self.stop_requested(), self.pause_requested());
        match error {
            None => {
                self.phase = Phase::Done { end };
                self.pause_file = pause_file;
                self.stop = stop;
                None
            }
            Some(e) if stop => {
                *self = Self::stopped(Some(e.clone()), end, false, pause_file);
                Some(orquesta_core::Text::new(
                    format!("stopped: {e}"),
                    format!("detenida: {e}"),
                ))
            }
            Some(e) if pause_file => {
                self.phase = Phase::Paused {
                    end,
                    replaced: false,
                };
                self.stop = stop;
                self.reason = Some(e.clone());
                Some(orquesta_core::Text::new(
                    format!("pause requested: {e}"),
                    format!("pausa pedida: {e}"),
                ))
            }
            Some(e) => {
                self.phase = Phase::Failed { end };
                Some(orquesta_core::Text::same(e))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paused_always_requested_pause_and_stopped_always_stop() {
        let mut e = State::running(true, false, None);
        e.close(Some("cut".into()), 5);
        assert_eq!(e.name(), "paused");
        assert!(e.pause_requested() && !e.stop_requested());
        let d = State::stopped(None, 5, false, false);
        assert!(d.stop_requested());
    }

    #[test]
    fn the_message_of_a_requested_pause_exists_in_both_languages() {
        let mut e = State::running(true, false, None);
        let m = e.close(Some("cut".into()), 5).unwrap();
        assert_eq!(m.get(orquesta_core::Locale::En), "pause requested: cut");
        assert_eq!(m.get(orquesta_core::Locale::Es), "pausa pedida: cut");
    }

    #[test]
    fn late_request_is_recorded_in_finished() {
        let mut e = State::done(3);
        e.request_stop(Some("late".into()));
        assert_eq!(e.name(), "done");
        assert!(e.stop_requested());
        assert!(!e.can_stop(), "already finished");
    }

    #[test]
    fn resume_only_halt_nobody_replaced() {
        let mut e = State::stopped(None, 1, false, false);
        assert!(e.can_resume(true));
        e.mark_replaced();
        assert!(!e.can_resume(true));
        assert!(!State::done(1).can_resume(true));
    }
}
