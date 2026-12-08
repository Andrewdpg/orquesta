#![cfg_attr(
    test,
    expect(clippy::disallowed_methods, reason = "tests set up the disk by hand")
)]
//! A job's state document (review 11, B3 and F1).
//!
//! Everything the host knows about a job lives in **one** file, `state.json`, which only changes
//! through a transaction ([`transaction`]): the lock is taken, the document is read, it is mutated in
//! memory and written once (temporary file + fsync + rename). An operation that changes several parts
//! (the job, its decisions, …) is either applied whole or not at all: there is no write order to
//! respect by hand, and no file that "confirms" it.
//!
//! Format (F1.3): JSON indented with 2 spaces and a trailing newline, `schema` at the root and a
//! `version` that grows on every write. Two writes of the same value produce the same bytes.
//!
//! A document with another schema is not read (there are no migrations: a project decision,
//! 2026-11-19).

mod error;
mod names;
mod section;
pub use error::{Error, R};
pub use section::*;

use orquesta_core::paths::OpenJob;
use orquesta_core::{Discard, Discardable};
use orquesta_domain::decisions::{Decision, Inherited, id_number};
use orquesta_domain::job::Job;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The format version. A document of another version is an error: there are no migrations.
pub const SCHEMA: u32 = 5;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JobState {
    pub schema: u32,
    /// Grows on every write: identifies the version of the document (F1.4/5).
    pub version: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<JobDoc>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub decisions: Vec<Decision>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inherited: Vec<Inherited>,
    #[serde(default, skip_serializing_if = "Plans::empty")]
    pub plans: Plans,
    #[serde(default, skip_serializing_if = "Growth::empty")]
    pub growth: Growth,
    #[serde(default, skip_serializing_if = "Progress::empty")]
    pub progress: Progress,
    /// The `NN` of the last registered run. The next one is assigned in a transaction, not by
    /// listing the folder (review 11, C2.6).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub last_run: usize,
    #[serde(default, skip_serializing_if = "Interruptions::empty")]
    pub interruptions: Interruptions,
    /// Where the plan came from (the proposer and the request), if an agent built it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provenance: Option<orquesta_domain::job::Provenance>,
    /// The job was created with `new` directly, without a plan: its author can request growth at startup.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub new_direct: bool,
    /// Per step, the first `Q-n` of the block of ids reserved for it when it was assembled, so the
    /// ids its prompt names are the ones its questions get even if other steps run in parallel.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub reserved_ids: BTreeMap<String, u32>,
    /// The red baseline checks the person accepted for this job (skipped, not judged).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub accepted_bases: Vec<orquesta_domain::baselines::Accepted>,
    /// Review rounds granted beyond the default (phase F): who released them and why.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub round_releases: Vec<orquesta_domain::rounds::RoundRelease>,
    /// Findings that stayed open when the person approved the job as it was.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub observations: Vec<orquesta_domain::rounds::Observation>,
}

/// The interruptions: the job's current one (cleared when the next action is launched) and the one
/// of each cut run (kept as history).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Interruptions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<Interruption>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub runs: BTreeMap<String, Interruption>,
}

/// One interruption: who asked for it, when, and the reason. The reason is what the person wrote, or,
/// when the engine cut the run itself, the engine's own text in English: it is not translated.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Interruption {
    pub by: String,
    pub unix: u64,
    pub reason: String,
}

