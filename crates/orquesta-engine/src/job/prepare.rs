use super::agent::{AgentRequest, run};
use super::lock::take_in_progress;
use super::persistence::{modify, with_section};
use super::read::load;
use crate::job::Halt;
use crate::job::Operation;
use orquesta_core::JobId;
use orquesta_core::file::agent;
use orquesta_domain::job::Job;

use crate::R;
use crate::baselines;
use orquesta_core::paths::Project;
use orquesta_core::{Discard, Discardable};
use orquesta_domain::harness::Harness;
use orquesta_domain::run::Run;
use orquesta_env::container::{Mounts, Writes};
use orquesta_env::environment::Environment;
use orquesta_env::services;
use std::fs;
use std::path::{Path, PathBuf};

pub(super) const PROMPT_PREPARATION: &str = "Prepare this project so that orquesta can run its jobs.

Read the repository: the dependencies (pom, gradle, package.json, Cargo.toml, go.mod), the continuous integration, AGENTS.md or CLAUDE.md, docker-compose and the architecture rules. Do not invent commands that are not in the repo: if you cannot find how something is built or tested, say so in `why.md`.

The project is mounted read-only. The only thing you can write is the directory `{dir}/`. Write these four outputs there:
- `Dockerfile`: the environment missing on top of the base image (toolchains and system packages), without copying the project. It must start with `FROM orquesta-agents`: Debian 12 (bookworm), running as root, with Node 22, git and python3. Packages that bookworm does not ship (for example Java 21) come from another image (`COPY --from=eclipse-temurin:21-jdk /opt/java/openjdk /opt/java/openjdk`) or from the vendor's release.
- `services.yaml`: the external services the tests need. A YAML list; each item has only these keys: `name` (lowercase slug), `image`, `port` (the service's port; only to tell the agent where it is), and optionally `command` (runs with `sh -c`), `environment` (a list of host variable NAMES, never values), `files` (a list of `{from, to}`: `from` an absolute host path OUTSIDE the project, which must already exist, `to` inside the container; if the files the service needs live in the project, leave `files` out and say in `why.md` which ones the person has to copy outside) and `restore` (a command run inside the service to return it to its base state). An item that instead reaches something running on the person's own machine (an app with their session, a database behind their VPN) has only `name` and `host_port` (a port of the host, never 0), runs nothing, and the agent gets it as `host.docker.internal:<port>`; propose it only when a task really needs it, because the person confirms it when saving. An empty list `[]` if the tests need none.
- `baselines.yaml`: the environment and the checks that measure whether the project is healthy. A YAML map with only these keys: `environment` and `checks` (each a list of `{name, command}`: `environment` prepares the dependencies, `checks` must pass for the project to be healthy), optionally `guidelines` (a list of paths to files in the project) and `attempts` (a number, 3 by default).
- `why.md`: where you got each command and each service from, with the file that backs it.

Do not modify anything outside that directory and do not write to `.orquesta/`.";

/// The open preparation proposals. A job that cannot be read does not count as "not a
/// proposal": it is an error, if a second one could not be opened (8s, pending on f8r).
pub(crate) fn preparation_proposals(root: &Path) -> R<Vec<(String, Job)>> {
    let base = Project::new(root).jobs();
    let Some(entries) = orquesta_core::file::list(&base).if_exists()? else {
        return Ok(vec![]);
    };
    let mut ids: Vec<String> = entries
        .into_iter()
        .filter_map(|e| e.file_name().to_str().map(String::from))
        .collect();
    ids.sort();
    let mut out = Vec::new();
    for id in ids {
        // A folder whose name is not an id is not a job.
        let Some(tid) = JobId::new(&id).discard(Discard::NotTheShape) else {
            continue;
        };
        let t = load(root, &tid)?;
        if t.kind.is_preparation() && !t.archived {
            out.push((id, t));
        }
    }
    Ok(out)
}

pub(super) fn next_preparation(root: &Path) -> String {
    let base = Project::new(root).jobs();
    (1..)
        .map(|n| format!("preparation-{n}"))
        .find(|id| !base.join(id).exists())
        .expect("the series of proposals does not run out")
}

pub(crate) fn proposal_errors(root: &Path, proposal: &Path) -> Vec<String> {
    let mut errors = Vec::new();
    match agent::read_text(proposal, orquesta_core::paths::DOCKERFILE, agent::CAP).require_with(
        |e| orquesta_core::Error::IoContext {
            context: "`Dockerfile`".to_string(),
            source: e,
        },
    ) {
        Ok(t) if t.trim().is_empty() => errors.push("`Dockerfile` is empty".into()),
        // The project image is built on top of the base one: any other `FROM` does not build.
        Ok(t) if !builds_on_base(&t) => errors.push(format!(
            "`Dockerfile` must start with `FROM {}`",
            orquesta_env::container::IMAGE
        )),
        Ok(_) => {}
        Err(e) => errors.push(e.to_string()),
    }
    let services_path = proposal.join(orquesta_core::paths::SERVICES);
    match agent::read_text(proposal, orquesta_core::paths::SERVICES, agent::CAP).require() {
        Ok(t) => match services::from_text(&t) {
            Ok(mut read_files) => {
                if let Err(e) = services::validate_files(root, &mut read_files) {
                    errors.push(format!("{}: {e}", services_path.display()));
                }
            }
            Err(e) => errors.push(format!("{}: {e}", services_path.display())),
        },
        Err(e) => errors.push(e.to_string()),
    }
    let baselines_path = proposal.join(orquesta_core::paths::BASELINES);
    match agent::read_text(proposal, orquesta_core::paths::BASELINES, agent::CAP).require() {
        Ok(t) => {
            if let Err(e) = baselines::from_text_in(root, &baselines_path, &t) {
                errors.push(e.to_string());
            }
        }
        Err(e) => errors.push(e.to_string()),
    }
    match agent::read_text(proposal, orquesta_core::paths::WHY, agent::CAP).require_with(|e| {
        orquesta_core::Error::IoContext {
            context: "`why.md`".to_string(),
            source: e,
        }
    }) {
        Ok(t) if !t.trim().is_empty() => {}
        Ok(_) => errors.push("`why.md` is empty".into()),
        Err(e) => errors.push(e.to_string()),
    }
    errors
}

/// Whether the first `FROM` is the base image (optionally with a tag). Earlier `FROM x AS y` stages
/// are not allowed: the first instruction that is not `ARG` or a comment decides.
fn builds_on_base(dockerfile: &str) -> bool {
    let base = orquesta_env::container::IMAGE;
    dockerfile
        .lines()
        .map(str::trim)
        .find(|l| {
            !l.is_empty() && !l.starts_with('#') && !l.to_ascii_uppercase().starts_with("ARG ")
        })
        .and_then(|l| {
            let mut w = l.split_whitespace();
            w.next()
                .filter(|k| k.eq_ignore_ascii_case("FROM"))
                .and_then(|_| w.find(|a| !a.starts_with("--")))
        })
        .is_some_and(|image| {
            image == base || image.strip_prefix(base).is_some_and(|r| r.starts_with(':'))
        })
}

pub(super) fn preparation_job(harness: Harness, model: &str, session: String) -> Job {
    let mut t = Job::new(
        harness,
        model.into(),
        "Prepare the project: environment, services and baselines".into(),
        session,
        orquesta_domain::job::RunStage::Run,
    );
    t.kind = orquesta_domain::job::JobKind::Preparation;
    t
}

/// The same proposal, reporting the id as soon as the job exists. The UI uses it to follow the progress
/// of the agent from the first step, before the operation finishes.
pub(crate) fn propose_preparation<F: FnOnce(&JobId)>(
    root: &Path,
    harness: Harness,
    model: &str,
    on_create: F,
    environment: &Environment,
) -> Result<(JobId, Run), Halt> {
    // Two proposals at once cannot pick different ids: the owner runs a single exclusive action
    // per project (12b-6).
    if let Some((id, _)) = preparation_proposals(root)?.into_iter().next() {
        return Err(crate::preparation::error::Error::PreparationOpen { id }.into());
    }
    let id = crate::job::verify_id(&next_preparation(root))?;
    let project = Project::new(root);
    let proposal = project.job(&id).proposal();
    let dir_rel = project.relative(&proposal).display().to_string();
    orquesta_core::io(fs::create_dir_all(&proposal), &proposal)?;
    // It is seeded before launching: if the agent fails, the proposal stays visible to be discarded.
    let t = preparation_job(harness, model, String::new());
    with_section(environment.owner(), root, &id, |s| {
        Ok(s.save_job(&t).map(|_| ())?)
    })?;
    on_create(&id);
    let _lock = take_in_progress(
        environment.owner(),
        root,
        &id,
        Operation::Propose,
        &environment.origin,
    )?;
    let prompt = PROMPT_PREPARATION.replace("{dir}", &dir_rel);
    let mounts = Mounts {
        ..Mounts::with(Writes::Only(vec![PathBuf::from(&dir_rel)]))
    };
    let request1 = AgentRequest {
        name: "01-proposal",
        harness,
        model,
        prompt: &prompt,
        resume: None,
        mounts: &mounts,
    };
    let mut c = run(root, &id, &request1, environment)?;
    let session = c.session.clone().ok_or_else(|| {
        crate::preparation::error::Error::PreparationWithoutSession {
            path: project.job(&id).log("01-proposal"),
        }
    })?;
    let errors = proposal_errors(root, &proposal);
    if !errors.is_empty() {
        let fix = format!(
            "Your proposal in `{dir_rel}/` does not have the requested shape:\n  - {}\n\nFix only those outputs, without changing what the project really declares.",
            errors.join("\n  - ")
        );
        let request2 = AgentRequest {
            name: "02-proposal-shape",
            harness,
            model,
            prompt: &fix,
            resume: Some(&session),
            mounts: &mounts,
        };
        c = run(root, &id, &request2, environment)?;
    }
    // It is reloaded before saving: while the agent was running, the person may have archived the proposal.
    modify(environment.owner(), root, &id, |current| {
        current.author_session = session;
        Ok(())
    })?;
    Ok((id, c))
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_dockerfile_must_build_on_the_base_image() {
        use super::builds_on_base as ok;
        assert!(ok("# env\nFROM orquesta-agents\nRUN x"));
        assert!(ok("ARG V=1\nfrom orquesta-agents:latest"));
        assert!(ok("FROM --platform=linux/amd64 orquesta-agents"));
        assert!(!ok("FROM orquesta-base\nRUN x"));
        assert!(!ok("FROM orquesta-agents-x"));
        assert!(!ok("RUN x\nFROM orquesta-agents"));
        assert!(!ok(""));
    }

    /// An unreadable job does not count as "no preparation proposal": before, it was skipped and
    /// a second one could be proposed (8s, pending on f8r).
    #[test]
    fn an_unreadable_job_does_not_count_as_no_proposal() {
        let d = tempfile::tempdir().unwrap();
        let dir = orquesta_core::paths::Project::new(d.path())
            .job(&orquesta_core::JobId::new("prep").unwrap())
            .dir();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("state.json"),
            r#"{"schema": 4, "version": 1, "job": {"stage": [}"#,
        )
        .unwrap();
        assert!(super::preparation_proposals(d.path()).is_err());
    }
}
