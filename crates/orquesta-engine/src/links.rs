//! The origins of a job: which other jobs, perhaps from other projects, it is part_of.

pub mod error;
mod halted;
use crate::R;
use crate::decisions as decisions_engine;
use crate::job;
pub use error::Error;
pub use halted::{halted_origins, require_origins_not_halted};
use orquesta_core::file::agent;
use orquesta_core::paths::Project;
use orquesta_core::{Discard, Discardable, JobId};
use orquesta_domain::links::Origin;
use orquesta_env::git;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

fn canonical(p: &Path) -> R<PathBuf> {
    Ok(orquesta_core::file::canonical(p)?)
}

/// Each value is `job` (same project) or `job@/path/to/project`.
pub fn resolve_part_of(root: &Path, values: &[String]) -> R<Vec<Origin>> {
    let mut v = Vec::new();
    for value in values {
        let (id, other) = match value.split_once('@') {
            Some((id, path)) => (id, Some(path)),
            None => (value.as_str(), None),
        };
        let tid = job::verify_id(id)?;
        let r = canonical(other.map_or(root, Path::new))?;
        if !crate::job::persistence::exists(&Project::new(&r).job(&tid)) {
            return Err(crate::links::error::Error::OriginNotFound {
                id: id.to_string(),
                root: r.display().to_string(),
            }
            .into());
        }
        if v.iter()
            .any(|o: &Origin| o.root == r.to_string_lossy() && o.job == id)
        {
            return Err(crate::links::error::Error::RepeatedOrigin { id: id.to_string() }.into());
        }
        v.push(Origin {
            root: r.to_string_lossy().into_owned(),
            project: orquesta_env::project::ensure(&r)?,
            job: id.to_string(),
            seen: None,
        });
    }
    Ok(v)
}

/// Where an origin's project is today: the one the app registry knows by its id, if it has
/// one, and otherwise the path saved when linking.
pub(crate) fn root_of(o: &Origin) -> PathBuf {
    orquesta_env::project::path_of(&o.project).unwrap_or_else(|| PathBuf::from(&o.root))
}

/// The transitive origins, without repeats, the closest first. An origin that cannot be read
/// (deleted, or a project that moved) is skipped: it does not prevent working with the rest.
pub fn origins(root: &Path, id: &str) -> R<Vec<(PathBuf, String)>> {
    let mut seen: Vec<(PathBuf, String)> = Vec::new();
    let mut tail = std::collections::VecDeque::from([(root.to_path_buf(), id.to_string())]);
    while let Some((r, t)) = tail.pop_front() {
        let Some(trab) = job::load(&r, &crate::job::verify_id(&t)?).discard(Discard::Accessory)
        else {
            continue;
        };
        for o in trab.part_of {
            let pair = (root_of(&o), o.job);
            if !seen.contains(&pair) {
                seen.push(pair.clone());
                tail.push_back(pair);
            }
        }
    }
    Ok(seen)
}

/// Fails if any of the new origins is already part_of `(raiz, id)`, directly or indirectly, or if
/// in the chain, counting `id`, there are two jobs with the same id in different projects: the
/// inherited questions (`<t>/Q-n`) and the marks are named only by id.
pub fn validate_acyclic(root: &Path, id: &str, part_of: &[Origin]) -> R<()> {
    let yo = (
        canonical(root)
            .discard(Discard::Accessory)
            .unwrap_or_else(|| root.to_path_buf()),
        id.to_string(),
    );
    let mut all = vec![yo.clone()];
    for o in part_of {
        let r = root_of(o);
        let mut chain = origins(&r, &o.job)?;
        chain.push((r, o.job.clone()));
        if chain.contains(&yo) {
            return Err(crate::links::error::Error::Cycle {
                job: o.job.clone(),
                id: id.to_string(),
            }
            .into());
        }
        for (r, t) in chain {
            if let Some((other, _)) = all.iter().find(|(x, u)| u == &t && x != &r) {
                return Err(crate::links::error::Error::AmbiguousOrigin {
                    job: t.clone(),
                    other: other.display().to_string(),
                    root: r.display().to_string(),
                }
                .into());
            }
            all.push((r, t));
        }
    }
    Ok(())
}