impl Interruptions {
    fn empty(&self) -> bool {
        self.current.is_none() && self.runs.is_empty()
    }
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// What the host measured of a run's cost (review 11, step 11): `measured/<corrida>.json`.
#[derive(Debug, Serialize, Deserialize)]
pub struct Measured {
    pub usd: f64,
}

/// The progress of the runs (review 11, step 7): the state per node of the approved plan, with the
/// fingerprint each one was done with, and what the steps store to resume. Before, these were
/// `state.json` and loose markers (`paso-<p>.hecho`, `instrument-<p>.hecho`, `hecho-…`,
/// `foto-<p>.json`) that were reconciled on load.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    /// What the scheduler keeps in memory during a run and writes out whole.
    #[serde(flatten)]
    pub dag: orquesta_domain::progress::DagState,
    /// The instruments that already ran, with the fingerprint of their declaration. They are not
    /// deleted on re-approval: an instrument cannot be repeated against an implementation that
    /// already exists.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub instruments: BTreeMap<String, u64>,
    /// The elements of a fan-out that already passed their check, per step: element and fingerprint.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub elements: BTreeMap<String, BTreeMap<String, u64>>,
    /// The snapshot of the tree before each step's mutation: the baseline it is measured against.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub snapshots: BTreeMap<String, BTreeMap<String, u64>>,
    /// The revision of the job's scope each step last ran under.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub scope_revisions: BTreeMap<String, u32>,
}

impl Progress {
    fn empty(&self) -> bool {
        *self == Self::default()
    }

    /// Whether the element `element` of the step `step` already passed its check with `fingerprint`.
    pub fn done_element(&self, step: &str, element: &str, fingerprint: u64) -> bool {
        self.elements
            .get(step)
            .and_then(|e| e.get(element))
            .is_some_and(|h| *h == fingerprint)
    }
}

/// The state document of the job whose folder is `dir`, read for a view: unreadable or malformed is `None`.
fn view_of(dir: &Path) -> Option<JobState> {
    let p = dir.join(orquesta_core::paths::STATE);
    orquesta_core::file::read_bytes(&p)
        .for_view()
        .and_then(|b| interpret(&p, &b).discard(Discard::View))
}

/// The progress of the job whose folder is `dir`, from a consistent read of the document, for whoever
/// only has the folder. An unreadable document has no progress to show.
pub fn progress_of(dir: &Path) -> Progress {
    view_of(dir).map(|e| e.progress).unwrap_or_default()
}

/// The baseline checks accepted for the job whose folder is `dir`; none if the document is unreadable.
pub fn accepted_bases_of(dir: &Path) -> Vec<orquesta_domain::baselines::Accepted> {
    view_of(dir).map(|e| e.accepted_bases).unwrap_or_default()
}

/// The rounds released and the observations kept for the job whose folder is `dir`.
pub fn rounds_of(
    dir: &Path,
) -> (
    Vec<orquesta_domain::rounds::RoundRelease>,
    Vec<orquesta_domain::rounds::Observation>,
) {
    view_of(dir)
        .map(|e| (e.round_releases, e.observations))
        .unwrap_or_default()
}

/// What the host knows about the job's growth: the requests waiting for a person and the history
/// (one entry per request). Before, these were `growth/pendiente.yaml` and `historial.jsonl`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Growth {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending: Vec<orquesta_domain::growth::Pending>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub history: Vec<orquesta_domain::growth::History>,
}

impl Growth {
    fn empty(&self) -> bool {
        self.pending.is_empty() && self.history.is_empty()
    }
}

/// The job as it is stored (schema 2). It is the only on-disk format of the job: the domain has no
/// serde of its own, and builds it with `Job::from_parts`, which validates its invariants.
///
/// Why it mirrors `JobParts`: the wire format differs from the domain (the cap in micro-USD, `kind`
/// as a `preparation` flag, skipped defaults), and the domain must stay free of serde so that a
/// stored document cannot build a `Job` without going through its invariants.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JobDoc {
    harness: orquesta_domain::harness::Harness,
    model: String,
    task: String,
    /// The cap in whole micro-USD (F1.3): no `f64` on disk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    max_cost_micro_usd: Option<u64>,
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    self_grown: u32,
    stage: orquesta_domain::job::Stage,
    author_session: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    approval: Option<orquesta_domain::job::Approval>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    previous_approvals: Vec<orquesta_domain::job::Approval>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    module: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "orquesta_domain::scope::Scope::is_pristine"
    )]
    scope: orquesta_domain::scope::Scope,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rejection: Option<orquesta_domain::job::Rejection>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    archived: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    baselines: Option<orquesta_domain::baselines::Last>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    preparation: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    part_of: Vec<orquesta_domain::links::Origin>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    intent: Option<String>,
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    up_to_date_unix: u64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    require_verification: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    halt: Option<orquesta_core::Text>,
}

