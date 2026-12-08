//! Reads and saves the project preparation: environment, services and baselines. It reads with the
//! same validators as the CLI and writes nothing if any piece does not validate.

mod comments;
pub mod error;
mod save_parts;
use crate::R;
use crate::baselines::{self, Baselines};
use crate::job;
pub use error::Error;
use orquesta_core::file::agent;
use orquesta_core::file::write_several;
use orquesta_core::paths::{BASELINES, DOCKERFILE, Project, SERVICES};
use orquesta_core::{Discard, Discardable, Locale, Text};
use orquesta_domain::baselines::Last;
use orquesta_domain::baselines::Outcome;
use orquesta_env::container;
use orquesta_env::origin::Origin;
use orquesta_env::services::{self, Service};
use orquesta_env::trust;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// A declared piece: the raw text, what could be read from it, and why not, if it could not be read.
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Piece<T> {
    pub value: Option<T>,
    pub text: Option<String>,
    pub error: Option<String>,
    pub comments: bool,
}

#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct State {
    pub dockerfile: Option<String>,
    pub services: Piece<Vec<Service>>,
    pub baselines: Piece<Baselines>,
    pub proposal: Option<Proposal>,
    pub last_run: Option<Last>,
    /// The pieces on disk with content the person did not accept (`Dockerfile`, `services.yaml`):
    /// they came with the repo or were edited by hand. Until they are accepted, the image is not built
    /// and no services are brought up.
    pub unaccepted: Vec<String>,
}

#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Proposal {
    pub job: String,
    pub dockerfile: Option<String>,
    pub services: Piece<Vec<Service>>,
    pub baselines: Piece<Baselines>,
    pub why: Option<String>,
    /// What is still missing or does not validate after the retry, so it is not lost in the UI.
    pub errors: Vec<String>,
    pub running: bool,
}

#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Save {
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub dockerfile: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub services: Option<Vec<Service>>,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub baselines: Option<Baselines>,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub proposal: Option<String>,
    /// Confirms that the pieces of the proposal this save leaves out (invalid ones, or ones the person
    /// did not keep) are lost when the proposal is archived. Without it, saving refuses to lose them.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub discard: Option<bool>,
    /// Confirms that the services' project-relative `files.from` are copied outside the project (the
    /// agent writes inside it) and replaced by the copy. Without it they are refused, as always.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub copy_files: Option<bool>,
}

impl<T> Piece<T> {
    /// What `parse` makes of the declared `text` (none if there is no file); a text that does not parse
    /// is kept, with the reason.
    fn read(text: Option<String>, parse: impl FnOnce(&str) -> Result<T, String>) -> Self {
        let Some(text) = text else {
            return Piece {
                value: None,
                text: None,
                error: None,
                comments: false,
            };
        };
        let comments = comments::has_comments(&text);
        match parse(&text) {
            Ok(value) => Piece {
                value: Some(value),
                text: Some(text),
                error: None,
                comments,
            },
            Err(error) => Piece {
                value: None,
                text: Some(text),
                error: Some(error),
                comments,
            },
        }
    }
}

fn services_piece_in(root: &Path, path: &Path, text: Option<String>) -> Piece<Vec<Service>> {
    Piece::read(text, |text| {
        let at = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
        let mut s = services::from_text(text).map_err(|e| at(&e))?;
        services::validate_files(root, &mut s).map_err(|e| at(&e))?;
        Ok(s)
    })
}

fn services_piece(root: &Path, text: Option<String>) -> Piece<Vec<Service>> {
    services_piece_in(root, &Project::new(root).services(), text)
}

fn baselines_piece_in(root: &Path, path: &Path, text: Option<String>) -> Piece<Baselines> {
    Piece::read(text, |text| {
        baselines::from_text_in(root, path, text).map_err(|e| e.to_string())
    })
}

fn baselines_piece(root: &Path, text: Option<String>) -> Piece<Baselines> {
    baselines_piece_in(root, &Project::new(root).baselines(), text)
}

