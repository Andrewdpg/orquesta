//! The transaction over a job's state (`state.json`): a short lock to read, change and write the
//! document. It is not the operation lock (`en-curso`), which says who is running the job and lives
//! for hours.

use crate::{JobState, R};
use orquesta_core::JobId;
use orquesta_core::paths::{OpenJob, Project};
use orquesta_core::{Discard, Discardable};
use orquesta_domain::decisions::{Decision, Inherited};
use orquesta_domain::job::Job;
use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// Tests only: the next write of the document fails, like a full disk.
    pub static FAIL_ON_CONFIRM: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

thread_local! {
    static OPEN: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
}

/// A transaction open on this thread. Opening another one on the same job inside it would hang
/// forever (the `flock` of another descriptor in the same process waits for the first one): instead
/// of hanging, it panics naming the job. Inside a transaction, use the `Section` you already have.
struct Nested(PathBuf);

impl Nested {
    fn take(lock: &Path) -> Self {
        OPEN.with(|a| {
            let mut a = a.borrow_mut();
            assert!(
                !a.iter().any(|x| x == lock),
                "nested transaction on {}: use the Section that is already open",
                lock.display()
            );
            a.push(lock.to_path_buf());
        });
        Nested(lock.to_path_buf())
    }
}

impl Drop for Nested {
    fn drop(&mut self) {
        OPEN.with(|a| a.borrow_mut().retain(|x| x != &self.0));
    }
}

/// Takes the job's lock (a `flock` on `state.lock`, which the kernel releases if the process dies)
/// and reads the document.
fn open(root: &Path, id: &JobId) -> R<Section> {
    let job = Project::new(root).job(id);
    let p = job.lock_state();
    if let Some(parent) = p.parent() {
        orquesta_core::io(fs::create_dir_all(parent), parent)?;
    }
    let file = orquesta_core::file::open_lock(&p)?;
    let guard = Nested::take(&p);
    orquesta_core::io(file.lock(), &p)?;
    let (state, original) = match crate::read_raw(&job)? {
        Some(x) => x,
        None => {
            let e = JobState {
                schema: crate::SCHEMA,
                ..JobState::default()
            };
            let b = crate::serialize(&job, &e)?;
            (e, b)
        }
    };
    Ok(Section {
        job,
        _guard: guard,
        _file: file,
        state: RefCell::new(state),
        original,
        registry: RefCell::new(Vec::new()),
    })
}

/// The proof that the job was saved in this transaction: only [`Section::save_job`] gives it.
/// What is added to a registry (`approvals.jsonl`) asks for it, and the line is written only
/// after confirming: a line of a change that did not persist never appears, and it always belongs
/// to the job that was confirmed.
pub struct Confirmed<'s> {
    section: &'s Section,
}

impl Confirmed<'_> {
    pub fn job(&self) -> &OpenJob {
        &self.section.job
    }

    /// Adds `line` to `p` after confirming the transaction.
    pub fn note_on_confirm(&self, p: PathBuf, line: String) {
        self.section.registry.borrow_mut().push((p, line));
    }
}

/// The transaction over the state of **one** job (review 11, B3). While it lives, no other process or
/// thread mutates that job. It reads `state.json` when opened, mutations change the document in
/// memory, and [`with_section`] writes it **once** when it finishes successfully: if the close fails
/// or the process is cut off, nothing is left half done. It carries the job with it: what is saved
/// through it goes to the job whose lock was taken.
pub struct Section {
    job: OpenJob,
    _guard: Nested,
    _file: fs::File,
    state: RefCell<JobState>,
    /// The document's bytes when opened: if on confirming they are the same, nothing is written.
    original: Vec<u8>,
    /// Registry lines (`approvals.jsonl`) that are added only after confirming.
    registry: RefCell<Vec<(PathBuf, String)>>,
}

impl Section {
    /// The job whose lock this is.
    pub fn job(&self) -> &OpenJob {
        &self.job
    }

    pub fn load_job(&self) -> R<Job> {
        self.job_if_exists()?
            .ok_or_else(|| crate::Error::JobNotFound {
                id: self.job.id().to_string(),
                path: crate::path(&self.job),
            })
    }

    /// The job, if it exists.
    pub fn job_if_exists(&self) -> R<Option<Job>> {
        self.state
            .borrow()
            .job
            .as_ref()
            .map(|d| d.to_job(&self.job))
            .transpose()
    }