fn is_zero_u32(n: &u32) -> bool {
    *n == 0
}

fn is_zero_u64(n: &u64) -> bool {
    *n == 0
}

const MICRO: f64 = 1_000_000.0;

/// USD to micro-USD. A valid cap is finite and positive; the domain rejects an invalid one.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a cost cap is finite, positive and far below u64::MAX micro-USD"
)]
fn usd_to_micro(usd: f64) -> u64 {
    (usd * MICRO).round() as u64
}

#[expect(
    clippy::cast_precision_loss,
    reason = "a cap in micro-USD is far below 2^53"
)]
fn micro_to_usd(micro: u64) -> f64 {
    micro as f64 / MICRO
}

impl JobDoc {
    pub fn from_job(t: &Job) -> Self {
        let p = t.parts();
        Self {
            harness: p.harness,
            model: p.model,
            task: p.task,
            // ponytail: a valid cap is finite and positive; rounding to micro-USD is exact for any
            // amount a person writes.
            max_cost_micro_usd: p.max_cost.map(usd_to_micro),
            self_grown: p.self_grown,
            stage: p.stage,
            author_session: p.author_session,
            approval: p.approval,
            previous_approvals: p.previous_approvals,
            module: p.module,
            scope: p.scope,
            rejection: p.rejection,
            archived: p.archived,
            baselines: p.baselines,
            preparation: p.kind.is_preparation(),
            part_of: p.part_of,
            intent: p.intent,
            up_to_date_unix: p.up_to_date_unix,
            require_verification: p.require_verification,
            halt: p.halt,
        }
    }

    /// The domain job, with its required invariants.
    ///
    /// Why `&self`: the document stays in the transaction's state (`Section::job_if_exists` reads it
    /// without taking it), so building the job copies the fields.
    pub fn to_job(&self, t: &OpenJob) -> R<Job> {
        use orquesta_domain::job::{JobKind, JobParts};
        let d = self.clone();
        Job::from_parts(JobParts {
            harness: d.harness,
            model: d.model,
            task: d.task,
            max_cost: d.max_cost_micro_usd.map(micro_to_usd),
            self_grown: d.self_grown,
            stage: d.stage,
            author_session: d.author_session,
            approval: d.approval,
            previous_approvals: d.previous_approvals,
            module: d.module,
            scope: d.scope,
            rejection: d.rejection,
            archived: d.archived,
            baselines: d.baselines,
            kind: if d.preparation {
                JobKind::Preparation
            } else {
                JobKind::Common
            },
            part_of: d.part_of,
            intent: d.intent,
            up_to_date_unix: d.up_to_date_unix,
            require_verification: d.require_verification,
            halt: d.halt,
        })
        .map_err(|e| Error::InvalidJob {
            path: path(t),
            reason: e.to_string(),
        })
    }
}

/// The job's plans, as the YAML text written by a person or an agent: the draft (what gets edited),
/// the proposal (against which the edited lines are counted) and the approved one (the one that
/// runs). Typing them is step 6 of review 11.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plans {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proposal: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approved: Option<String>,
}

/// Which of the plans.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plan {
    Draft,
    Proposal,
    Approved,
}

impl Plan {
    /// The name the UI and the evidence use for it (the file it was before).
    pub fn name(self) -> &'static str {
        match self {
            Plan::Draft => orquesta_core::paths::COMBINATION,
            Plan::Proposal => crate::names::PROPOSED_COMBINATION,
            Plan::Approved => orquesta_core::paths::APPROVED_COMBINATION,
        }
    }

    pub fn by_name(name: &str) -> Option<Plan> {
        [Plan::Draft, Plan::Proposal, Plan::Approved]
            .into_iter()
            .find(|p| p.name() == name)
    }
}