fn read_last(root: &Path) -> R<Option<Last>> {
    let p = Project::new(root).last_preparation();
    let Some(text) = orquesta_core::file::read_text(&p).if_exists()? else {
        return Ok(None);
    };
    // An old or corrupt result cannot hide the pieces that were read correctly.
    Ok(serde_saphyr::from_str(&text).discard(Discard::Accessory))
}

pub(crate) fn real_root(root: &Path) -> R<PathBuf> {
    Ok(orquesta_core::file::canonical(root)?)
}

fn open_proposal(root: &Path) -> R<Option<Proposal>> {
    let Some((id, _)) = job::preparation_proposals(root)?.into_iter().next() else {
        return Ok(None);
    };
    let dir = Project::new(root).job(&job::verify_id(&id)?).proposal();
    Ok(Some(Proposal {
        job: id.clone(),
        dockerfile: agent::read_text(&dir, DOCKERFILE, agent::CAP).if_exists()?,
        services: services_piece_in(
            root,
            &dir.join(SERVICES),
            agent::read_text(&dir, SERVICES, agent::CAP).if_exists()?,
        ),
        baselines: baselines_piece_in(
            root,
            &dir.join(BASELINES),
            agent::read_text(&dir, BASELINES, agent::CAP).if_exists()?,
        ),
        why: agent::read_text(&dir, orquesta_core::paths::WHY, agent::CAP).if_exists()?,
        errors: job::proposal_errors(root, &dir),
        running: job::in_progress(root, &job::verify_id(&id)?).is_some(),
    }))
}

/// The state of the three pieces of `.orquesta/`, with the raw text even if they cannot be read.
pub fn state(root: &Path) -> R<State> {
    let root = real_root(root)?;
    let dockerfile =
        orquesta_core::file::read_text(Project::new(&root).dockerfile()).if_exists()?;
    let services = services_piece(
        &root,
        orquesta_core::file::read_text(Project::new(&root).services()).if_exists()?,
    );
    let baselines = baselines_piece(
        &root,
        orquesta_core::file::read_text(Project::new(&root).baselines()).if_exists()?,
    );
    Ok(State {
        dockerfile,
        services,
        baselines,
        proposal: open_proposal(&root)?,
        last_run: read_last(&root)?,
        unaccepted: unaccepted(&root)?
            .into_iter()
            .map(|(p, _)| p.name().to_string())
            .collect(),
    })
}

/// The pieces on disk whose content is not the accepted one, with that content.
fn unaccepted(root: &Path) -> R<Vec<(trust::Piece, String)>> {
    let mut out = Vec::new();
    for piece in [
        trust::Piece::Dockerfile,
        trust::Piece::Services,
        trust::Piece::ImageContext,
    ] {
        if let Some(t) = piece.current(root)?
            && trust::accepted(root, piece)?.as_deref() != Some(t.as_str())
        {
            out.push((piece, t));
        }
    }
    Ok(out)
}

/// What [`accept`] would accept: the unaccepted pieces with their current content, to show them.
pub fn to_accept(root: &Path) -> R<Vec<(String, String)>> {
    let root = real_root(root)?;
    Ok(unaccepted(&root)?
        .into_iter()
        .map(|(p, t)| (p.name().to_string(), t))
        .collect())
}

/// Accepts the on-disk version of the unaccepted pieces. It takes the project section: what is
/// accepted is what is there while nobody else writes the preparation. Returns what was accepted.
pub(crate) fn accept(root: &Path) -> R<Vec<(String, String)>> {
    let root = real_root(root)?;
    let _section = ProjectSection::open(&root)?;
    let pieces = unaccepted(&root)?;
    for (piece, text) in &pieces {
        trust::accept(&root, *piece, text)?;
    }
    Ok(pieces
        .into_iter()
        .map(|(p, t)| (p.name().to_string(), t))
        .collect())
}

/// The project preparation taken in order to change it: `Dockerfile`, `services.yaml` and
/// `baselines.yaml`. It is a `flock` on the `.orquesta` folder, which is kept even though each piece is
/// replaced by rename. While it lives, nobody else validates and writes the preparation.
pub(crate) struct ProjectSection {
    root: PathBuf,
    _lock: fs::File,
}