/// What a direct origin left: its files, what was deleted, and the handoff notes of its steps.
pub struct FromOrigin {
    pub job: String,
    pub root: PathBuf,
    pub files: Vec<PathBuf>,
    pub deleted_files: Vec<String>,
    pub notes: Vec<(String, String)>,
    /// False if the job can no longer be read: the dependent one warns and carries on with what it has.
    pub accessible: bool,
}

pub fn from_origins(root: &Path, id: &JobId) -> Vec<FromOrigin> {
    let Some(t) = job::load(root, id).discard(Discard::View) else {
        return Vec::new();
    };
    t.part_of
        .iter()
        .map(|o| {
            let r = root_of(o);
            let mut d = FromOrigin {
                job: o.job.clone(),
                root: r.clone(),
                files: Vec::new(),
                deleted_files: Vec::new(),
                notes: Vec::new(),
                accessible: false,
            };
            let Some(oid) = crate::job::verify_id(&o.job).discard(Discard::NotTheShape) else {
                return d;
            };
            let Some(repos_in) = crate::changes::state(&r, &oid).discard(Discard::View) else {
                return d;
            };
            d.accessible = true;
            for a in repos_in.iter().flat_map(|x| &x.files) {
                let path = r.join(&a.file);
                // It is mounted in the dependent's container: an origin's symlink cannot carry a
                // file from outside the project (review 10, B01).
                let is_file = agent::is_file(&r, &a.file)
                    .discard(Discard::SafeSide)
                    .unwrap_or(false);
                if a.deleted || !is_file {
                    d.deleted_files.push(path.to_string_lossy().into_owned());
                } else {
                    d.files.push(path);
                }
            }
            let mut notes: Vec<PathBuf> =
                orquesta_core::file::list(Project::new(&r).job(&oid).notes())
                    .if_exists()
                    .discard(Discard::View)
                    .flatten()
                    .unwrap_or_default()
                    .into_iter()
                    .map(|e| e.path())
                    .filter(|p| p.extension().is_some_and(|x| x == "md"))
                    .collect();
            notes.sort();
            for n in notes {
                if let (Some(step), Some(text)) = (
                    n.file_stem(),
                    agent::read_text(
                        &Project::new(&r).job(&oid).notes(),
                        n.file_name().unwrap_or_default(),
                        agent::CAP,
                    )
                    .require()
                    .discard(Discard::View),
                ) && !text.trim().is_empty()
                {
                    d.notes.push((step.to_string_lossy().into_owned(), text));
                }
            }
            d
        })
        .collect()
}

/// What is stored of an approved file: the text, so it can be diffed, or only its hash if it is
/// binary or large.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Content {
    Text(String),
    Hash(u64),
}

/// The deliverable as it was when approved; the keys are paths relative to the root.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OriginSnapshot {
    pub unix: u64,
    pub files: BTreeMap<String, Content>,
}

const MAX_TEXT: usize = 1024 * 1024;

fn snapshot_path(root: &Path, id: &JobId) -> PathBuf {
    Project::new(root).job(id).approved()
}

/// Saves the deliverable's files that exist (deleted ones are not included) with the `unix` of the
/// approval, so that whoever depends on it can later see what changed since they took it.
pub(crate) fn save_snapshot(root: &Path, id: &JobId, unix: u64) -> R<()> {
    let mut files = BTreeMap::new();
    for a in crate::changes::state(root, id)?
        .iter()
        .flat_map(|r| &r.files)
        .filter(|a| !a.deleted)
    {
        // A file that is no longer there is skipped; one that is there but cannot be read is an
        // error: the snapshot must not end up incomplete without warning.
        let Some(bytes) = agent::read_as_git(root, &a.file, agent::CAP).if_exists()? else {
            continue;
        };
        let c = match String::from_utf8(bytes) {
            Ok(t) if t.len() <= MAX_TEXT => Content::Text(t),
            Ok(t) => Content::Hash(orquesta_core::fnv_bytes(t.as_bytes())),
            Err(e) => Content::Hash(orquesta_core::fnv_bytes(e.as_bytes())),
        };
        files.insert(a.file.clone(), c);
    }
    let json = serde_json::to_string(&OriginSnapshot { unix, files })
        .map_err(|source| crate::links::error::Error::SnapshotNotSerialized { source })?;
    Ok(orquesta_core::file::write_atomic(
        &snapshot_path(root, id),
        &json,
    )?)
}