impl Plans {
    fn empty(&self) -> bool {
        self.draft.is_none() && self.proposal.is_none() && self.approved.is_none()
    }

    /// The plan that governs: the approved one if there is one, otherwise the draft. It is the only
    /// rule of "the job's plan" for whoever does not decide what runs (review 11, C3.1).
    pub fn current(&self) -> Option<(Plan, &String)> {
        [Plan::Approved, Plan::Draft]
            .into_iter()
            .find_map(|p| self.get(p).map(|t| (p, t)))
    }

    pub fn get(&self, p: Plan) -> Option<&String> {
        match p {
            Plan::Draft => self.draft.as_ref(),
            Plan::Proposal => self.proposal.as_ref(),
            Plan::Approved => self.approved.as_ref(),
        }
    }

    pub fn put(&mut self, p: Plan, text: Option<String>) {
        *match p {
            Plan::Draft => &mut self.draft,
            Plan::Proposal => &mut self.proposal,
            Plan::Approved => &mut self.approved,
        } = text;
    }
}

/// A job's plan, from a consistent read of the document (without lock).
pub fn plan(t: &OpenJob, p: Plan) -> R<Option<String>> {
    Ok(read(t)?.plans.get(p).cloned())
}

pub fn path(t: &OpenJob) -> PathBuf {
    t.state()
}

/// The document's bytes: always the same for the same value.
pub fn serialize(t: &OpenJob, e: &JobState) -> R<Vec<u8>> {
    let mut b = serde_json::to_vec_pretty(e).map_err(|source| Error::StateNotSerializable {
        id: t.id().to_string(),
        source,
    })?;
    b.push(b'\n');
    Ok(b)
}

fn interpret(p: &Path, bytes: &[u8]) -> R<JobState> {
    let bad = |source| Error::MalformedState {
        path: p.to_path_buf(),
        source,
    };
    let v: serde_json::Value = serde_json::from_slice(bytes).map_err(bad)?;
    let schema = v
        .get("schema")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0);
    if schema != u64::from(SCHEMA) {
        return Err(Error::OtherSchema {
            path: p.to_path_buf(),
            schema,
        });
    }
    let mut e: JobState = serde_json::from_value(v).map_err(bad)?;
    normalize_ids(&mut e.decisions);
    Ok(e)
}

fn normalize_ids(d: &mut [Decision]) {
    for x in d {
        if let Some(n) = id_number(&x.id) {
            x.id = format!("Q-{n}");
        }
    }
}

/// The document on disk and its bytes, if it exists. It does not migrate nor take the lock.
pub fn read_raw(t: &OpenJob) -> R<Option<(JobState, Vec<u8>)>> {
    let p = path(t);
    let Some(bytes) = orquesta_core::file::read_bytes(&p).if_exists()? else {
        return Ok(None);
    };
    Ok(Some((interpret(&p, &bytes)?, bytes)))
}

/// Writes the document at once. Only the transaction calls it, with the lock taken.
pub fn write(t: &OpenJob, bytes: &[u8]) -> R<()> {
    let p = path(t);
    if let Some(parent) = p.parent() {
        orquesta_core::io(std::fs::create_dir_all(parent), parent)?;
    }
    Ok(orquesta_core::file::write_atomic_bytes(&p, bytes)?)
}

/// A consistent read of the document, without lock: the write is a rename, so one sees either the
/// whole previous version or the new one.
pub fn read(t: &OpenJob) -> R<JobState> {
    Ok(read_raw(t)?.map(|(e, _)| e).unwrap_or_default())
}

/// This crate's error codes with their class, for the error table
/// (`crates/orquesta/tests/errores.rs`).
pub fn error_codes() -> Vec<(&'static str, Option<orquesta_core::Kind>)> {
    [Error::CODES].concat()
}

