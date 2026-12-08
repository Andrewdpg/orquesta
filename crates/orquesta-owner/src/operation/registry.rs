//! The in-memory registry of a process's operations and its threads (phase 8s): the registration,
//! the removal, the background execution and the controls. It used to live in HTTP; now HTTP only
//! receives, validates, calls and responds.
//!
//! The engine does not know the wire (`Action` of HTTP): of an action it only keeps its
//! [`Description`] (name, title, whether it belongs to the project, whether it is a run) and runs the
//! closing that the edge passes it already prepared ([`Execution`]). A second edge that launches
//! operations uses the same registry without the engine learning its format.

use super::{Control, Error, State};
use orquesta_core::{Discard, Discardable, JobId, Text};
use orquesta_engine::cases;
use orquesta_engine::job::{self, Halt};
use orquesta_env::environment::Environment;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

/// What an operation returns when it ends: the message and, if it created one, the job.
pub type Outcome = Result<(Text, Option<JobId>), Halt>;

/// The job of an operation, already prepared by the edge: it runs with the operation's environment
/// and can report its progress to the registry.
pub type Execution = Box<dyn FnOnce(&Environment, &Arc<Registry>) -> Outcome + Send>;

/// What an operation is called, in each language: the registry keeps both and the reader picks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Title {
    pub en: &'static str,
    pub es: &'static str,
}

impl Title {
    pub fn text(&self, locale: orquesta_core::Locale) -> &'static str {
        locale.pick(self.en, self.es)
    }
}

/// What the registry needs to know about an action, without knowing the wire that brought it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Description {
    pub name: &'static str,
    pub title: Title,
    /// It belongs to the project and not to a job (preparing, recreating a service…).
    pub from_project: bool,
    /// It is a run of a job (`run`, `resume`): only those are paused and resumed.
    pub run: bool,
    /// It holds the project. Answering a question does not: it only takes the short state lock, so an
    /// answer arrives while the agent keeps going, and does not replace the run in progress.
    pub exclusive: bool,
}

/// What an operation holds: a launched action, or a synchronous mutation of an endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OperationKind {
    Action(Description),
    /// It holds the project while it runs, but it is not an action of the catalog and is not shown.
    Sync,
}

impl OperationKind {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Action(d) => d.name,
            Self::Sync => "editing",
        }
    }

    pub fn title(&self, locale: orquesta_core::Locale) -> &'static str {
        match self {
            Self::Action(d) => d.title.text(locale),
            Self::Sync => locale.pick("editing", "editando"),
        }
    }

    pub fn is_of_project(&self) -> bool {
        matches!(self, Self::Action(d) if d.from_project)
    }

    fn is_run(&self) -> bool {
        matches!(self, Self::Action(d) if d.run)
    }

    /// Whether it holds the project: every action except those that do not (`Description::exclusive`),
    /// and every synchronous edit.
    fn is_exclusive(&self) -> bool {
        match self {
            Self::Action(d) => d.exclusive,
            Self::Sync => true,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Operation {
    pub id: String,
    pub root: PathBuf,
    /// The stable id of the project: the per-project exclusion and the UI compare against this one.
    pub project: String,
    pub project_name: String,
    pub kind: OperationKind,
    pub job: Option<JobId>,
    pub state: State,
    pub message: Text,
    /// The error it closed with, typed: its class and its text are built in the edge that shows it.
    pub error: Option<Arc<Halt>>,
    /// What the case left besides the message, for whoever followed the operation without seeing it (the CLI).
    pub detail: OperationDetail,
    pub start: u64,
}

impl Operation {
    /// The single rule for which control an operation accepts, for the view and for the endpoint.
    pub fn allowed(&self, control: Control) -> bool {
        // A synchronous edit is not a run: it is not paused, not stopped and not resumed.
        if self.kind == OperationKind::Sync {
            return false;
        }
        let job_run = self.job.is_some() && self.kind.is_run();
        match control {
            Control::Pause => self.state.can_pause(job_run),
            Control::Stop => self.state.can_stop(),
            Control::Resume => self.state.can_resume(job_run),
        }
    }
}

/// What the case left besides the message: with this, the client CLI reports the same as in its
/// process (the steps and their cost, the baselines, the suggestion after deciding) and exits with
/// the same code.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OperationDetail {
    pub run: Option<orquesta_domain::run::Run>,
    pub baselines: Option<orquesta_domain::baselines::Outcome>,
    pub effect: Option<orquesta_domain::decisions::Effect>,
    /// The file the case left (the review, the pause request).
    pub path: Option<String>,
}

/// The operations of a process. Each server has its own: two servers in the same process do not share
/// operations. A panic in a thread that held it does not make it unusable: each critical section is an
/// insertion or a field change, so the map stays consistent.
#[derive(Debug)]
pub struct Registry {
    ops: Mutex<HashMap<String, Operation>>,
    counter: std::sync::atomic::AtomicU64,
    /// The owner of the home: the operations write the state through it (12b-6).
    owner: Arc<orquesta_core::Owner>,
}

/// A synchronous operation already registered: it holds the project until it is released, also if
/// the mutation fails or panics.
pub struct SyncOperation<'a> {
    registry: &'a Registry,
    id: String,
}

