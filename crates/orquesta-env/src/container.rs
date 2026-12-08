//! Each agent runs in a container that sees only the project: broad mode inside, no allowlist,
//! and nothing from the host outside the project.
//!
//! Why `Command::new("docker")` is spelled out in this crate: the tests put a fake `docker` first on
//! `PATH` (crates/orquesta/tests/common), so `PATH` is the seam; a trait would only add a second one.

mod build_context;
pub use build_context::{BuildContext, IMAGE_CONTEXT, manifest as context_manifest};

use crate::{Error, origin::Origin, services};
use orquesta_core::fnv_bytes;
use orquesta_core::paths::Project;
use orquesta_core::{Discard, Discardable};
use orquesta_domain::harness::Harness;
use std::fs;
use std::io::Write;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const IMAGE: &str = "orquesta-agents";
pub(crate) const DOCKERFILE: &str = include_str!("../../../container/Dockerfile");

fn text_output(s: &std::process::Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&s.stdout),
        String::from_utf8_lossy(&s.stderr)
    )
}

/// FNV-1a: stable across Rust versions, unlike `DefaultHasher`. If the volume name changed, the
/// sessions saved in it would be lost.
fn fnv(s: &str) -> u64 {
    fnv_bytes(s.as_bytes())
}

/// The project's identity in its containers' labels: this way stopping one job's containers does not
/// touch those of another project with a job of the same name.
pub fn project_label(root: &Path) -> String {
    crate::project::key(root)
}

/// Stops this project's containers that match the filters (`label=…`) and returns how many.
// Why: a count, not a Result: it only cleans up (the stop button, the end of a run) and docker being
// down means nothing of ours is running either, so "down" and "nothing to stop" both mean 0.
pub fn stop(root: &Path, filters: &[String]) -> usize {
    let mut args = vec![
        "ps".to_string(),
        "-q".into(),
        "--filter".into(),
        format!("label=orquesta.project={}", project_label(root)),
    ];
    for f in filters {
        args.extend(["--filter".into(), f.clone()]);
    }
    let Some(output) = Command::new("docker")
        .args(&args)
        .output()
        .discard(Discard::Cleanup)
    else {
        return 0;
    };
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .filter(|c| {
            Command::new("docker")
                .args(["kill", c])
                .status()
                .discard(Discard::Cleanup)
                .is_some_and(|s| s.success())
        })
        .count()
}

// Why: every container of the project, including the checks and the `context.yaml` provider that run
// without credentials, mounts this volume: the agent's home (tool caches, history) is shared on
// purpose, so a command from the repo can read what an earlier agent left there. No credentials go in
// it (they are mounted per harness), and the `/home/agente` path is baked into the image.
pub fn home_volume(root: &Path) -> String {
    format!("orquesta-home-{}", crate::project::key(root))
}

/// The base image, tagged with the fingerprint of its Dockerfile. A new Dockerfile (a harness
/// version, a tool) has no such fingerprint and gets built; `orquesta-agents` starts pointing at the
/// new one, which is the one the projects' `FROM orquesta-agents` lines use.
pub(crate) fn image_with_fingerprint() -> String {
    format!("{IMAGE}:{:016x}", fnv(DOCKERFILE))
}

/// `docker <what> inspect` silenced: only whether it exists matters.
pub(crate) fn exists(what: &str, name: &str) -> bool {
    Command::new("docker")
        .args([what, "inspect", name])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .discard(Discard::Accessory)
        .is_some_and(|s| s.success())
}

pub(crate) fn ensure_image() -> Result<(), Error> {
    let with_fingerprint = image_with_fingerprint();
    let hay = Command::new("docker")
        .args(["image", "inspect", &with_fingerprint])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|source| Error::DockerNotRunnable { source })?;
    if hay.success() {
        return Ok(());
    }
    // The Dockerfile is embedded and has no context (it copies no files), so it is built from stdin.
    let mut b = Command::new("docker")
        .args(["build", "-q", "-t", IMAGE, "-t", &with_fingerprint, "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|source| Error::ImageNotBuilt {
            image: IMAGE.to_string(),
            source,
        })?;
    // Leaving the block closes stdin, which tells docker that the Dockerfile is complete.
    if let Some(mut s) = b.stdin.take() {
        s.write_all(DOCKERFILE.as_bytes())
            .map_err(|source| Error::DockerfileNotSent { source })?;
    }
    let output = b
        .wait_with_output()
        .map_err(|source| Error::BuildUnexpected {
            image: IMAGE.to_string(),
            source,
        })?;
    if output.status.success() {
        Ok(())
    } else {
        Err(Error::BuildFailed {
            image: IMAGE.to_string(),
            state: output.status,
            output: text_output(&output),
        })
    }
}

/// The run's image: the base one, or the project's if it declares its tools in
/// `.orquesta/Dockerfile` (`FROM orquesta-agents` plus its toolchain). The name carries the hash of
/// the content, so changing the Dockerfile builds another image without deleting the old one.
pub fn project_image(root: &Path) -> Result<String, Error> {
    ensure_image()?;
    let df = Project::new(root).dockerfile();
    let Some(content) = orquesta_core::file::read_text(&df).if_exists()? else {
        return Ok(IMAGE.to_string());
    };
    // `docker build` runs the Dockerfile's `RUN` steps with network: only the version the person accepted.
    crate::trust::require(root, crate::trust::Piece::Dockerfile, &content)?;
    // The context travels with the clone too: what the Dockerfile may `COPY` is accepted as well.
    let manifest = context_manifest(root)?;
    if let Some(m) = &manifest {
        crate::trust::require(root, crate::trust::Piece::ImageContext, m)?;
    }
    build_project_image(root, &df, &content, manifest.as_deref())
}