impl ProjectSection {
    pub(crate) fn open(root: &Path) -> R<Self> {
        let dir = Project::new(root).orquesta();
        orquesta_core::io(fs::create_dir_all(&dir), &dir)?;
        Ok(Self {
            root: root.to_path_buf(),
            _lock: orquesta_core::file::dir_lock(&dir)?,
        })
    }

    /// Like [`open`](Self::open), without waiting: `None` if another one holds it.
    pub(crate) fn attempt(root: &Path) -> R<Option<Self>> {
        let dir = Project::new(root).orquesta();
        orquesta_core::io(fs::create_dir_all(&dir), &dir)?;
        Ok(orquesta_core::file::try_dir_lock(&dir)?.map(|f| Self {
            root: root.to_path_buf(),
            _lock: f,
        }))
    }

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }
}

/// The new text of each present piece (`None` inside the piece deletes it), already validated.
struct Pieces {
    dockerfile: Option<Option<String>>,
    services: Option<String>,
    baselines: Option<String>,
}

/// Writes the pieces to the section's project, all together: the paths come from the section, so
/// there is no way to write the preparation without holding it.
fn publish_pieces(s: &ProjectSection, p: Pieces) -> R<()> {
    let project = Project::new(&s.root);
    let mut writes: Vec<(PathBuf, Option<String>)> = vec![];
    if let Some(d) = p.dockerfile {
        writes.push((project.dockerfile(), d));
    }
    if let Some(t) = p.services {
        writes.push((project.services(), Some(t)));
    }
    if let Some(t) = p.baselines {
        writes.push((project.baselines(), Some(t)));
    }
    Ok(write_several(&writes)?)
}

/// What the person saves is what they accept: the host can build that image and bring up those
/// services (review 11, C1.13).
fn accepted(p: &Pieces) -> Vec<(trust::Piece, String)> {
    [
        (trust::Piece::Dockerfile, p.dockerfile.clone().flatten()),
        (trust::Piece::Services, p.services.clone()),
    ]
    .into_iter()
    .filter_map(|(piece, t)| t.map(|t| (piece, t)))
    .collect()
}

/// Takes the operation lock of the proposal `id` and checks that saving may archive it. Its lock is
/// taken before checking it and released after archiving it: between the two, nobody can launch it.
fn hold_proposal(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &str,
    g: &Save,
    origin: &Origin,
) -> R<(orquesta_core::JobId, job::LockGuard)> {
    use crate::preparation::error::Error as E;
    let jid = job::verify_id(id)?;
    // Read before the lock to keep the error of a proposal that does not exist, and read again
    // once it is held: what is checked is what is there while nobody can launch it.
    let _ = job::load(root, &jid)?;
    let lock = job::take_in_progress(owner, root, &jid, crate::job::Operation::Archive, origin)
        .map_err(|e| match e {
            crate::Error::Job(t)
                if matches!(
                    *t,
                    job::Error::JobInProgress { .. } | job::Error::StepInProgress { .. }
                ) =>
            {
                E::ProposalRunning { id: id.to_string() }.into()
            }
            other => other,
        })?;
    let t = job::load(root, &jid)?;
    if t.archived {
        return Err(E::ProposalArchived { id: id.to_string() }.into());
    }
    if !t.kind.is_preparation() {
        return Err(E::ProposalNotPreparation { id: id.to_string() }.into());
    }
    let lost = save_parts::lost_pieces(root, &jid, g)?;
    if !lost.is_empty() && g.discard != Some(true) {
        return Err(E::ProposalPiecesLost {
            id: id.to_string(),
            pieces: lost.join(", "),
        }
        .into());
    }
    Ok((jid, lock))
}