impl SyncOperation<'_> {
    /// The environment of the operation that holds the project, with its id.
    pub fn environment(&self, root: impl Into<PathBuf>) -> Environment {
        Environment::ui(root, &self.id, Arc::clone(&self.registry.owner))
    }
}

impl Drop for SyncOperation<'_> {
    fn drop(&mut self) {
        self.registry.take().remove(&self.id);
    }
}

impl Registry {
    pub fn new(owner: Arc<orquesta_core::Owner>) -> Arc<Self> {
        Arc::new(Self {
            ops: Mutex::new(HashMap::new()),
            counter: std::sync::atomic::AtomicU64::new(0),
            owner,
        })
    }

    /// The owner the operations of this registry write with.
    pub fn owner(&self) -> &orquesta_core::Owner {
        &self.owner
    }

    /// The map, with its lock taken. The edge views and the tests use it; the rules go through the methods.
    pub fn take(&self) -> MutexGuard<'_, HashMap<String, Operation>> {
        orquesta_core::take(&self.ops)
    }

    /// An id unique across processes: the time, the pid and a counter. With only the time and the
    /// counter, two servers of the same project (or one restarted within the same second) repeated ids,
    /// and stopping an operation cut the containers of the other one's namesake (review 8, A5).
    pub fn new_id(&self) -> String {
        let n = self
            .counter
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        format!("{}-{}-{n}", orquesta_core::now_unix(), std::process::id())
    }

    /// The environment of a UI mutation that does not hold an existing project (creating a new one):
    /// it carries its own operation id, so its origin is the UI and not the CLI.
    pub fn loose_environment(&self, root: impl Into<PathBuf>) -> Environment {
        Environment::ui(root, self.new_id(), Arc::clone(&self.owner))
    }

    pub fn exists(&self, id: &str) -> bool {
        self.take().contains_key(id)
    }

    /// Whether any operation is still running: the local owner waits until none is left.
    pub fn any_in_progress(&self) -> bool {
        self.take().values().any(|o| o.state.in_progress())
    }

    pub fn get(&self, id: &str) -> Option<Operation> {
        self.take().get(id).cloned()
    }

    pub fn list(&self) -> Vec<Operation> {
        self.take().values().cloned().collect()
    }

    fn busy(ops: &HashMap<String, Operation>, project: &str) -> Result<(), Error> {
        match ops
            .values()
            .find(|o| o.project == project && o.state.in_progress() && o.kind.is_exclusive())
        {
            Some(in_progress) => Err(Error::ProjectBusy {
                // The person sees the name, never the stable id.
                project: in_progress.project_name.clone(),
                action: in_progress.kind.name().to_string(),
                message: in_progress.message.clone(),
            }),
            None => Ok(()),
        }
    }

    /// Registers a synchronous operation if the project is free. Between the check and the registration
    /// no other action can get in: both steps run with the lock taken.
    pub fn lease_project(
        &self,
        project: &str,
        job: Option<&str>,
        message: Text,
    ) -> Result<SyncOperation<'_>, Error> {
        let id = self.new_id();
        let operation = Operation {
            id: id.clone(),
            root: PathBuf::new(),
            project: project.to_string(),
            project_name: String::new(),
            kind: OperationKind::Sync,
            // The job only labels the operation. An invalid id does not take any job: the case
            // that runs next rejects it with its own error.
            job: job.and_then(|t| JobId::new(t).discard(Discard::NotTheShape)),
            state: State::running(false, false, None),
            message,
            error: None,
            detail: Default::default(),
            start: orquesta_core::now_unix(),
        };
        let mut ops = self.take();
        Self::busy(&ops, project)?;
        ops.insert(id.clone(), operation);
        clean(&mut ops);
        Ok(SyncOperation { registry: self, id })
    }

    /// Registers an operation. If the project already has another one in progress, it rejects it.
    /// If the action is of a job, it marks as replaced the paused or stopped ones of that same job:
    /// a second resume button must not be left pointing at a state that has already changed.
    fn register(&self, operation: Operation, cleanup_job: Option<&JobId>) -> Result<(), Error> {
        let mut ops = self.take();
        if !operation.kind.is_exclusive() {
            ops.insert(operation.id.clone(), operation);
            clean(&mut ops);
            return Ok(());
        }
        Self::busy(&ops, &operation.project)?;
        if !operation.kind.is_of_project()
            && let Some(job) = cleanup_job
        {
            for o in ops.values_mut() {
                if o.project == operation.project && o.job.as_ref() == Some(job) {
                    o.state.mark_replaced();
                }
            }
        }
        ops.insert(operation.id.clone(), operation);
        clean(&mut ops);
        Ok(())
    }

    /// Registers the operation and runs `execution` on its own thread. Returns the id; the edge does
    /// polling. `cleanup_job` is the job whose previous action it replaces.
    pub fn launch(
        self: &Arc<Self>,
        operation: Operation,
        cleanup_job: Option<JobId>,
        execution: Execution,
    ) -> Result<String, Error> {
        let id = operation.id.clone();
        let root = operation.root.clone();
        // An action that does not hold the project does not replace the job's previous one either.
        let replaces = !operation.kind.is_of_project() && operation.kind.is_exclusive();
        self.register(operation, cleanup_job.as_ref())?;
        // Outside the lock: disk I/O does not hold it. It is cleaned only once the new operation is
        // already registered; so a second click that is rejected does not erase the pause or stop of
        // the one that is running.
        if replaces && let Some(job) = cleanup_job.as_ref() {
            // ignored: if it fails, the new operation can still start.
            cases::control::clear_interruption(&self.owner, &root, job).ignore(Discard::Cleanup);
        }
        let registry = Arc::clone(self);
        let thread_id = id.clone();
        std::thread::spawn(move || {
            let environment = Environment::ui(root, &thread_id, Arc::clone(&registry.owner));
            registry.run_and_finish(&thread_id, || execution(&environment, &registry));
        });
        Ok(id)
    }

    /// Runs `f` and ends the operation `id` with its result. If `f` panics, the panic becomes a failure
    /// of the operation: so the project is not left busy forever.
    pub fn run_and_finish(&self, id: &str, f: impl FnOnce() -> Outcome) {
        let outcome = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
            Ok(r) => r,
            Err(payload) => {
                let message = payload
                    .downcast_ref::<&str>()
                    .map(|s| s.to_string())
                    .or_else(|| payload.downcast_ref::<String>().cloned())
                    .unwrap_or_else(|| "panic without a message".to_string());
                Err(Halt::failure(job::Error::ParallelPanic { message }))
            }
        };
        self.finish(id, outcome);
    }

    /// Closes the operation `id` with its result. Disk I/O goes outside the lock, in three steps: with
    /// the lock the root, the job and whether a stop request already arrived are read; without the lock
    /// the interruption marks are cleaned; and with the lock again the final state is written.
    pub fn finish(&self, id: &str, outcome: Outcome) {
        let end = orquesta_core::now_unix();
        let Some((root, job, stop)) = self
            .take()
            .get(id)
            .map(|o| (o.root.clone(), o.job.clone(), o.state.stop_requested()))
        else {
            return;
        };
        // The stop request may have arrived after the agent had already finished: if the action closed
        // successfully, there is no interrupted run to show.
        if let Ok((_, new)) = &outcome
            && stop
            && let Some(job) = new.as_ref().or(job.as_ref())
        {
            clear_stop_marks(&self.owner, &root, job);
        }
        if let Some(o) = self.take().get_mut(id) {
            write_closing(o, outcome, end);
        }
    }

    pub fn change_message(&self, id: &str, message: Text) {
        if let Some(o) = self.take().get_mut(id)
            && o.state.in_progress()
        {
            o.message = message;
        }
    }

    pub fn annotate(&self, id: &str, f: impl FnOnce(&mut OperationDetail)) {
        if let Some(o) = self.take().get_mut(id) {
            f(&mut o.detail);
        }
    }

    pub fn publish_job(&self, id: &str, job: &JobId) {
        if let Some(o) = self.take().get_mut(id) {
            o.job = Some(job.clone());
        }
    }

    /// The operation, if it accepts the control; otherwise, the error that says why.
    pub fn for_control(&self, id: &str, control: Control) -> Result<Operation, Error> {
        let o = self.get(id).ok_or_else(|| Error::OperationNotFound {
            operation: id.to_string(),
        })?;
        if o.allowed(control) {
            Ok(o)
        } else {
            Err(not_allowed_reason(&o, control))
        }
    }

    /// Requests the pause of a run: it leaves the file that the loop checks between steps and items.
    pub fn pause(&self, id: &str, reason: Option<&str>) -> crate::R<()> {
        let o = self.for_control(id, Control::Pause)?;
        let job = o.job.ok_or(Error::OperationWithoutJobToPause)?;
        cases::control::pause(&o.root, &job, reason)?;
        if let Some(o) = self.take().get_mut(id) {
            // Even if the operation ended between the check and this lock, the request is recorded
            // anyway.
            o.state.request_pause(reason.map(str::to_string));
            o.message = Text::new(
                "pause requested; it stops when the current step ends",
                "pausa pedida; se detiene al terminar el paso actual",
            );
        }
        Ok(())
    }

    /// Requests a stop: writes the request, leaves the job marked as interrupted and stops the
    /// containers of the operation (the label is set by `container::wrap` for all runs, including
    /// those of a fan-out).
    pub fn stop(&self, id: &str, reason: Option<&str>) -> Result<(), Error> {
        let o = self.for_control(id, Control::Stop)?;
        if let Some(job) = &o.job {
            // ignored: the request stays in the operation and `container::stop` stops the agent.
            cases::control::stop(&o.root, job, reason).ignore(Discard::Cleanup);
            // ignored: the mark is informational; the stop request is already recorded.
            cases::control::mark_interrupted(&self.owner, &o.root, job, reason)
                .ignore(Discard::Cleanup);
        }
        if let Some(o) = self.take().get_mut(id) {
            o.state.request_stop(reason.map(str::to_string));
            o.message = Text::new(
                "stopping; the current agent is being cut",
                "deteniendo; se corta el agente actual",
            );
        }
        orquesta_env::container::stop(&o.root, &[format!("label=orquesta.operation={id}")]);
        Ok(())
    }
}