/// Builds the image a Dockerfile `content` describes, unless it already exists, and returns its tag.
/// The tag is the one [`project_image`] computes for that content, so a test build is reused.
fn build_project_image(
    root: &Path,
    df: &Path,
    content: &str,
    manifest: Option<&str>,
) -> Result<String, Error> {
    // The project's fingerprint includes the base's: a new base rebuilds the projects' images.
    let tag = format!(
        "orquesta-project-{:016x}",
        fnv(&format!(
            "{}\n{content}\n{}",
            image_with_fingerprint(),
            manifest.unwrap_or("")
        ))
    );
    if !exists("image", &tag) {
        let ctx = BuildContext::of(root)?;
        let output = Command::new("docker")
            .args(["build", "-q", "-t", &tag, "-f"])
            .arg(df)
            .arg(ctx.path())
            .output()
            .map_err(|source| Error::ProjectImageNotBuilt { source })?;
        if !output.status.success() {
            return Err(Error::ProjectBuildFailed {
                path: df.to_path_buf(),
                state: output.status,
                output: text_output(&output),
            });
        }
    }
    Ok(tag)
}

/// Builds a proposed Dockerfile without writing it into the project, to show the build's error
/// before the person accepts it. Nothing is trusted: the text is only built.
pub fn try_build(root: &Path, content: &str) -> Result<(), Error> {
    ensure_image()?;
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let df = std::env::temp_dir().join(format!("orquesta-dockerfile-{}-{n}", std::process::id()));
    orquesta_core::file::write_atomic(&df, content)?;
    let built = context_manifest(root)
        .and_then(|m| build_project_image(root, &df, content, m.as_deref()))
        .map(drop);
    orquesta_core::file::delete_if_exists(&df).ignore(Discard::Cleanup);
    built
}

/// What a run may write. It has no default value: the broadest permission (`WholeProject`) is always
/// requested by name, never comes from a `Default` or a `None`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Writes {
    /// The whole project writable (except `.orquesta` and `.git`, which are always read-only).
    WholeProject,
    /// The project comes in read-only and only these directories are writable.
    Only(Vec<PathBuf>),
}

impl Writes {
    /// What a step declares: without `writes`, or with `writes: [.]`, it is the whole project.
    pub fn from_declaration(declared: Option<&[String]>) -> Self {
        match declared {
            None => Writes::WholeProject,
            Some([one]) if one == "." => Writes::WholeProject,
            // Why: `./src` and `src` are the same folder, but `Path::starts_with` tells them apart,
            // so a link under `./src` would go unreported by `links::writes_through`.
            Some(v) => Writes::Only(
                v.iter()
                    .map(|d| {
                        Path::new(d)
                            .components()
                            .filter(|c| *c != std::path::Component::CurDir)
                            .collect()
                    })
                    .collect(),
            ),
        }
    }

    fn is_scoped(&self) -> bool {
        matches!(self, Writes::Only(_))
    }

    fn dirs(&self) -> &[PathBuf] {
        match self {
            Writes::WholeProject => &[],
            Writes::Only(v) => v,
        }
    }
}

/// What a run sees and may write. `freezes` goes read-only on top of `writes`.
/// It does not implement `Default`: it is built with [`Mounts::with`], which requires stating the write access.
#[derive(Debug, Clone)]
pub struct Mounts {
    pub writes: Writes,
    pub freezes: Vec<PathBuf>,
    /// Files or directories from outside the project, read-only and at their same absolute path.
    pub reads: Vec<PathBuf>,
    /// Directories the run sees empty: a tmpfs on top. This way one divergence's approach does not
    /// see what the others write.
    pub hidden: Vec<PathBuf>,
    /// Subagent slot state, mounted writable at `/run/orquesta-caps` because the hook runs inside
    /// the container and `.orquesta` is read-only. It is a barrier: the agent runs as the same user
    /// and could touch it if it finds it.
    pub caps: Option<PathBuf>,
    /// The directory where the step writes its questions. Always writable, even though the rest of
    /// `.orquesta` is read-only.
    pub questions: Option<PathBuf>,
    /// The directory where the step leaves the suggested commit message. Writable, like the questions
    /// one.
    pub commit: Option<PathBuf>,
    /// The directory where the step leaves its growth request. Writable, like the questions and commit
    /// ones.
    pub grow: Option<PathBuf>,
    /// The directory where the step leaves its handoff note. Writable, like the commit one.
    pub notes: Option<PathBuf>,
    /// A reviewer's report folder: `(host folder, project path)`. The host folder is mounted over the
    /// project path, so the report does not land in the person's tree.
    pub review: Option<(PathBuf, PathBuf)>,
    /// The job's state folder for this run, read-only: the agent reads its history (reviews, approved
    /// outputs) without seeing the other jobs or being able to write it.
    pub state: Option<PathBuf>,
    /// Label of this step's container (`orquesta.step=<id>/<nombre>`), so it can be stopped.
    pub step: Option<String>,
    /// The step is a review: its questions never halt and are recorded as `parcial`.
    pub reviewer: bool,
    /// The run's cost meter (see `crate::meter`), if the harness talks to a metered provider. The
    /// container reaches it through a socket mounted read-only, never through the host's network.
    pub meter: Option<crate::meter::Endpoint>,
    /// The copy of the project the run works in (see `RunSpace` in the engine): it is mounted at the
    /// project's path instead of the person's tree.
    pub space: Option<PathBuf>,
}