    /// Saves the job in the transaction and returns the proof.
    pub fn save_job(&self, t: &Job) -> R<Confirmed<'_>> {
        self.state.borrow_mut().job = Some(crate::JobDoc::from_job(t));
        Ok(Confirmed { section: self })
    }

    pub fn load_decisions(&self) -> R<Vec<Decision>> {
        Ok(self.state.borrow().decisions.clone())
    }

    pub fn save_decisions(&self, d: &[Decision]) -> R<()> {
        self.state.borrow_mut().decisions = d.to_vec();
        Ok(())
    }

    pub fn load_inherited(&self) -> Vec<Inherited> {
        self.state.borrow().inherited.clone()
    }

    pub fn save_inherited(&self, h: &[Inherited]) {
        self.state.borrow_mut().inherited = h.to_vec();
    }

    pub fn plan(&self, p: crate::Plan) -> Option<String> {
        self.state.borrow().plans.get(p).cloned()
    }

    pub fn save_plan(&self, p: crate::Plan, text: Option<String>) {
        self.state.borrow_mut().plans.put(p, text);
    }

    /// A new plan that awaits approval: it is left as draft and as proposal (the baseline against
    /// which the lines the person edits are counted).
    pub fn propose_plan(&self, text: &str) {
        self.save_plan(crate::Plan::Draft, Some(text.to_string()));
        self.save_plan(crate::Plan::Proposal, Some(text.to_string()));
    }

    /// Reads or changes the job's growth in the transaction.
    pub fn growth<T>(&self, f: impl FnOnce(&mut crate::Growth) -> T) -> T {
        f(&mut self.state.borrow_mut().growth)
    }

    /// The state per node of the approved plan.
    pub fn dag(&self) -> orquesta_domain::progress::DagState {
        self.state.borrow().progress.dag.clone()
    }

    pub fn save_dag(&self, d: &orquesta_domain::progress::DagState) {
        self.state.borrow_mut().progress.dag = d.clone();
    }

    /// Reads or changes the job's progress (instruments, elements and snapshots) in the transaction.
    pub fn progress<T>(&self, f: impl FnOnce(&mut crate::Progress) -> T) -> T {
        f(&mut self.state.borrow_mut().progress)
    }

    /// Reserves `count` consecutive run numbers (`NN`) after the last registered one, and returns
    /// the first one.
    pub fn reserve_run(&self, count: usize) -> usize {
        let mut e = self.state.borrow_mut();
        let first = e.last_run + 1;
        e.last_run = first + count.max(1) - 1;
        first
    }

    /// Reads or changes any part of the document within the transaction.
    pub fn with_state<T>(&self, f: impl FnOnce(&mut JobState) -> T) -> T {
        f(&mut self.state.borrow_mut())
    }

    /// Writes the document if it changed (a single atomic write) and then the registry lines.
    fn confirm(self) -> R<()> {
        let mut e = self.state.into_inner();
        let b = crate::serialize(&self.job, &e)?;
        #[cfg(any(test, feature = "test-support"))]
        if b != self.original && FAIL_ON_CONFIRM.with(std::cell::Cell::get) {
            return Err(crate::Error::InjectedFailure);
        }
        if b != self.original {
            e.schema = crate::SCHEMA;
            e.version += 1;
            crate::write(&self.job, &crate::serialize(&self.job, &e)?)?;
        }
        for (p, line) in self.registry.into_inner() {
            if let Some(d) = p.parent() {
                orquesta_core::io(fs::create_dir_all(d), d)?;
            }
            orquesta_core::file::attach_line(&p, &line)?;
        }
        Ok(())
    }
}

/// Whether the job exists. It answers the question "does this job exist?" without giving the path.
/// A document that is there but cannot be read counts as existing: whoever uses it will see the error.
pub fn exists(t: &OpenJob) -> bool {
    crate::read(t)
        .discard(Discard::SafeSide)
        .is_none_or(|e| e.job.is_some())
}

/// The job's document, as text: to show it as evidence.
pub fn job_evidence(t: &OpenJob) -> String {
    Project::new(t.root())
        .relative(&crate::path(t))
        .display()
        .to_string()
}

/// The decisions live in the same document as the job.
pub fn decisions_evidence(t: &OpenJob) -> String {
    job_evidence(t)
}

/// Fails with `JobNotFound` (and the missing document) if the job does not exist.
pub fn require_job(root: &Path, id: &JobId) -> R<()> {
    let t = Project::new(root).job(id);
    if crate::read(&t)?.job.is_some() {
        Ok(())
    } else {
        Err(crate::Error::JobNotFound {
            id: id.to_string(),
            path: crate::path(&t),
        })
    }
}

/// A transaction over the job's state: it takes its lock, reads, lets it change and confirms. The
/// owner of the home asks for it by type: without an [`orquesta_core::Owner`] the state is not
/// written (12b-6).
pub fn transaction<T, E: From<crate::Error>>(
    _owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    f: impl FnOnce(&Section) -> Result<T, E>,
) -> Result<T, E> {
    let s = open(root, id)?;
    let r = f(&s)?;
    s.confirm()?;
    Ok(r)
}

/// The job `id`, from a consistent read of its document (without lock).
pub fn load(root: &Path, id: &JobId) -> R<Job> {
    let t = Project::new(root).job(id);
    crate::read(&t)?
        .job
        .ok_or_else(|| crate::Error::JobNotFound {
            id: id.to_string(),
            path: crate::path(&t),
        })?
        .to_job(&t)
}