/// For the engine's tests: they write a part of the document by hand, named like the file it was
/// (`job.yaml`, `decisions.yaml` or `inherited.yaml`).
#[cfg(any(test, feature = "test-support"))]
pub mod test_support;

#[cfg(test)]
mod tests {
    use super::*;

    fn with_section<T>(root: &Path, id: &JobId, f: impl FnOnce(&Section) -> R<T>) -> R<T> {
        transaction(&orquesta_core::Owner::for_test(), root, id, f)
    }
    use orquesta_core::JobId;
    use orquesta_core::paths::Project;

    const JOB: &str = "harness: claude\nmodel: m\ntask: t\nstage: ready\nauthor_session: s\n";
    const DECISIONS: &str =
        "- {id: Q-1, question: q, level: free, depends: x, step: author, mark: open, unix: 1}\n";

    fn with_job(root: &Path) -> OpenJob {
        let t = Project::new(root).job(&JobId::new("t").unwrap());
        std::fs::create_dir_all(t.dir()).unwrap();
        test_support::write_old(&t, crate::names::JOB_YAML, JOB);
        test_support::write_old(&t, crate::names::DECISIONS, DECISIONS);
        t
    }

    #[test]
    fn transaction_without_changes_does_not_rewrite_and_failing_one_does_not_write() {
        let d = tempfile::tempdir().unwrap();
        let t = with_job(d.path());
        with_section(t.root(), t.id(), |_| Ok(())).unwrap();
        let before = std::fs::read(path(&t)).unwrap();
        with_section(t.root(), t.id(), |s| s.load_job().map(|_| ())).unwrap();
        assert_eq!(
            std::fs::read(path(&t)).unwrap(),
            before,
            "leer no cambia bytes"
        );
        let r: R<()> = with_section(t.root(), t.id(), |s| {
            let mut x = s.load_job()?;
            x.task = "otra".into();
            s.save_job(&x)?;
            s.save_decisions(&[])?;
            Err(Error::InjectedFailure)
        });
        assert!(r.is_err());
        assert_eq!(std::fs::read(path(&t)).unwrap(), before, "nada a medias");
    }

    #[test]
    fn document_of_other_schema_is_not_opened() {
        let d = tempfile::tempdir().unwrap();
        let t = Project::new(d.path()).job(&JobId::new("t").unwrap());
        std::fs::create_dir_all(t.dir()).unwrap();
        for schema in [1, SCHEMA + 1] {
            std::fs::write(
                path(&t),
                format!("{{\"schema\": {schema}, \"version\": 1}}\n"),
            )
            .unwrap();
            let e = read(&t).unwrap_err();
            assert_eq!(e.kind(), orquesta_core::Kind::Conflict, "{e}");
        }
    }