orquesta_core::without_default!(Writes, Mounts);

impl Mounts {
    /// A run with this write access and nothing else: no reads from outside, no directories for
    /// questions, commit, growth or notes.
    pub fn with(writes: Writes) -> Self {
        Self {
            writes,
            freezes: Vec::new(),
            reads: Vec::new(),
            hidden: Vec::new(),
            caps: None,
            questions: None,
            commit: None,
            grow: None,
            notes: None,
            review: None,
            state: None,
            step: None,
            reviewer: false,
            space: None,
            meter: None,
        }
    }
}

/// The job's folder when the run mounts it read-only: not when the step hides it (or something that
/// resolves to it), since docker refuses two mounts on the same target.
fn visible_state(root: &Path, m: &Mounts) -> Result<Option<PathBuf>, Error> {
    let Some(e) = m.state.as_ref().filter(|e| e.is_dir()) else {
        return Ok(None);
    };
    let state = agent_dir(root, e)?;
    for d in &m.hidden {
        if agent_dir(root, d)? == state {
            return Ok(None);
        }
    }
    Ok(Some(state))
}

/// The `-v` and `-w` of a run. Docker does not stack them in the order given: it mounts the shallower
/// targets first, so a mount inside another always wins.
// Why: a `:` in a path makes the `-v` spec malformed and docker refuses to start (the spec is
// `path:path[:ro]`), so a hostile folder name fails closed; there is no validator on purpose.
pub fn mount_args(root: &Path, m: &Mounts) -> Result<Vec<String>, Error> {
    let r = root.display().to_string();
    let ro = if m.writes.is_scoped() { ":ro" } else { "" };
    // Same path inside and outside: the logs and sessions cite absolute paths. With a space, what is
    // mounted at that path is the run's copy, not the person's tree.
    let origin = m
        .space
        .as_ref()
        .map_or_else(|| r.clone(), |e| e.display().to_string());
    let mut a = vec![
        "-v".into(),
        format!("{origin}:{r}{ro}"),
        "-w".into(),
        r.clone(),
    ];
    let mut mount =
        |p: &Path, suffix: &str| a.extend(["-v".into(), format!("{0}:{0}{suffix}", p.display())]);
    // `.orquesta` belongs to the operator (job state, reviews, phases, roles): no agent writes it.
    // This way the author cannot touch the review it is fixing.
    let orquesta = Project::new(root).orquesta();
    if orquesta.is_dir() {
        mount(&orquesta, ":ro");
    }
    // With writes to the whole project, the outputs of the other steps (`.orquesta-review`,
    // `.orquesta-research`, …) are read-only: a step does not write another's review (A11).
    if !m.writes.is_scoped() {
        for d in step_outputs(root)? {
            mount(&d, ":ro");
        }
    }
    // The codegraph index is a cache that `codegraph sync` regenerates. With the project read-only,
    // SQLite still needs to write its lock for the agent to query it.
    let index = root.join(".codegraph");
    if m.writes.is_scoped() && index.is_dir() {
        mount(&without_links(root, &index)?, "");
    }
    // The job's folder, read-only; the agent's (questions, commit, notes, growth) go inside it and
    // deeper, so their write access wins.
    // A step that hides the job's folder (its logs) gets the tmpfs below instead: docker refuses two
    // mounts on the same target.
    if let Some(state) = visible_state(root, m)? {
        mount(&state, ":ro");
    }
    for p in [&m.questions, &m.commit, &m.notes, &m.grow]
        .into_iter()
        .flatten()
    {
        mount(&agent_dir(root, p)?, "");
    }
    // The meter's socket: connecting works on a read-only mount, and the agent cannot replace it.
    if let Some(e) = &m.meter {
        mount(&e.dir, ":ro");
    }
    // Directories, not files: Claude writes to a temporary file and renames it in the same directory,
    // and that fails on a mounted file (tested 2026-10-17).
    for d in m.writes.dirs() {
        mount(&agent_dir(root, d)?, "");
    }
    for p in &m.freezes {
        mount(&without_links(root, p)?, ":ro");
    }
    // Reads live outside the project and are mounted at their same path. A loose file is enough to
    // read: the rename problem is only about writing.
    for p in &m.reads {
        let c = p.canonicalize().map_err(|source| Error::Canonicalize {
            path: p.clone(),
            source,
        })?;
        // Reads arrive as canonical paths. If canonicalizing changes one, there is a symlink on the
        // path and what it points to would be mounted: it is not mounted (review 10, B01).
        if &c != p {
            return Err(Error::Symlink {
                p: p.clone(),
                current: c,
            });
        }
        mount(&c, ":ro");
    }
    for g in crate::git::git_mounts(root)? {
        mount(&g, ":ro");
    }
    a.extend(review_mount(root, m)?);
    // The mount point has to exist: inside the read-only project, docker cannot create it.
    for d in &m.hidden {
        a.extend(["--tmpfs".into(), agent_dir(root, d)?.display().to_string()]);
    }
    // The subagent slots go writable to a path outside the project: the hook runs inside the
    // container and `.orquesta` is read-only. The path is not published in the project.
    if let Some(t) = &m.caps {
        let t = agent_dir(root, t)?;
        a.extend([
            "-v".into(),
            format!("{}:/run/orquesta-caps:rw", t.display()),
        ]);
        a.extend(["-e".into(), "ORQUESTA_CAPS=/run/orquesta-caps".into()]);
    }
    Ok(a)
}