fn clean(ops: &mut HashMap<String, Operation>) {
    if ops.len() <= 60 {
        return;
    }
    let mut finished: Vec<(u64, String)> = ops
        .values()
        .filter(|o| !o.state.in_progress())
        .map(|o| (o.start, o.id.clone()))
        .collect();
    finished.sort();
    for (_, id) in finished.into_iter().take(ops.len().saturating_sub(40)) {
        ops.remove(&id);
    }
}

/// Cleans the interruption marks of a job whose action closed successfully after a stop request.
fn clear_stop_marks(owner: &orquesta_core::Owner, root: &Path, job: &JobId) {
    // ignored: the action already closed successfully; only the interruption mark is cleaned.
    cases::control::clear_interruption(owner, root, job).ignore(Discard::Cleanup);
    // If the agent closed right after the request, its run is not an interruption.
    if let Some((name, run)) = job::queries::runs(root, job).last()
        && run.closed
    {
        // ignored: the run is already closed; the mark is only for the view.
        cases::control::clear_run_interruption(owner, root, job, name).ignore(Discard::Cleanup);
    }
}

/// Writes the final state according to the result: the phase is decided by [`State::close`] with the
/// recorded requests. The error is stored typed in addition to its text.
fn write_closing(o: &mut Operation, outcome: Outcome, end: u64) {
    match outcome {
        Ok((message, job)) => {
            o.state.close(None, end);
            o.message = message;
            if job.is_some() {
                o.job = job;
            }
        }
        Err(e) => {
            let text = e.to_string();
            if let Some(m) = o.state.close(Some(text), end) {
                o.message = m;
            }
            o.error = Some(Arc::new(e));
        }
    }
}