    /// Review 11, C4.1 and F10.6: an `approved` without its approval is not a valid job; before, it
    /// was read anyway and the view showed a job approved by nobody.
    #[test]
    fn approved_without_approval_is_not_read() {
        let d = tempfile::tempdir().unwrap();
        let t = Project::new(d.path()).job(&JobId::new("t").unwrap());
        std::fs::create_dir_all(t.dir()).unwrap();
        std::fs::write(
            path(&t),
            format!(r#"{{"schema": {SCHEMA}, "version": 1, "job": {{"harness": "claude", "model": "m", "task": "t", "stage": "approved", "author_session": ""}}}}"#),
        )
        .unwrap();
        let e = load(d.path(), t.id()).unwrap_err();
        assert!(e.to_string().contains("approval"), "{e}");
    }

    /// F1.3: amounts are stored in whole micro-USD.
    #[test]
    fn cap_is_stored_in_micro_usd() {
        let d = tempfile::tempdir().unwrap();
        let t = Project::new(d.path()).job(&JobId::new("t").unwrap());
        std::fs::create_dir_all(t.dir()).unwrap();
        std::fs::write(
            path(&t),
            format!(r#"{{"schema": {SCHEMA}, "version": 1, "job": {{"harness": "claude", "model": "m", "task": "t", "stage": "ready", "author_session": "", "max_cost_micro_usd": 1250000}}}}"#),
        )
        .unwrap();
        assert_eq!(load(d.path(), t.id()).unwrap().max_cost(), Some(1.25));
        with_section(t.root(), t.id(), |s| {
            let mut x = s.load_job()?;
            x.task = "otra".into();
            s.save_job(&x)?;
            Ok(())
        })
        .unwrap();
        let text = std::fs::read_to_string(path(&t)).unwrap();
        assert!(text.contains("\"max_cost_micro_usd\": 1250000"), "{text}");
        assert!(text.contains(&format!("\"schema\": {SCHEMA}")), "{text}");
    }

    use super::test_support::doc_from_yaml;

    /// The job's on-disk format belongs to the store: `preparation: true` is the class and the
    /// rejection keeps its stage (before, the domain tested it with its own serde).
    #[test]
    fn preparation_job_with_rejection_is_read_and_written_equal() {
        let d = tempfile::tempdir().unwrap();
        let ta = Project::new(d.path()).job(&JobId::new("t").unwrap());
        let doc = doc_from_yaml(
            "harness: claude\nmodel: m\ntask: t\nstage: proposal\nauthor_session: s\npreparation: true\nrejection:\n  reason: no\n  unix: 1\n  stage: proposal\n",
        );
        let t = doc.to_job(&ta).unwrap();
        assert!(t.kind.is_preparation());
        assert_eq!(
            t.rejection().unwrap().stage,
            orquesta_domain::job::Stage::Proposal
        );
        let written = serde_json::to_string(&JobDoc::from_job(&t)).unwrap();
        assert!(written.contains("\"preparation\":true"), "{written}");
        let common =
            doc_from_yaml("harness: claude\nmodel: m\ntask: t\nstage: ready\nauthor_session: s\n");
        let written =
            serde_json::to_string(&JobDoc::from_job(&common.to_job(&ta).unwrap())).unwrap();
        assert!(!written.contains("preparacion"), "{written}");
    }

    /// A job with all its fields (the domain fixture) is read whole, with each stage and each
    /// harness with its name.
    #[test]
    fn job_with_all_its_fields_is_read_whole() {
        const OLD: &str = include_str!("../../orquesta-domain/tests/format/job.yaml");
        let d = tempfile::tempdir().unwrap();
        let ta = Project::new(d.path()).job(&JobId::new("t").unwrap());
        let doc = doc_from_yaml(OLD);
        let t = doc.to_job(&ta).unwrap();
        assert_eq!(t.max_cost(), Some(12.5));
        assert_eq!(t.previous_approvals().len(), 1);
        assert_eq!(t.rejection().unwrap().step.as_deref(), Some("implement"));
        assert!(t.archived && t.kind.is_preparation());
        assert_eq!(t.part_of.len(), 1);
        assert_eq!(t.up_to_date_unix, 1_762_200_000);
        let doc = serde_json::to_string(&JobDoc::from_job(&t)).unwrap();
        assert!(doc.contains("\"max_cost_micro_usd\":12500000"), "{doc}");
        for stage in [
            "approved", "closed", "proposal", "ready", "paused", "run", "wait",
        ] {
            let y = OLD.replacen("\nstage: wait\n", &format!("\nstage: {stage}\n"), 1);
            assert_eq!(doc_from_yaml(&y).to_job(&ta).unwrap().stage().name(), stage);
        }
        for harness in ["claude", "opencode", "agy"] {
            let y = OLD.replacen("harness: claude\n", &format!("harness: {harness}\n"), 1);
            assert_eq!(
                doc_from_yaml(&y).to_job(&ta).unwrap().harness.name(),
                harness
            );
        }
    }
}