/// The reviewer's report: a folder of the host over the path the plan names. Both ends are made by the
/// host and checked (no symlinks, nothing outside), so docker never creates the mount point as root.
fn review_mount(root: &Path, m: &Mounts) -> Result<Vec<String>, Error> {
    let Some((host, target)) = &m.review else {
        return Ok(Vec::new());
    };
    Ok(vec![
        "-v".into(),
        format!(
            "{}:{}",
            agent_dir(root, host)?.display(),
            agent_dir(root, target)?.display()
        ),
    ])
}

/// The `.orquesta-*` folders at the project root: step outputs (reviews, research, divergences).
/// Only those that exist and are real folders, not symlinks.
/// If the root cannot be listed it is an error: it would not be known which outputs are read-only.
fn step_outputs(root: &Path) -> Result<Vec<PathBuf>, Error> {
    let mut out: Vec<PathBuf> = orquesta_core::file::list(root)
        .require()?
        .into_iter()
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with(orquesta_core::paths::OUTPUT_PREFIX)
        })
        .filter(|e| {
            e.file_type()
                .discard(Discard::Accessory)
                .is_some_and(|t| t.is_dir())
        })
        .map(|e| e.path())
        .collect();
    out.sort();
    Ok(out)
}

/// A folder that orquesta mounts for a run. If it is part of the host's state (under the app's data
/// folder, outside the project) the host creates it and owns it; otherwise it has to be in the
/// project and have no symlinks on the path. Any other absolute path is rejected: nothing outside
/// those two places is mounted writable.
fn agent_dir(root: &Path, p: &Path) -> Result<PathBuf, Error> {
    if p.is_absolute()
        && !p.starts_with(root)
        && let Some(base) = orquesta_core::state::base()
        && p.starts_with(&base)
    {
        if p.components().any(|c| c == std::path::Component::ParentDir) {
            return Err(Error::OutsideProject {
                path: p.to_path_buf(),
            });
        }
        fs::create_dir_all(p).map_err(|source| Error::WriteAtPath {
            path: p.to_path_buf(),
            source,
        })?;
        return Ok(p.to_path_buf());
    }
    let d = create_dir(root, p)?;
    without_links(root, &d)
}

/// Resolves `p` without symlinks and creates the directory if it is missing. Returns the resolved path.
fn create_dir(root: &Path, p: &Path) -> Result<PathBuf, Error> {
    let p = without_links(root, p)?;
    // ignored: the `create_dir_all` that follows reports a failure to read it
    if let Some(m) = fs::metadata(&p).discard(Discard::View)
        && !m.is_dir()
    {
        return Err(Error::WritesNeedFolder { path: p });
    }
    fs::create_dir_all(&p).map_err(|source| Error::WriteAtPath {
        path: p.clone(),
        source,
    })?;
    Ok(p)
}

/// A path to be mounted: inside the project, outside `.git` and with no symlink on the path. An agent
/// with write access can plant `informe -> .orquesta/jobs/<id>`; if the symlink were followed, a
/// later step would mount with write access what the floor protects (docker orders the mounts by
/// depth, so the deepest wins). What does not exist yet is accepted: orquesta creates it and checks
/// again before mounting.
pub fn without_links(root: &Path, p: &Path) -> Result<PathBuf, Error> {
    // Relative to the project, or absolute but inside it.
    let rel = if p.is_absolute() {
        p.strip_prefix(root).map_err(|_| Error::OutsideProject {
            path: p.to_path_buf(),
        })?
    } else {
        p
    };
    let mut current = root.to_path_buf();
    for c in rel
        .components()
        .filter(|c| *c != std::path::Component::CurDir)
    {
        if c == std::path::Component::ParentDir {
            return Err(Error::OutsideProject {
                path: p.to_path_buf(),
            });
        }
        if c.as_os_str() == ".git" {
            return Err(Error::MountInGit {
                path: p.to_path_buf(),
            });
        }
        current.push(c);
        // A path segment that does not exist ends the path; one that cannot be inspected could be a
        // symlink, and it is not accepted (8s).
        match fs::symlink_metadata(&current) {
            Ok(md) if md.file_type().is_symlink() => {
                return Err(Error::Symlink {
                    p: p.to_path_buf(),
                    current,
                });
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
            Err(source) => {
                return Err(orquesta_core::Error::Io {
                    path: current,
                    source,
                }
                .into());
            }
        }
    }
    Ok(root.join(rel))
}

/// The label that lets the containers of a server operation be found. Without an operation (CLI),
/// none is added: the UI control does not have to find that run.
fn label_operation(c: &mut Command, origin: &Origin) {
    if let Some(label) = origin.label() {
        c.args(["--label", &label]);
    }
}

/// `docker run` ready to receive the harness's arguments. Without a harness, the container gets no
/// credentials: it is for the checks, which run commands written by an agent.
pub fn wrap(
    root: &Path,
    interactive: bool,
    program: &str,
    m: &Mounts,
    harness: Option<Harness>,
    origin: &Origin,
) -> Result<Command, Error> {
    let root = root.canonicalize().map_err(|source| Error::Canonicalize {
        path: root.to_path_buf(),
        source,
    })?;
    let m = crate::links::mounts(&root, m)?;
    let image = project_image(&root)?;
    docker_command(&root, interactive, program, &m, harness, origin, &image)
}

/// Inside the container: `socat` exposes the meter's socket as `127.0.0.1:PORT`, where the harness
/// expects an HTTP provider, and the harness replaces this shell. A host firewall cannot block it: the
/// traffic never leaves the machine's filesystem.
fn meter_bridge() -> String {
    format!(
        "socat TCP-LISTEN:{},bind=127.0.0.1,fork,reuseaddr UNIX-CONNECT:\"$ORQUESTA_METER_SOCK\" & exec \"$@\"",
        crate::meter::PORT
    )
}

/// The same `docker run` with the image already resolved. It is split from [`wrap`] so the command
/// can be tested without building the image, which needs Docker.
pub(crate) fn docker_command(
    root: &Path,
    interactive: bool,
    program: &str,
    m: &Mounts,
    harness: Option<Harness>,
    origin: &Origin,
    image: &str,
) -> Result<Command, Error> {
    let md = fs::metadata(root).map_err(|source| Error::Metadata {
        path: root.to_path_buf(),
        source,
    })?;
    let mut c = Command::new("docker");
    // `--init`: the agent does not run as PID 1, which ignores SIGTERM; this way a signal really stops it.
    c.args(["run", "--rm", "--init"]);
    label_operation(&mut c, origin);
    c.args([
        "--label",
        &format!("orquesta.project={}", project_label(root)),
    ]);
    if let Some(step) = &m.step {
        let label = format!("orquesta.step={step}");
        c.args(["--label", &label]);
        if let Some((job, _)) = step.split_once('/') {
            c.args(["--label", &format!("orquesta.job={job}")]);
        }
    }
    // If the orquesta process that launched the agent dies (e.g. the UI restarts), the docker client
    // receives SIGTERM and forwards it to the container: the agent does not keep running orphaned.
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::process::CommandExt;
        // SAFETY: prctl is async-signal-safe and does not touch the parent's memory.
        unsafe {
            c.pre_exec(|| {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                Ok(())
            });
        }
    }
    if interactive {
        c.arg("-it");
    } else if harness.is_some() {
        // The prompt travels through standard input; without `-i`, Docker does not connect the host's
        // pipe to the container. `-t` is not used: the output is saved to the log, not to a terminal.
        c.arg("-i");
    }
    // As the project's owner, so that what the agent writes belongs to the user.
    c.args(["--user", &format!("{}:{}", md.uid(), md.gid())]);
    c.args(["-v", &format!("{}:/home/agente", home_volume(root))]);
    c.args(mount_args(root, m)?);
    c.args(services::for_agents(root)?);
    // The running harness's credentials are passed by name: the value goes into docker's environment,
    // which copies it into the container, and never ends up in the command line or in a log.
    if let Some(harness) = harness {
        let url = m.meter.as_ref().map(|e| e.url.as_str());
        crate::harness::credentials(harness, &mut c, root, &m.reads, url)?;
    }
    if let Some(e) = &m.meter {
        c.env("ORQUESTA_METER_SOCK", e.socket())
            .args(["-e", "ORQUESTA_METER_SOCK"]);
    }
    c.arg(image);
    if m.meter.is_some() {
        // The bridge goes first and the harness takes its place (`exec`): see `meter_bridge`.
        c.args(["sh", "-c", &meter_bridge(), "sh"]);
    }
    c.arg(program);
    Ok(c)
}