/// The snapshot of `id`'s approval, if there is one; one that exists but cannot be read is an error.
pub fn read_snapshot(root: &Path, id: &JobId) -> R<Option<OriginSnapshot>> {
    Ok(orquesta_core::file::read_json(&snapshot_path(root, id)).if_exists()?)
}

/// A direct origin whose approved deliverable changed since what the dependent one took.
pub struct ChangedOrigin {
    pub job: String,
    pub root: PathBuf,
    pub unix: u64,
    old: Option<OriginSnapshot>,
    /// `None` if the origin is approved but has no snapshot of that approval.
    new: Option<OriginSnapshot>,
}

impl ChangedOrigin {
    /// The diff comes out with `git diff` per file: only the step asks for it, not every query
    /// from one that already knows, by comparing the snapshots, that it changed.
    pub fn diff(&self) -> String {
        match &self.new {
            None => format!(
                "there is no snapshot of the approved deliverable of `{}`",
                self.job
            ),
            Some(new) => diff_of(self.old.as_ref(), new),
        }
    }
}

/// What reached a job since it was brought up to date: question ids (own `Q-n`, inherited
/// `t/Q-n`), origins with changes, and origins that can no longer be read (`t` in `root`).
pub struct News {
    pub questions: Vec<String>,
    pub origins: Vec<ChangedOrigin>,
    pub inaccessible: Vec<String>,
}

/// Where the dependent one keeps what it took from an origin. The root's hash keeps two origins
/// with the same id from different projects from overwriting each other.
fn copy_path(root: &Path, id: &JobId, o: &Origin) -> PathBuf {
    let h = orquesta_core::fnv_bytes(o.root.as_bytes()) & 0xffff_ffff;
    Project::new(root)
        .job(id)
        .origins()
        .join(format!("{}-{h:08x}.json", o.job))
}

fn read_copy(root: &Path, id: &JobId, o: &Origin) -> R<Option<OriginSnapshot>> {
    Ok(orquesta_core::file::read_json(&copy_path(root, id, o)).if_exists()?)
}