/// Saves the present pieces. Validates all of them before writing: if one does not validate, nothing is touched.
pub(crate) fn save(owner: &orquesta_core::Owner, root: &Path, g: &Save, origin: &Origin) -> R<()> {
    let root = real_root(root)?;
    // Taken before reading anything: what is validated is what is there while nobody else writes.
    let section = ProjectSection::open(&root)?;
    // The proposal is archived as part of saving: if that fails, no piece is written. Its operation
    // lock is taken before checking it and released after archiving it: between the two, nobody can
    // launch it.
    let held = g
        .proposal
        .as_deref()
        .map(|id| hold_proposal(owner, &root, id, g, origin))
        .transpose()?;
    let mut pieces = Pieces {
        dockerfile: g
            .dockerfile
            .as_ref()
            .map(|d| (!d.trim().is_empty()).then(|| d.clone())),
        services: None,
        baselines: None,
    };
    pieces.services = save_parts::services_text(&root, g)?;
    pieces.baselines = save_parts::baselines_text(&root, g)?;
    let accepted = accepted(&pieces);
    publish_pieces(&section, pieces)?;
    for (piece, text) in &accepted {
        trust::accept(&root, *piece, text)?;
    }
    if let Some((id, lock)) = &held {
        job::archive_under(owner, &root, id, lock)?;
    }
    Ok(())
}

fn leave_log(path: &Path, text: &str) -> R<()> {
    orquesta_core::file::write_atomic(path, text).map_err(crate::Error::from)
}

fn could_not(path: &Path, reason: Text) -> R<Outcome> {
    leave_log(path, reason.get(Locale::En))?;
    Ok(Outcome::CouldNot {
        reason,
        check: None,
    })
}

fn check_preparation(
    root: &Path,
    dir: &Path,
    notify: &mut impl FnMut(Text),
    origin: &Origin,
) -> R<Outcome> {
    let project = Project::new(root);
    notify(Text::new("building the image", "construyendo la imagen"));
    if let Err(e) = container::project_image(root) {
        return could_not(&project.image_preparation_log(), Text::of(&e));
    }
    notify(Text::new("reading the services", "leyendo los servicios"));
    let services = match services::read(root) {
        Ok(s) => s,
        Err(e) => return could_not(&project.services_preparation_log(), Text::of(&e)),
    };
    for s in &services {
        notify(Text::new(
            format!("bringing up `{}`", s.name),
            format!("levantando `{}`", s.name),
        ));
        let log = project.service_preparation_log(&s.name);
        if let Some(h) = services::running_fingerprint(root, &s.name)
            && h != services::fingerprint(s)
        {
            return could_not(
                &log,
                Text::new(
                    format!("`{}` runs with an old configuration; recreate it", s.name),
                    format!("`{}` corre con una configuración vieja; recréalo", s.name),
                ),
            );
        }
        if let Err(e) = services::bring_up(root, Some(&s.name)) {
            return could_not(&log, Text::of(&e));
        }
    }
    notify(Text::new("running the baselines", "corriendo las bases"));
    let b = match baselines::read(root) {
        Ok(Some(b)) if b.verifies() => b,
        Ok(_) => return Ok(Outcome::Pass),
        Err(e) => return could_not(&project.baselines_preparation_log(), Text::of(&e)),
    };
    Ok(baselines::check(root, dir, "probe", &b, origin))
}