#[cfg(test)]
mod tests {
    #[test]
    fn declared_writes_drop_current_dir_components() {
        let w = Writes::from_declaration(Some(&["./src".to_string(), "a/./b".to_string()]));
        assert_eq!(w.dirs(), [PathBuf::from("src"), PathBuf::from("a/b")]);
    }

    use super::*;

    #[test]
    fn operation_label_travels_to_container() {
        let mut c = Command::new("docker");
        label_operation(&mut c, &Origin::ui("42-7"));
        let args: Vec<String> = c
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(args, ["--label", "orquesta.operation=42-7"]);

        let mut c = Command::new("docker");
        label_operation(&mut c, &Origin::cli());
        assert_eq!(c.get_args().count(), 0);
    }

    #[test]
    fn failure_waiting_for_build_keeps_message() {
        // The `wait_with_output` branch cannot be forced without a seam; at least the text the person
        // sees is pinned, the same one it had before the error was typed.
        let e = Error::BuildUnexpected {
            image: IMAGE.to_string(),
            source: std::io::Error::other("boom"),
        };
        assert_eq!(e.to_string(), format!("docker build of {IMAGE}: boom"));
    }

    #[test]
    fn docker_command_carries_operation_label() {
        let d = tempfile::tempdir().unwrap();
        let c = docker_command(
            d.path(),
            false,
            "sh",
            &Mounts::with(Writes::WholeProject),
            None,
            &Origin::ui("42-7"),
            IMAGE,
        )
        .unwrap();
        let args: Vec<String> = c
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert!(
            args.windows(2)
                .any(|pair| pair == ["--label", "orquesta.operation=42-7"]),
            "{args:?}"
        );

        let c = docker_command(
            d.path(),
            false,
            "sh",
            &Mounts::with(Writes::WholeProject),
            None,
            &Origin::cli(),
            IMAGE,
        )
        .unwrap();
        let args: Vec<String> = c
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert!(
            !args.iter().any(|a| a == "orquesta.operation=42-7"),
            "without an operation there is no label: {args:?}"
        );
    }

