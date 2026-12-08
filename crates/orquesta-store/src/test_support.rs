//! Helpers so the tests (of this crate and of others) build the state by hand.

use super::*;

pub fn edit(t: &OpenJob, f: impl FnOnce(&mut JobState)) {
    let mut e = read(t).unwrap();
    e.schema = SCHEMA;
    f(&mut e);
    e.version += 1;
    write(t, &serialize(t, &e).unwrap()).unwrap();
}

/// Puts `text` in the part of the document that `name` names: `job.yaml` (the job's YAML, cap in
/// USD), `decisions.yaml`, `inherited.yaml` or the name of a plan.
fn put(e: &mut JobState, name: &str, text: &str) {
    use crate::names::{DECISIONS, INHERITED, JOB_YAML};
    match name {
        JOB_YAML => e.job = Some(doc_from_yaml(text)),
        DECISIONS => e.decisions = serde_saphyr::from_str(text).unwrap(),
        INHERITED => e.inherited = serde_saphyr::from_str(text).unwrap(),
        other if Plan::by_name(other).is_some() => {
            e.plans
                .put(Plan::by_name(other).unwrap(), Some(text.to_string()));
        }
        other => panic!("`{other}` is not part of the document"),
    }
}

/// Writes a part of the document of the job `t` (see [`put`]).
pub fn write_old(t: &OpenJob, name: &str, text: &str) {
    edit(t, |e| put(e, name, text));
}

/// Like [`write_old`], but with the job's folder: reads and writes `state.json` directly.
pub fn write_to(dir: &Path, name: &str, text: &str) {
    edit_in(dir, |e| put(e, name, text));
}

fn leer_dir(dir: &Path) -> JobState {
    orquesta_core::file::read_bytes(dir.join(orquesta_core::paths::STATE))
        .if_exists()
        .unwrap()
        .map(|b| serde_json::from_slice(&b).unwrap())
        .unwrap_or_default()
}

fn edit_in(dir: &Path, f: impl FnOnce(&mut JobState)) {
    let mut e = leer_dir(dir);
    e.schema = SCHEMA;
    e.version += 1;
    f(&mut e);
    orquesta_core::io(std::fs::create_dir_all(dir), dir).unwrap();
    let mut b = serde_json::to_vec_pretty(&e).unwrap();
    b.push(b'\n');
    orquesta_core::file::write_atomic_bytes(&dir.join(orquesta_core::paths::STATE), &b).unwrap();
}

/// Changes the progress of the job whose folder is `dir`.
pub fn edit_progress_in(dir: &Path, f: impl FnOnce(&mut Progress)) {
    edit_in(dir, |e| f(&mut e.progress));
}

/// A plan's text by its old name (`combination.yaml`, …), with the job's folder. It fails if the
/// plan is missing.
pub fn read_in(dir: &Path, name: &str) -> String {
    leer_dir(dir)
        .plans
        .get(Plan::by_name(name).unwrap())
        .cloned()
        .unwrap_or_else(|| panic!("there is no `{name}` in {}", dir.display()))
}

/// The job in the YAML of the old `job.yaml`.
pub fn job_yaml(t: &OpenJob) -> String {
    let mut v = serde_json::to_value(read(t).unwrap().job.unwrap()).unwrap();
    // As in the old `job.yaml`: the cap in USD.
    if let Some(m) = v
        .as_object_mut()
        .and_then(|m| m.remove("max_cost_micro_usd"))
    {
        let usd = micro_to_usd(m.as_u64().unwrap());
        v["max_cost"] = usd.into();
    }
    serde_saphyr::to_string(&v).unwrap()
}

/// The job's document from a test YAML. For convenience, the cap is written in USD
/// (`max_cost: 1.5`) and converted here to micro-USD. The line is replaced and read straight into
/// the type, without going through a `Value`: this way a text like `motivo: no` stays text.
pub fn doc_from_yaml(yaml: &str) -> JobDoc {
    let yaml: String = yaml
        .lines()
        .map(|l| match l.strip_prefix("max_cost:") {
            Some(usd) => format!(
                "max_cost_micro_usd: {}",
                usd_to_micro(usd.trim().parse().unwrap())
            ),
            None => l.to_string(),
        })
        .collect::<Vec<_>>()
        .join("\n");
    serde_saphyr::from_str(&yaml).unwrap()
}

/// A job from the YAML of the old `job.yaml`, with its required invariants.
pub fn job_from_yaml(yaml: &str) -> Job {
    let t = orquesta_core::paths::Project::new("/").job(&orquesta_core::JobId::new("t").unwrap());
    doc_from_yaml(yaml).to_job(&t).unwrap()
}

/// Leaves `job` as the job `id` of the project `root`.
pub fn save_job(root: &Path, id: &orquesta_core::JobId, job: &Job) {
    let t = orquesta_core::paths::Project::new(root).job(id);
    edit(&t, |e| e.job = Some(JobDoc::from_job(job)));
}

/// Leaves `decisions` as those of the job `id` of the project `root`.
pub fn save_decisions(
    root: &Path,
    id: &orquesta_core::JobId,
    decisions: &[orquesta_domain::decisions::Decision],
) {
    let t = orquesta_core::paths::Project::new(root).job(id);
    edit(&t, |e| e.decisions = decisions.to_vec());
}

/// Changes the job `id` of the project `root` (which must exist).
pub fn modify_job(root: &Path, id: &orquesta_core::JobId, f: impl FnOnce(&mut Job)) {
    let t = orquesta_core::paths::Project::new(root).job(id);
    edit(&t, |e| {
        let mut x = e.job.as_ref().unwrap().to_job(&t).unwrap();
        f(&mut x);
        e.job = Some(JobDoc::from_job(&x));
    });
}