/// Builds the image, brings up the services and runs the baselines. It does not recreate any service:
/// one brought up with another declaration is "could not run", so its data is not lost.
///
/// Takes the project lease: no jobs in progress and nobody changing the preparation while it probes,
/// so what it records is what it probed (review 11, C2.4).
pub(crate) fn probe(
    o: &crate::lease::ProjectLease,
    mut notify: impl FnMut(Text),
    origin: &Origin,
) -> R<Outcome> {
    let root = o.root().to_path_buf();
    let dir = Project::new(&root).preparation();
    orquesta_core::io(fs::create_dir_all(&dir), &dir)?;
    let outcome = check_preparation(&root, &dir, &mut notify, origin)?;
    let unix = orquesta_core::now_unix();
    orquesta_core::file::save_yaml_with(
        &Project::new(&root).last_preparation(),
        &Last {
            outcome: outcome.clone(),
            unix,
            already_red: None,
        },
        |source| orquesta_core::Error::YamlContext {
            context: "could not serialize the last test run".to_string(),
            source: Box::new(source),
        },
    )?;
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use orquesta_core::JobId;
    fn id(s: &str) -> JobId {
        JobId::new(s).unwrap()
    }

    use super::*;
    use crate::baselines::{self, BaselineCheck, Baselines};
    use std::fs;

    fn project() -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join(".orquesta")).unwrap();
        d
    }

    fn some_baselines() -> Baselines {
        Baselines {
            environment: vec![],
            checks: vec![BaselineCheck {
                name: "x".into(),
                command: "true".into(),
                ..Default::default()
            }],
            guidelines: vec![],
            attempts: 3,
        }
    }

    #[test]
    fn without_files_everything_is_empty() {
        let d = project();
        let e = state(d.path()).unwrap();
        assert_eq!(e.dockerfile, None);
        assert_eq!(e.services.value, None);
        assert_eq!(e.services.error, None);
        assert_eq!(e.baselines.value, None);
        assert_eq!(e.baselines.error, None);
    }

    #[test]
    fn an_unreadable_yaml_brings_text_and_error() {
        let d = project();
        let text = "- name: x\n";
        fs::write(d.path().join(".orquesta/services.yaml"), text).unwrap();
        let e = state(d.path()).unwrap();
        assert_eq!(e.services.value, None);
        assert!(e.services.error.is_some());
        assert_eq!(e.services.text.as_deref(), Some(text));
    }

    #[test]
    fn save_validates_everything_before_writing() {
        let d = project();
        let g = Save {
            dockerfile: Some("FROM x\n".into()),
            services: None,
            baselines: Some(Baselines {
                guidelines: vec!["NO.md".into()],
                ..some_baselines()
            }),
            proposal: None,
            discard: None,
            copy_files: None,
        };
        assert!(
            save(
                &orquesta_core::Owner::for_test(),
                d.path(),
                &g,
                &Origin::cli()
            )
            .is_err()
        );
        assert!(!d.path().join(".orquesta/Dockerfile").exists());
    }

    #[test]
    fn save_writes_what_cli_reads() {
        let d = project();
        let b = some_baselines();
        let g = Save {
            dockerfile: None,
            services: None,
            baselines: Some(b.clone()),
            proposal: None,
            discard: None,
            copy_files: None,
        };
        save(
            &orquesta_core::Owner::for_test(),
            d.path(),
            &g,
            &Origin::cli(),
        )
        .unwrap();
        assert_eq!(baselines::read(d.path()).unwrap(), Some(b));
    }

    #[test]
    fn save_waits_for_whoever_holds_taken_preparation() {
        let d = project();
        let taken = orquesta_core::file::dir_lock(&d.path().join(".orquesta")).unwrap();
        let root = d.path().to_path_buf();
        let thread = std::thread::spawn(move || {
            let g = Save {
                dockerfile: None,
                services: None,
                baselines: Some(some_baselines()),
                proposal: None,
                discard: None,
                copy_files: None,
            };
            save(&orquesta_core::Owner::for_test(), &root, &g, &Origin::cli()).unwrap();
        });
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(
            !thread.is_finished(),
            "saved the preparation without taking the project lock"
        );
        drop(taken);
        thread.join().unwrap();
        assert!(baselines::read(d.path()).unwrap().is_some());
    }

    #[test]
    fn save_without_piece_does_not_touch_it() {
        let d = project();
        let text = "- name: x\n";
        let path = d.path().join(".orquesta/services.yaml");
        fs::write(&path, text).unwrap();
        let g = Save {
            dockerfile: Some("FROM x\n".into()),
            services: None,
            baselines: None,
            proposal: None,
            discard: None,
            copy_files: None,
        };
        save(
            &orquesta_core::Owner::for_test(),
            d.path(),
            &g,
            &Origin::cli(),
        )
        .unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
    }

    #[test]
    fn a_last_unreadable_does_not_hide_pieces() {
        let d = project();
        fs::write(
            d.path().join(".orquesta/baselines.yaml"),
            "checks:\n  - { name: x, command: 'true' }\n",
        )
        .unwrap();
        fs::create_dir_all(d.path().join(".orquesta/preparation")).unwrap();
        fs::write(
            d.path().join(".orquesta/preparation/last.yaml"),
            "this: is not a last one\n",
        )
        .unwrap();
        let e = state(d.path()).unwrap();
        assert!(e.baselines.value.is_some());
        assert_eq!(e.last_run, None);
    }

    #[test]
    fn saving_services_copies_project_files_outside_only_when_confirmed() {
        let d = project();
        fs::create_dir_all(d.path().join("db/init")).unwrap();
        fs::write(d.path().join("db/init/a.sql"), "select 1").unwrap();
        let svc = |from: &str| {
            serde_saphyr::from_str::<Vec<Service>>(&format!(
                "- {{ name: oracle, image: x, port: 1, files: [{{ from: {from}, to: /docker-entrypoint-initdb.d }}] }}\n"
            ))
            .unwrap()
        };
        let owner = orquesta_core::Owner::for_test();
        let mut g = Save {
            dockerfile: None,
            services: Some(svc("db/init")),
            baselines: None,
            proposal: None,
            discard: None,
            copy_files: None,
        };
        assert!(
            save(&owner, d.path(), &g, &Origin::cli()).is_err(),
            "relative from is refused"
        );
        g.copy_files = Some(true);
        save(&owner, d.path(), &g, &Origin::cli()).unwrap();
        let written = fs::read_to_string(d.path().join(".orquesta/services.yaml")).unwrap();
        assert!(written.contains("service-files"), "{written}");
        assert!(!written.contains("from: db/init"), "{written}");
    }

    #[test]
    fn saving_a_proposal_refuses_to_lose_its_pieces_until_confirmed() {
        let d = project();
        let base = orquesta_core::paths::Project::new(d.path())
            .jobs()
            .join("preparation-1");
        fs::create_dir_all(base.join("proposal")).unwrap();
        fs::write(base.join("proposal/baselines.yaml"), "attempts: 0\n").unwrap();
        crate::store::test_support::write_to(
            &base,
            "job.yaml",
            "harness: claude\nmodel: m\ntask: t\nstage: ready\nauthor_session: s\npreparation: true\n",
        );
        let mut g = Save {
            dockerfile: Some("FROM x\n".into()),
            services: None,
            baselines: None,
            proposal: Some("preparation-1".into()),
            discard: None,
            copy_files: None,
        };
        let owner = orquesta_core::Owner::for_test();
        let e = save(&owner, d.path(), &g, &Origin::cli()).unwrap_err();
        assert!(e.to_string().contains("baselines.yaml"), "{e}");
        assert!(
            !d.path().join(".orquesta/Dockerfile").exists(),
            "nothing written"
        );
        g.discard = Some(true);
        save(&owner, d.path(), &g, &Origin::cli()).unwrap();
        assert!(d.path().join(".orquesta/Dockerfile").exists());
    }

    #[test]
    fn save_does_not_archive_proposal_that_is_running() {
        let d = project();
        let base = orquesta_core::paths::Project::new(d.path())
            .jobs()
            .join("preparation-1");
        fs::create_dir_all(base.join("proposal")).unwrap();
        crate::store::test_support::write_to(
            &base,
            "job.yaml",
            "harness: claude\nmodel: m\ntask: t\nstage: run\nauthor_session: s\npreparation: true\n",
        );
        let _lock = crate::job::take_in_progress(
            &orquesta_core::Owner::for_test(),
            d.path(),
            &id("preparation-1"),
            crate::job::Operation::Propose,
            &Origin::cli(),
        )
        .unwrap();
        let g = Save {
            dockerfile: Some("FROM x\n".into()),
            services: None,
            baselines: None,
            proposal: Some("preparation-1".into()),
            discard: None,
            copy_files: None,
        };
        assert!(
            save(
                &orquesta_core::Owner::for_test(),
                d.path(),
                &g,
                &Origin::cli()
            )
            .is_err()
        );
        assert!(!d.path().join(".orquesta/Dockerfile").exists());
        assert!(
            !crate::job::load(d.path(), &id("preparation-1"))
                .unwrap()
                .archived
        );
    }

    #[test]
    fn marks_comments() {
        let d = project();
        fs::write(
            d.path().join(".orquesta/baselines.yaml"),
            "# x\nchecks:\n  - { name: x, command: 'true' }\n",
        )
        .unwrap();
        let e = state(d.path()).unwrap();
        assert!(e.baselines.comments);
    }

    #[test]
    fn marks_inline_comments() {
        let d = project();
        fs::write(
            d.path().join(".orquesta/baselines.yaml"),
            "checks:\n  - { name: x, command: 'true' } # do not touch\n",
        )
        .unwrap();
        let e = state(d.path()).unwrap();
        assert!(e.baselines.comments);
    }

    #[test]
    fn a_hash_inside_a_block_is_not_a_comment() {
        let d = project();
        fs::write(
            d.path().join(".orquesta/baselines.yaml"),
            "checks:\n  - name: x\n    command: |\n      # part of the command\n      true\n",
        )
        .unwrap();
        let e = state(d.path()).unwrap();
        assert!(!e.baselines.comments);
    }

    #[test]
    fn a_proposal_that_cannot_be_archived_does_not_write_pieces() {
        let d = project();
        let g = Save {
            dockerfile: Some("FROM x\n".into()),
            services: None,
            baselines: Some(some_baselines()),
            proposal: Some("does-not-exist".into()),
            discard: None,
            copy_files: None,
        };
        assert!(
            save(
                &orquesta_core::Owner::for_test(),
                d.path(),
                &g,
                &Origin::cli()
            )
            .is_err()
        );
        assert!(!d.path().join(".orquesta/Dockerfile").exists());
        assert!(!d.path().join(".orquesta/baselines.yaml").exists());
    }

    #[test]
    fn save_canonicalizes_root_when_validating_files() {
        let d = project();
        let file = d.path().join("inside.txt");
        fs::write(&file, "x").unwrap();
        let s = Service {
            name: "s".into(),
            image: "i".into(),
            host_port: None,
            command: None,
            port: 1,
            environment: vec![],
            files: vec![orquesta_env::services::File {
                from: file,
                to: "/x".into(),
            }],
            restore: None,
        };
        let g = Save {
            dockerfile: None,
            services: Some(vec![s]),
            baselines: None,
            proposal: None,
            discard: None,
            copy_files: None,
        };
        let root = d.path().join("..").join(d.path().file_name().unwrap());
        let e = save(&orquesta_core::Owner::for_test(), &root, &g, &Origin::cli()).unwrap_err();
        assert!(
            e.message(orquesta_core::Locale::En)
                .contains("inside the project"),
            "{e}"
        );
        assert!(!d.path().join(".orquesta/services.yaml").exists());
    }

    #[test]
    fn an_invalid_proposal_names_its_files_and_shows_the_errors() {
        let d = project();
        let base = orquesta_core::paths::Project::new(d.path())
            .jobs()
            .join("preparation-1");
        let proposal = base.join("proposal");
        fs::create_dir_all(&proposal).unwrap();
        crate::store::test_support::write_to(
            &base,
            "job.yaml",
            "harness: claude\nmodel: m\ntask: t\nstage: run\nauthor_session: s\npreparation: true\n",
        );
        fs::write(proposal.join("baselines.yaml"), "attempts: 0\n").unwrap();

        let p = state(d.path()).unwrap().proposal.unwrap();
        let error = p.baselines.error.as_deref().unwrap();
        assert!(
            error
                .to_string()
                .contains("preparation-1/proposal/baselines.yaml"),
            "{error}"
        );
        assert!(
            p.errors.iter().any(|e| e
                .to_string()
                .contains("preparation-1/proposal/baselines.yaml")),
            "{:?}",
            p.errors
        );
        assert!(
            p.errors
                .iter()
                .any(|e| e.to_string().contains("Dockerfile")),
            "{:?}",
            p.errors
        );
        assert!(
            p.errors.iter().any(|e| e.to_string().contains("why.md")),
            "{:?}",
            p.errors
        );
    }

    #[test]
    fn a_services_error_names_its_file() {
        let d = project();
        let s = Service {
            name: "BAD".into(),
            image: "i".into(),
            host_port: None,
            command: None,
            port: 1,
            environment: vec![],
            files: vec![],
            restore: None,
        };
        let g = Save {
            dockerfile: None,
            services: Some(vec![s]),
            baselines: None,
            proposal: None,
            discard: None,
            copy_files: None,
        };
        let e = save(
            &orquesta_core::Owner::for_test(),
            d.path(),
            &g,
            &Origin::cli(),
        )
        .unwrap_err();
        assert!(e.to_string().contains(".orquesta/services.yaml"), "{e}");
        assert!(!d.path().join(".orquesta/services.yaml").exists());
    }
}