    #[test]
    fn runs_with_harness_connect_standard_input() {
        let d = tempfile::tempdir().unwrap();
        let args = |interactive, harness| {
            let c = docker_command(
                d.path(),
                interactive,
                "sh",
                &Mounts::with(Writes::WholeProject),
                harness,
                &Origin::cli(),
                IMAGE,
            )
            .unwrap();
            c.get_args()
                .map(|a| a.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
        };
        let claude = args(false, Some(Harness::Claude));
        assert!(claude.iter().any(|a| a == "-i"), "{claude:?}");
        assert!(!claude.iter().any(|a| a == "-it"), "{claude:?}");
        let interactive = args(true, Some(Harness::Claude));
        assert!(interactive.iter().any(|a| a == "-it"), "{interactive:?}");
        // Checks get no prompt: they do not need stdin either.
        let check = args(false, None);
        assert!(!check.iter().any(|a| a == "-i"), "{check:?}");
        assert!(!check.iter().any(|a| a == "-it"), "{check:?}");
    }

    #[test]
    fn volume_is_stable_and_distinct_per_project() {
        // If this value changes, all existing volumes become orphaned.
        // Value computed separately with 64-bit FNV-1a in Python.
        assert_eq!(
            home_volume(Path::new("/p/a")),
            "orquesta-home-a3eba29c60f25c9a"
        );
        assert_ne!(
            home_volume(Path::new("/p/a")),
            home_volume(Path::new("/p/b"))
        );
    }

    #[test]
    fn freezing_a_path_mounts_it_read_only_over_project() {
        let d = tempfile::tempdir().unwrap();
        for p in [".orquesta", "tests", "a", "b"] {
            fs::create_dir_all(d.path().join(p)).unwrap();
        }
        let root = d.path().canonicalize().unwrap();
        let r = root.display().to_string();
        let pos = |args: &[String], s: &str| {
            args.iter()
                .position(|a| a == s)
                .unwrap_or_else(|| panic!("missing {s} in {args:?}"))
        };

        let freezes = Mounts {
            freezes: vec![root.join("tests")],
            ..Mounts::with(Writes::WholeProject)
        };
        let args = mount_args(&root, &freezes).unwrap();
        assert!(pos(&args, &format!("{r}/tests:{r}/tests:ro")) > pos(&args, &format!("{r}:{r}")));
        assert!(
            pos(&args, &format!("{r}/tests:{r}/tests:ro")) > pos(&args, &r),
            "after -w"
        );
        pos(&args, &format!("{r}/.orquesta:{r}/.orquesta:ro"));

        let writes = Mounts {
            freezes: vec![],
            ..Mounts::with(Writes::Only(vec![root.join("a"), root.join("b")]))
        };
        let args = mount_args(&root, &writes).unwrap();
        let (ro, a, b) = (
            pos(&args, &format!("{r}:{r}:ro")),
            pos(&args, &format!("{r}/a:{r}/a")),
            pos(&args, &format!("{r}/b:{r}/b")),
        );
        assert!(ro < a && a < b, "{args:?}");
        pos(&args, &format!("{r}/.orquesta:{r}/.orquesta:ro"));
    }

    #[test]
    fn context_mounts_read_only_at_its_absolute_path() {
        let d = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join("docs")).unwrap();
        let file = outside.path().join("plan.md");
        fs::write(&file, "plan").unwrap();
        let root = d.path().canonicalize().unwrap();
        let context = file.canonicalize().unwrap();
        let (r, c) = (root.display().to_string(), context.display().to_string());

        let m = Mounts {
            reads: vec![context],
            ..Mounts::with(Writes::Only(vec![root.join("docs")]))
        };
        let args = mount_args(&root, &m).unwrap();
        assert!(
            args.contains(&format!("{r}:{r}:ro")),
            "the project is read-only: {args:?}"
        );
        assert!(
            args.contains(&format!("{r}/docs:{r}/docs")),
            "the given area is writable: {args:?}"
        );
        assert!(
            args.contains(&format!("{c}:{c}:ro")),
            "the context is read-only at its path: {args:?}"
        );

        let missing = Mounts {
            reads: vec![outside.path().join("does-not-exist")],
            ..Mounts::with(Writes::WholeProject)
        };
        assert!(
            mount_args(&root, &missing)
                .unwrap_err()
                .to_string()
                .contains("does-not-exist")
        );
    }