/// The origin's snapshot is only valid if it is the one from its current approval: a snapshot
/// written by an approval that could not be saved afterwards does not count.
/// An origin that no longer exists or is not approved brings no news (`None`); one that cannot be
/// read is an error.
fn current_snapshot(o: &Origin) -> R<Option<(u64, Option<OriginSnapshot>)>> {
    let oid = crate::job::verify_id(&o.job)?;
    let t = match job::load(Path::new(&o.root), &oid) {
        Ok(t) => t,
        Err(e) if e.kind() == crate::Kind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let Some(aprob) = t.approval().map(|a| a.unix) else {
        return Ok(None);
    };
    let f = read_snapshot(Path::new(&o.root), &oid)?.filter(|f| f.unix == aprob);
    Ok(Some((aprob, f)))
}

pub fn news(root: &Path, id: &JobId) -> R<News> {
    use orquesta_domain::decisions::Mark;
    let t = job::load(root, id)?;
    let mut questions: Vec<String> = decisions_engine::load(root, id)?
        .into_iter()
        .filter(|d| d.to_apply())
        .map(|d| d.id)
        .collect();

    let declared = decisions_engine::load_inherited(root, id)?;
    // Without a git repo there is nowhere to look for marks: that is the same as having none.
    let mut marks: Option<BTreeMap<String, Vec<(String, usize)>>> = None;
    let mut inaccessible = Vec::new();
    // Language-neutral on purpose: it is shown inside both the en and es texts (same `job@path` form as `--part-of`).
    let lost = |o: &str, r: &Path| format!("`{o}`@{}", r.display());
    for (r, o) in origins(root, id)? {
        // An inherited one from a lost origin cannot vanish silently.
        let Some(oid) = crate::job::verify_id(&o).discard(Discard::NotTheShape) else {
            inaccessible.push(lost(&o, &r));
            continue;
        };
        let original = job::load(&r, &oid).discard(Discard::SafeSide);
        if original.is_none() {
            inaccessible.push(lost(&o, &r));
            continue;
        }
        // Decisions that cannot be read make the origin inaccessible, not "no decisions" (phase 8s).
        let Some(ds) = decisions_engine::load(&r, &oid).discard(Discard::SafeSide) else {
            inaccessible.push(lost(&o, &r));
            continue;
        };
        for d in ds {
            let hid = format!("{o}/{}", d.id);
            let h = declared.iter().find(|h| h.id == hid);
            // An assumption this job chose is its own: it arrives even if there are no marks yet.
            if h.and_then(|h| h.assumption_unix)
                .is_some_and(|u| u > t.up_to_date_unix)
            {
                questions.push(hid);
                continue;
            }
            let last = d.history.iter().map(|c| c.unix).fold(d.unix, u64::max);
            if d.mark == Mark::Open || last <= t.up_to_date_unix {
                continue;
            }
            let visible = h.is_some()
                || marks
                    .get_or_insert_with(|| {
                        decisions_engine::current_marks(root, id)
                            .discard(Discard::Accessory)
                            .unwrap_or_default()
                    })
                    .contains_key(&hid);
            if visible {
                questions.push(hid);
            }
        }
    }

    Ok(News {
        questions,
        origins: changed_of(root, id, &t)?,
        inaccessible,
    })
}

/// The direct origins approved again, with a different deliverable, since the dependent took them:
/// its base is out of date. The views ask for this alone; [`news`] adds the questions.
pub fn changed_origins(root: &Path, id: &JobId) -> R<Vec<ChangedOrigin>> {
    changed_of(root, id, &job::load(root, id)?)
}

fn changed_of(root: &Path, id: &JobId, t: &orquesta_domain::job::Job) -> R<Vec<ChangedOrigin>> {
    let mut changed = Vec::new();
    for o in &t.part_of {
        let Some((aprob, snapshot)) = current_snapshot(o)? else {
            continue;
        };
        if aprob <= o.seen.unwrap_or(0) {
            continue;
        }
        let old = match snapshot {
            Some(_) => read_copy(root, id, o)?,
            None => None,
        };
        if let (Some(v), Some(n)) = (&old, &snapshot)
            && v.files == n.files
        {
            continue;
        }
        changed.push(ChangedOrigin {
            job: o.job.clone(),
            root: PathBuf::from(&o.root),
            unix: aprob,
            old,
            new: snapshot,
        });
    }
    Ok(changed)
}

/// What changed between the dependent one's copy and the new approved snapshot. Only what was
/// approved travels: the origin's live file is not looked at.
fn diff_of(old: Option<&OriginSnapshot>, new: &OriginSnapshot) -> String {
    let empty = BTreeMap::new();
    let old_files = old.map_or(&empty, |v| &v.files);
    let mut out = Vec::new();
    for (a, new) in &new.files {
        match (old_files.get(a), new) {
            (None, _) => out.push(format!("new {a}")),
            (Some(v), n) if v == n => {}
            (Some(Content::Text(v)), Content::Text(n)) => out.push(diff_text(v, n, a)),
            _ => out.push(format!("changed {a} (binary)")),
        }
    }
    out.extend(
        old_files
            .keys()
            .filter(|a| !new.files.contains_key(*a))
            .map(|a| format!("deleted {a}")),
    );
    out.join("\n")
}

fn diff_text(old: &str, new: &str, name: &str) -> String {
    // Why: `git diff --no-index` takes two paths, and orquesta_env::git only launches git (it owns no
    // content), so the two texts go to a scratch folder here. ponytail: files per diff; few change at once.
    let tmp = std::env::temp_dir().join(format!(
        "orquesta-diff-{}-{}",
        std::process::id(),
        orquesta_core::now()
            .duration_since(std::time::UNIX_EPOCH)
            .discard(Discard::Accessory)
            .map_or(0, |d| d.as_nanos())
    ));
    let (a, b) = (tmp.join("old"), tmp.join("new"));
    // `create_dir` and not `create_dir_all`: if the name already exists it is not ours; it is neither used nor deleted.
    let out = match fs::create_dir(&tmp) {
        Err(e) => Err(e.to_string()),
        Ok(()) => {
            // `a` and `b` go to `tmp`, which is deleted below; it is never state in `.orquesta/`.
            let out = orquesta_core::file::write_atomic(&a, old)
                .and_then(|()| orquesta_core::file::write_atomic(&b, new))
                .map_err(|e| e.to_string())
                .and_then(|()| {
                    // `git diff --no-index` exits with 1 when there are differences: that is success.
                    git::diff_no_index(&a, &b).map_err(|e| e.to_string())
                });
            fs::remove_dir_all(&tmp).ignore(Discard::Cleanup); // ignored: temp cleanup; result already computed
            out
        }
    };
    // It is only shown: without a diff, it says that it changed and that it could not be computed.
    match out.discard(Discard::View) {
        Some(o) if o.status.code().is_some_and(|c| c <= 1) => format!(
            "changed {name}\n{}",
            String::from_utf8_lossy(&o.stdout).trim_end()
        ),
        _ => format!("changed {name} (could not compute the diff)"),
    }
}

/// Saves what the dependent one took from a direct origin and marks it as seen. Without a current
/// approval there is nothing to take.
pub(crate) fn take_from_origin(root: &Path, id: &JobId, o: &mut Origin, from: u64) -> R<()> {
    let Some((aprob, snapshot)) = current_snapshot(o)? else {
        return Ok(());
    };
    // What was approved after `from` arrived while the step was running: it stays for the next one.
    if aprob > from {
        return Ok(());
    }
    if let Some(f) = snapshot {
        let json = serde_json::to_string(&f)
            .map_err(|source| crate::links::error::Error::SnapshotNotSerialized { source })?;
        let p = copy_path(root, id, o);
        if let Some(dir) = p.parent() {
            orquesta_core::io(fs::create_dir_all(dir), dir)?;
        }
        orquesta_core::file::write_atomic(&p, &json)?;
    }
    o.seen = Some(aprob);
    Ok(())
}

/// Takes the current version of each direct origin and brings itself up to date at `from`.
pub fn take_up_to_date(owner: &orquesta_core::Owner, root: &Path, id: &JobId, from: u64) -> R<()> {
    job::persistence::modify(owner, root, id, |t| {
        for o in &mut t.part_of {
            take_from_origin(root, id, o, from)?;
        }
        // The step's author may have received decisions newer than `from` when building its prompt.
        t.up_to_date_unix = t.up_to_date_unix.max(from);
        Ok(())
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    fn id(s: &str) -> JobId {
        JobId::new(s).unwrap()
    }

    use super::*;

    fn project(jobs: &[(&str, &[Origin])]) -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        for (id, de) in jobs {
            save(d.path(), &JobId::new(id).unwrap(), de);
        }
        d
    }

    fn save(root: &Path, id: &JobId, de: &[Origin]) {
        let dir = orquesta_core::paths::Project::new(root).job(id).dir();
        fs::create_dir_all(&dir).unwrap();
        let mut y =
            "harness: claude\nmodel: m\ntask: t\nstage: run\nauthor_session: s\n".to_string();
        if !de.is_empty() {
            y.push_str(&format!(
                "part_of: {}\n",
                serde_json::to_string(de).unwrap()
            ));
        }
        crate::store::test_support::write_to(&dir, "job.yaml", &y);
    }

    fn o(root: &Path, t: &str) -> Origin {
        Origin {
            root: root.to_string_lossy().into_owned(),
            project: "p".into(),
            job: t.into(),
            seen: None,
        }
    }

    #[test]
    fn resolve_accepts_same_project_and_other_with_at_sign() {
        let (a, b) = (project(&[("a", &[])]), project(&[("a", &[])]));
        let other = format!("a@{}", b.path().display());
        let v = resolve_part_of(a.path(), &["a".into(), other]).unwrap();
        assert_eq!(v.len(), 2);
        assert_ne!(v[0].root, v[1].root);
        assert_eq!(
            v[0].root,
            a.path().canonicalize().unwrap().to_string_lossy()
        );
    }

    #[test]
    fn resolve_rejects_a_job_that_does_not_exist() {
        let a = project(&[("a", &[])]);
        let e = resolve_part_of(a.path(), &["x".into()]).unwrap_err();
        assert!(
            e.message(orquesta_core::Locale::En)
                .contains("`x` does not exist"),
            "{e}"
        );
    }

    #[test]
    fn origins_are_transitive_and_without_repeats() {
        let d = project(&[("a", &[])]);
        let r = d.path();
        save(r, &id("b"), &[o(r, "a")]);
        save(r, &id("c"), &[o(r, "b"), o(r, "a")]);
        let v = origins(r, "c").unwrap();
        assert_eq!(
            v,
            vec![(r.to_path_buf(), "b".into()), (r.to_path_buf(), "a".into())]
        );
    }

    #[test]
    fn a_cycle_is_rejected() {
        let d = project(&[("a", &[])]);
        let r = d.path().canonicalize().unwrap();
        save(&r, &id("b"), &[o(&r, "a")]);
        let e = validate_acyclic(&r, "a", &[o(&r, "b")]).unwrap_err();
        assert!(
            e.message(orquesta_core::Locale::En).contains("cycle"),
            "{e}"
        );
    }

    #[test]
    fn resolve_rejects_odd_and_repeated_ids() {
        let a = project(&[("a", &[])]);
        let e = resolve_part_of(a.path(), &["../x".into()]).unwrap_err();
        assert!(
            e.message(orquesta_core::Locale::En)
                .contains("invalid job id"),
            "{e}"
        );
        let e = resolve_part_of(a.path(), &["a".into(), "a".into()]).unwrap_err();
        assert!(
            e.message(orquesta_core::Locale::En).contains("is repeated"),
            "{e}"
        );
    }

    #[test]
    fn a_missing_origin_does_not_halt_the_others() {
        let d = project(&[("a", &[])]);
        let r = d.path();
        save(r, &id("c"), &[o(r, "ghost"), o(r, "a")]);
        let v = origins(r, "c").unwrap();
        assert!(v.contains(&(r.to_path_buf(), "a".into())));
    }

    #[test]
    fn a_transitive_cycle_is_rejected() {
        let d = project(&[("a", &[])]);
        let r = d.path().canonicalize().unwrap();
        save(&r, &id("b"), &[o(&r, "a")]);
        save(&r, &id("c"), &[o(&r, "b")]);
        let e = validate_acyclic(&r, "a", &[o(&r, "c")]).unwrap_err();
        assert!(
            e.message(orquesta_core::Locale::En).contains("cycle"),
            "{e}"
        );
    }

    #[test]
    fn two_origins_with_same_id_from_distinct_projects_are_rejected() {
        let (a, b) = (project(&[("t1", &[])]), project(&[("t1", &[])]));
        let (ra, rb) = (
            a.path().canonicalize().unwrap(),
            b.path().canonicalize().unwrap(),
        );
        // Direct.
        let e = validate_acyclic(&ra, "dep", &[o(&ra, "t1"), o(&rb, "t1")]).unwrap_err();
        assert!(
            e.to_string().contains("`t1`") && e.to_string().contains("ambiguo"),
            "{e}"
        );
        // Transitive: `x` in b is part_of b's `t1`.
        save(&rb, &id("x"), &[o(&rb, "t1")]);
        let e = validate_acyclic(&ra, "dep", &[o(&ra, "t1"), o(&rb, "x")]).unwrap_err();
        assert!(e.to_string().contains("`t1`"), "{e}");
        // With the job itself: `t1` in a cannot be part_of b's `t1`.
        let e = validate_acyclic(&ra, "t1", &[o(&rb, "t1")]).unwrap_err();
        assert!(e.to_string().contains("`t1`"), "{e}");
        assert!(validate_acyclic(&ra, "dep", &[o(&ra, "t1"), o(&rb, "x")]).is_err());
        validate_acyclic(&ra, "dep", &[o(&rb, "x")]).unwrap();
    }

    #[test]
    fn snapshot_saves_text_and_hash_of_binaries() {
        let d = project(&[("a", &[])]);
        fs::write(d.path().join("n.md"), "hello").unwrap();
        fs::write(d.path().join("b.bin"), [0xff, 0x00]).unwrap();
        let cd = orquesta_core::paths::Project::new(d.path())
            .job(&id("a"))
            .dir()
            .join("changes");
        fs::create_dir_all(&cd).unwrap();
        fs::write(
            cd.join("c1.json"),
            r#"{"step":"p","run":"c1","files":[
              {"repo":".","file":"n.md","deleted":false},
              {"repo":".","file":"b.bin","deleted":false},
              {"repo":".","file":"x.md","deleted":true}]}"#,
        )
        .unwrap();
        assert!(read_snapshot(d.path(), &id("a")).unwrap().is_none());
        save_snapshot(d.path(), &id("a"), 7).unwrap();
        let f = read_snapshot(d.path(), &id("a")).unwrap().unwrap();
        assert_eq!(f.unix, 7);
        assert_eq!(f.files.len(), 2);
        assert_eq!(f.files["n.md"], Content::Text("hello".into()));
        assert!(matches!(f.files["b.bin"], Content::Hash(_)));
    }

    fn write(root: &Path, rel: &str, text: &str) {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    /// A job in `run`, perhaps approved in `approved`, that is part_of `origin_jobs`.
    fn trab(root: &Path, id: &JobId, de: &[Origin], up_to_date: u64, approved: Option<u64>) {
        save(root, id, de);
        let mut t = job::load(root, id).unwrap();
        t.up_to_date_unix = up_to_date;
        if let Some(unix) = approved {
            t.approve(orquesta_domain::job::Approval {
                by: "x".into(),
                unix,
                failing_baselines: None,
                unconfirmed: Vec::new(),
            });
        }
        job::persistence::save(&orquesta_core::Owner::for_test(), root, id, &t).unwrap();
    }

    fn snapshot(root: &Path, id: &JobId, unix: u64, files: &[(&str, &str)]) {
        let f = OriginSnapshot {
            unix,
            files: files
                .iter()
                .map(|(a, t)| (a.to_string(), Content::Text(t.to_string())))
                .collect(),
        };
        for (a, t) in files {
            write(root, a, t);
        }
        fs::write(snapshot_path(root, id), serde_json::to_string(&f).unwrap()).unwrap();
    }

    fn repo_git(root: &Path) {
        assert!(
            std::process::Command::new("git")
                .args(["init", "-q"])
                .current_dir(root)
                .status()
                .unwrap()
                .success()
        );
    }

    fn decision(
        id: &str,
        mark: orquesta_domain::decisions::Mark,
        unix: u64,
    ) -> orquesta_domain::decisions::Decision {
        serde_json::from_value(serde_json::json!({
            "id": id,
            "question": "?",
            "level": "free",
            "depends": "something",
            "step": "",
            "mark": mark.name(),
            "decision": "yes",
            "unix": unix,
        }))
        .unwrap()
    }

    /// `t2` is part_of `t1` (approved at 10, with `doc.md` = `old`) and took it up to date at 10.
    fn with_origin_up_to_date() -> (tempfile::TempDir, PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let r = d.path().canonicalize().unwrap();
        repo_git(&r);
        trab(&r, &id("t1"), &[], 1, Some(10));
        snapshot(&r, &id("t1"), 10, &[("doc.md", "old\n")]);
        trab(&r, &id("t2"), &[o(&r, "t1")], 1, None);
        take_up_to_date(&orquesta_core::Owner::for_test(), &r, &id("t2"), 10).unwrap();
        (d, r)
    }

    #[test]
    fn a_free_answered_without_marks_is_not_news() {
        let (_d, r) = with_origin_up_to_date();
        crate::decisions::persistence::save(
            &orquesta_core::Owner::for_test(),
            &r,
            &id("t1"),
            &[decision(
                "Q-1",
                orquesta_domain::decisions::Mark::Answered,
                20,
            )],
        )
        .unwrap();
        let n = news(&r, &id("t2")).unwrap();
        assert!(n.questions.is_empty(), "{:?}", n.questions);
    }

    #[test]
    fn an_inherited_with_answered_mark_is_news() {
        let (_d, r) = with_origin_up_to_date();
        write(
            &r,
            "docs/t2.md",
            "it is assumed ASSUMPTION(t1/Q-1) something\n",
        );
        crate::decisions::persistence::save(
            &orquesta_core::Owner::for_test(),
            &r,
            &id("t1"),
            &[
                decision("Q-1", orquesta_domain::decisions::Mark::Answered, 20),
                decision("Q-2", orquesta_domain::decisions::Mark::Answered, 5),
            ],
        )
        .unwrap();
        let n = news(&r, &id("t2")).unwrap();
        assert_eq!(n.questions, vec!["t1/Q-1".to_string()]);
    }

    fn reapprove(r: &Path, unix: u64, text: &str) {
        trab(r, &id("t1"), &[], 1, Some(unix));
        snapshot(r, &id("t1"), unix, &[("doc.md", text)]);
    }

    #[test]
    fn reapproved_origin_with_changes_brings_its_diff() {
        let (_d, r) = with_origin_up_to_date();
        reapprove(&r, 20, "new\n");
        let n = news(&r, &id("t2")).unwrap();
        assert_eq!(n.origins.len(), 1);
        assert_eq!(n.origins[0].unix, 20);
        let diff = &n.origins[0].diff();
        assert!(diff.contains("-old") && diff.contains("+new"), "{diff}");
    }

    #[test]
    fn reapprove_without_changes_is_not_news() {
        let (_d, r) = with_origin_up_to_date();
        reapprove(&r, 20, "old\n");
        assert!(news(&r, &id("t2")).unwrap().origins.is_empty());
    }

    #[test]
    fn two_approvals_give_accumulated_diff() {
        let (_d, r) = with_origin_up_to_date();
        reapprove(&r, 20, "intermediate\n");
        reapprove(&r, 30, "new\n");
        let n = news(&r, &id("t2")).unwrap();
        let diff = &n.origins[0].diff();
        assert!(diff.contains("-old") && diff.contains("+new"), "{diff}");
        assert!(!diff.contains("intermediate"), "{diff}");
    }

    #[test]
    fn taking_up_to_date_cleans_news() {
        let (_d, r) = with_origin_up_to_date();
        reapprove(&r, 20, "new\n");
        assert_eq!(news(&r, &id("t2")).unwrap().origins.len(), 1);
        take_up_to_date(&orquesta_core::Owner::for_test(), &r, &id("t2"), 25).unwrap();
        let t = job::load(&r, &id("t2")).unwrap();
        assert_eq!(t.up_to_date_unix, 25);
        assert_eq!(t.part_of[0].seen, Some(20));
        assert!(news(&r, &id("t2")).unwrap().origins.is_empty());
    }

    #[test]
    fn approved_during_the_step_stays_for_the_next() {
        let (_d, r) = with_origin_up_to_date();
        reapprove(&r, 30, "new\n");
        take_up_to_date(&orquesta_core::Owner::for_test(), &r, &id("t2"), 25).unwrap();
        assert_eq!(news(&r, &id("t2")).unwrap().origins.len(), 1);
    }

    #[test]
    fn diff_ignores_edits_after_approving() {
        let (_d, r) = with_origin_up_to_date();
        reapprove(&r, 20, "new\n");
        fs::write(r.join("doc.md"), "not approved\n").unwrap();
        let diff = news(&r, &id("t2")).unwrap().origins[0].diff();
        assert!(
            diff.contains("+new") && !diff.contains("not approved"),
            "{diff}"
        );
    }

    #[test]
    fn approved_without_snapshot_warns_instead_of_silence() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path().canonicalize().unwrap();
        repo_git(&r);
        trab(&r, &id("t1"), &[], 1, Some(10));
        trab(&r, &id("t2"), &[o(&r, "t1")], 1, None);
        let n = news(&r, &id("t2")).unwrap();
        assert!(
            n.origins[0].diff().contains("there is no snapshot"),
            "{}",
            n.origins[0].diff()
        );
    }

    #[test]
    fn a_new_origin_and_a_deleted_one_are_listed() {
        let (_d, r) = with_origin_up_to_date();
        trab(&r, &id("t1"), &[], 1, Some(20));
        snapshot(&r, &id("t1"), 20, &[("other.md", "x\n")]);
        let diff = news(&r, &id("t2")).unwrap().origins[0].diff();
        assert!(diff.contains("new other.md"), "{diff}");
        assert!(diff.contains("deleted doc.md"), "{diff}");
    }
}