fn not_allowed_reason(o: &Operation, control: Control) -> Error {
    let operation = o.id.clone();
    match control {
        Control::Pause => {
            if !o.state.in_progress() {
                Error::OperationNotRunning { operation }
            } else if o.job.is_none() {
                Error::OperationWithoutJobToPause
            } else {
                Error::OperationNotPausable
            }
        }
        Control::Stop => {
            if !o.state.in_progress() {
                Error::OperationNotRunning { operation }
            } else {
                Error::OperationNotStoppable
            }
        }
        Control::Resume => {
            if o.state.replaced() {
                Error::OperationAlreadyResumed { operation }
            } else if !o.state.halted() {
                Error::OperationNotFinished { operation }
            } else if o.job.is_none() {
                Error::OperationWithoutJobToResume
            } else {
                Error::OperationNotResumable
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two processes (or one restarted within the same second) do not repeat ids: stopping an operation
    /// stops the containers with its label (review 8, A5).
    #[test]
    fn operation_id_carries_pid_and_never_repeats() {
        let r = Registry::new(Arc::new(orquesta_core::Owner::for_test()));
        let (a, b) = (r.new_id(), r.new_id());
        assert_ne!(a, b);
        assert!(a.contains(&format!("-{}-", std::process::id())), "{a}");
    }

    /// A synchronous operation holds the project and releases it when it ends.
    #[test]
    fn lease_project_excludes_and_releases() {
        let r = Registry::new(Arc::new(orquesta_core::Owner::for_test()));
        let g = r
            .lease_project("p", None, orquesta_core::Text::same("editando"))
            .unwrap();
        assert!(matches!(
            r.lease_project("p", None, orquesta_core::Text::same("otra")),
            Err(Error::ProjectBusy { .. })
        ));
        drop(g);
        assert!(r.list().is_empty());
    }
}