    #[test]
    fn a_file_in_writes_is_a_clear_error() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().canonicalize().unwrap();
        fs::write(root.join("calc.py"), "x").unwrap();
        let e = create_dir(&root, &root.join("calc.py")).unwrap_err();
        assert!(matches!(e, Error::WritesNeedFolder { .. }), "{e}");
        assert!(e.to_string().contains("`writes` takes folders"), "{e}");
    }

    #[test]
    fn planted_link_does_not_pull_rug() {
        // An agent with write access to the project plants symlinks; a later step cannot mount their target.
        let d = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join(".orquesta/jobs/t")).unwrap();
        fs::create_dir_all(d.path().join("tests")).unwrap();
        let root = d.path().canonicalize().unwrap();
        std::os::unix::fs::symlink(root.join(".orquesta/jobs/t"), root.join("informe")).unwrap();
        std::os::unix::fs::symlink(outside.path(), root.join("tests/x")).unwrap();
        let writes = Mounts {
            freezes: vec![],
            ..Mounts::with(Writes::Only(vec![root.join("informe")]))
        };
        assert!(
            mount_args(&root, &writes)
                .unwrap_err()
                .message(orquesta_core::Locale::En)
                .contains("link")
        );
        let freezes = Mounts {
            freezes: vec![root.join("tests/x")],
            ..Mounts::with(Writes::WholeProject)
        };
        assert!(
            mount_args(&root, &freezes)
                .unwrap_err()
                .message(orquesta_core::Locale::En)
                .contains("link")
        );
        let outside_mounts = Mounts {
            freezes: vec![],
            ..Mounts::with(Writes::Only(vec![outside.path().to_path_buf()]))
        };
        assert!(
            mount_args(&root, &outside_mounts)
                .unwrap_err()
                .message(orquesta_core::Locale::En)
                .contains("outside the project")
        );
        let climbing = Mounts {
            freezes: vec![root.join("tests/../../x")],
            ..Mounts::with(Writes::WholeProject)
        };
        assert!(
            mount_args(&root, &climbing)
                .unwrap_err()
                .message(orquesta_core::Locale::En)
                .contains("outside the project")
        );
        let new = Mounts {
            freezes: vec![],
            ..Mounts::with(Writes::Only(vec![root.join("a/b/c")]))
        };
        let r = root.display();
        assert!(
            mount_args(&root, &new)
                .unwrap()
                .contains(&format!("{r}/a/b/c:{r}/a/b/c")),
            "a new directory is mounted whole"
        );
        let git = Mounts {
            freezes: vec![],
            ..Mounts::with(Writes::Only(vec![root.join(".git/hooks")]))
        };
        assert!(
            mount_args(&root, &git)
                .unwrap_err()
                .to_string()
                .contains(".git")
        );
        // The review's directory is created by orquesta inside `.orquesta`, with no symlinks: it is valid.
        let reviewer = Mounts {
            freezes: vec![],
            ..Mounts::with(Writes::Only(vec![root.join(".orquesta/jobs/t/02-review")]))
        };
        assert!(mount_args(&root, &reviewer).is_ok());
    }

    #[test]
    fn hide_mounts_empty_tmpfs_on_top_and_does_not_follow_links() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().canonicalize().unwrap();
        let r = root.display().to_string();
        let m = Mounts {
            hidden: vec![root.join("div/b")],
            ..Mounts::with(Writes::Only(vec![root.join("div/a")]))
        };
        let args = mount_args(&root, &m).unwrap();
        let i = args
            .iter()
            .position(|a| a == "--tmpfs")
            .expect("missing --tmpfs");
        assert_eq!(args[i + 1], format!("{r}/div/b"));
        assert!(
            root.join("div/b").is_dir(),
            "docker needs the mount point inside the read-only project"
        );
        std::os::unix::fs::symlink(root.join("div/a"), root.join("enlace")).unwrap();
        let link = Mounts {
            hidden: vec![root.join("enlace")],
            ..Mounts::with(Writes::WholeProject)
        };
        assert!(
            mount_args(&root, &link)
                .unwrap_err()
                .to_string()
                .contains("link")
        );
    }

    #[test]
    fn a_hidden_state_folder_is_not_also_mounted_read_only() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().canonicalize().unwrap();
        let job = root.join("state/jobs/j");
        fs::create_dir_all(&job).unwrap();
        let m = Mounts {
            state: Some(job.clone()),
            hidden: vec![job.clone()],
            ..Mounts::with(Writes::Only(vec![root.join("div/a")]))
        };
        let args = mount_args(&root, &m).unwrap();
        let target = job.display().to_string();
        let on_target = args
            .iter()
            .filter(|a| **a == target || a.starts_with(&format!("{target}:")))
            .count();
        assert_eq!(on_target, 1, "one mount per target: {args:?}");
        assert!(args.contains(&"--tmpfs".to_string()));
    }

    #[test]
    fn codegraph_index_can_be_queried_with_read_only_project() {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join(".codegraph")).unwrap();
        fs::create_dir_all(d.path().join("docs")).unwrap();
        let root = d.path().canonicalize().unwrap();
        let i = root.join(".codegraph").display().to_string();
        let m = Mounts {
            ..Mounts::with(Writes::Only(vec![root.join("docs")]))
        };
        let args = mount_args(&root, &m).unwrap();
        assert!(args.contains(&format!("{i}:{i}")), "{args:?}");
        // With the project writable it is already visible: no other mount is needed.
        let args = mount_args(&root, &Mounts::with(Writes::WholeProject)).unwrap();
        assert!(!args.iter().any(|a| a.contains(".codegraph")), "{args:?}");
    }

    /// A project that is a `git worktree` (its `.git` is a `gitdir:` file pointing outside the
    /// mount) sees the main repo's git dir read-only at its same path, once even if a nested repo is
    /// another worktree of the same repo; a broken pointer stops the run with a clear error.
    #[test]
    fn worktree_project_mounts_main_git_dir_read_only_once() {
        let d = tempfile::tempdir().unwrap();
        let base = d.path().canonicalize().unwrap();
        let (main, root) = (base.join("main"), base.join("wt"));
        let git = |args: &[&str]| {
            assert!(
                Command::new("git")
                    .args(["-c", "user.email=a@b", "-c", "user.name=a"])
                    .args(args)
                    .status()
                    .unwrap()
                    .success()
            );
        };
        let m = main.display().to_string();
        git(&["init", "-q", &m]);
        git(&["-C", &m, "commit", "-q", "--allow-empty", "-m", "x"]);
        git(&[
            "-C",
            &m,
            "worktree",
            "add",
            "-q",
            &root.display().to_string(),
        ]);
        let nested = root.join("repos/n").display().to_string();
        git(&["-C", &m, "worktree", "add", "-q", "-b", "n", &nested]);

        let args = mount_args(&root, &Mounts::with(Writes::WholeProject)).unwrap();
        let ro = |p: String| format!("{p}:{p}:ro");
        let count = |s: &str| args.iter().filter(|a| *a == s).count();
        assert_eq!(count(&ro(format!("{m}/.git"))), 1, "{args:?}");
        assert_eq!(count(&ro(format!("{}/.git", root.display()))), 1);
        assert_eq!(count(&ro(format!("{nested}/.git"))), 1);
        assert!(!args.iter().any(|a| a.contains("worktrees/")), "{args:?}");

        fs::write(root.join(".git"), "gitdir: /nowhere/.git/worktrees/wt\n").unwrap();
        let e = mount_args(&root, &Mounts::with(Writes::WholeProject)).unwrap_err();
        assert!(matches!(e, Error::GitdirMissing { .. }), "{e}");
    }

    #[test]
    fn mount_args_mounts_questions_with_write() {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join(".orquesta")).unwrap();
        fs::create_dir_all(d.path().join("docs")).unwrap();
        let root = d.path().canonicalize().unwrap();
        let questions = root.join(".orquesta/jobs/t1/questions/author");
        let m = Mounts {
            questions: Some(questions.clone()),
            ..Mounts::with(Writes::Only(vec![root.join("docs")]))
        };
        let args = mount_args(&root, &m).unwrap();
        let p = questions.display().to_string();
        assert!(args.contains(&format!("{p}:{p}")), "{args:?}");
        assert!(!args.contains(&format!("{p}:{p}:ro")), "{args:?}");
    }

    #[test]
    fn with_write_on_whole_project_other_step_outputs_are_read_only() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().canonicalize().unwrap();
        fs::create_dir_all(root.join(".orquesta-review/t/audit")).unwrap();
        fs::create_dir_all(root.join(".orquesta-research")).unwrap();
        let r = root.display();
        let args = mount_args(&root, &Mounts::with(Writes::WholeProject)).unwrap();
        for d in [".orquesta-review", ".orquesta-research"] {
            assert!(
                args.contains(&format!("{r}/{d}:{r}/{d}:ro")),
                "{d}: {args:?}"
            );
        }
        // A bounded step already sees the whole project read-only: no need to repeat it.
        let bounded = Mounts::with(Writes::Only(vec![root.join("docs")]));
        let args = mount_args(&root, &bounded).unwrap();
        assert!(
            !args.iter().any(|a| a.contains(".orquesta-review")),
            "{args:?}"
        );
    }

    /// A segment that cannot be inspected (no permission) does not count as "does not exist": it could
    /// be a symlink (8s).
    #[test]
    fn segment_that_cannot_be_inspected_does_not_pass_as_no_links() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let closed = d.path().join("closed");
        std::fs::create_dir(&closed).unwrap();
        std::os::unix::fs::symlink("/etc", closed.join("enlace")).unwrap();
        std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o000)).unwrap();
        let r = without_links(d.path(), Path::new("closed/enlace/passwd"));
        std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(
            orquesta_core::Discardable::discard(r.as_ref(), orquesta_core::Discard::NotTheShape)
                .is_none(),
            "{r:?}"
        );
    }

    /// Runs `f` with `dir` without read permission (but with traverse permission) and restores it.
    fn without_read<T>(dir: &std::path::Path, f: impl FnOnce() -> T) -> T {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o300)).unwrap();
        let r = f();
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        r
    }

    /// If the root cannot be listed, it is not known which `.orquesta-*` outputs of other steps are
    /// read-only: the mount fails instead of leaving them writable (review 9, A3).
    #[test]
    fn without_listing_root_is_not_mounted_with_write() {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join(".orquesta-review")).unwrap();
        let r = without_read(d.path(), || {
            mount_args(d.path(), &Mounts::with(Writes::WholeProject)).map(|a| a.len())
        });
        assert!(r.is_err(), "it was mounted anyway: {r:?}");
    }

    /// Review 11, C1.9: the project image's build does not receive the jobs.
    #[test]
    fn build_context_is_not_orquesta_dir() {
        let d = tempfile::tempdir().unwrap();
        let jobs = Project::new(d.path()).jobs().join("t");
        fs::create_dir_all(&jobs).unwrap();
        fs::write(jobs.join("01-author.prompt.md"), "secret").unwrap();
        let ctx = BuildContext::of(d.path()).unwrap();
        assert_ne!(ctx.path(), Project::new(d.path()).orquesta());
        assert_eq!(fs::read_dir(ctx.path()).unwrap().count(), 0);
        let empty = ctx.path().to_path_buf();
        drop(ctx);
        assert!(!empty.exists());

        fs::create_dir_all(Project::new(d.path()).orquesta().join(IMAGE_CONTEXT)).unwrap();
        let ctx = BuildContext::of(d.path()).unwrap();
        assert_eq!(
            ctx.path(),
            Project::new(d.path()).orquesta().join(IMAGE_CONTEXT)
        );
    }

    /// The context travels with the clone: any change to it must change what the person accepts.
    #[test]
    fn manifest_changes_with_any_byte_and_never_follows_links() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(context_manifest(d.path()).unwrap(), None);
        let ctx = Project::new(d.path()).orquesta().join(IMAGE_CONTEXT);
        fs::create_dir_all(ctx.join("sub")).unwrap();
        fs::write(ctx.join("sub/a.sh"), "echo a\n").unwrap();
        let first = context_manifest(d.path()).unwrap().unwrap();
        assert_eq!(context_manifest(d.path()).unwrap().unwrap(), first);
        fs::write(ctx.join("sub/a.sh"), "echo b\n").unwrap();
        let edited = context_manifest(d.path()).unwrap().unwrap();
        assert_ne!(edited, first);
        // A link is recorded by its target, not followed: the file it points to may change freely.
        let outside = d.path().join("outside");
        fs::write(&outside, "x").unwrap();
        std::os::unix::fs::symlink(&outside, ctx.join("l")).unwrap();
        let linked = context_manifest(d.path()).unwrap().unwrap();
        assert!(linked.contains("l l -> "), "{linked}");
        fs::write(&outside, "changed").unwrap();
        assert_eq!(context_manifest(d.path()).unwrap().unwrap(), linked);
    }
}
