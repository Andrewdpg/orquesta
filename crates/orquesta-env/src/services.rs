//! Auxiliary services that the operator declares in `.orquesta/services.yaml`: a test server, a mock
//! database, an MCP. orquesta starts and restores them; the agent only uses them.
//! In the Inerxia challenge (17-oct) an agent deleted the test server's script because it lived inside
//! the project, where it writes. So what the operator mounts has to be outside, and read-only.

use crate::Error;
use orquesta_core::fnv_bytes;
use orquesta_core::{Discard, Discardable};
use orquesta_domain::ids::valid_slug;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(deny_unknown_fields)]
pub struct Service {
    pub name: String,
    /// Empty for a host service (`host_port`): nothing runs.
    #[serde(default)]
    pub image: String,
    /// A port of the person's own machine the agent may reach, as `host.docker.internal:<port>`. The
    /// entry runs nothing; it only tells the agent where it is, like any other service.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_port: Option<u16>,
    /// Runs with `sh -c`, so the operator can write it as in their terminal.
    pub command: Option<String>,
    /// Only to tell the agent where it is: it is not published on the host.
    #[serde(default)]
    pub port: u16,
    /// Names of host variables: the value never goes through the YAML or the command line.
    #[serde(default)]
    pub environment: Vec<String>,
    #[serde(default)]
    pub files: Vec<File>,
    /// Command that runs inside the service to return it to its base state.
    pub restore: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "ServiceFile"))]
#[serde(deny_unknown_fields)]
pub struct File {
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub from: PathBuf,
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub to: PathBuf,
}

fn hash(root: &Path) -> String {
    crate::project::key(root)
}

pub fn network(root: &Path) -> String {
    format!("orquesta-{}", hash(root))
}

/// Fixed name per project: `stop_service` only removes what orquesta started, and the agent reaches it by
/// that name on the network.
pub fn container(root: &Path, name: &str) -> String {
    format!("orquesta-srv-{}-{name}", hash(root))
}

/// How a container reaches the machine it runs on (docker maps it with `--add-host ...:host-gateway`).
const HOST_NAME: &str = "host.docker.internal";

fn is_variable(v: &str) -> bool {
    v.chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && v.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// The declaration the container is running, to detect one started with another.
pub fn fingerprint(s: &Service) -> String {
    let text = serde_json::to_string(s).expect("a service always serializes");
    format!("{:016x}", fnv_bytes(text.as_bytes()))
}

/// The fingerprint of the container that already exists, or `None` if there is no such container.
pub fn running_fingerprint(root: &Path, name: &str) -> Option<String> {
    let root = real_root(root).discard(Discard::Accessory)?;
    let c = container(&root, name);
    let o = Command::new("docker")
        .args([
            "inspect",
            "-f",
            r#"{{index .Config.Labels "orquesta.huella"}}"#,
            &c,
        ])
        .stderr(Stdio::null())
        .output()
        .discard(Discard::Accessory)?;
    o.status
        .success()
        .then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

fn validate_absolute(services: &[Service]) -> Result<(), Error> {
    for s in services {
        for a in &s.files {
            if !a.from.is_absolute() || !a.to.is_absolute() {
                return Err(Error::AbsolutePathRequired {
                    service: s.name.clone(),
                    from: a.from.clone(),
                    to: a.to.clone(),
                });
            }
        }
    }
    Ok(())
}

/// Validates what does not depend on the project: names, repetitions, environment and absolute paths.
pub fn from_text(text: &str) -> Result<Vec<Service>, Error> {
    from_text_with(None, text)
}

fn from_text_with(origin: Option<&Path>, text: &str) -> Result<Vec<Service>, Error> {
    let location = origin
        .map(|p| format!("`{}`", p.display()))
        .unwrap_or_else(|| "`services.yaml`".to_string());
    let mut services: Vec<Service> =
        serde_saphyr::from_str(text).map_err(|source| Error::MalformedServices {
            location: location.clone(),
            source: Box::new(source),
        })?;
    let mut seen = std::collections::HashSet::new();
    for s in &mut services {
        let n = s.name.clone();
        if !valid_slug(&n) {
            return Err(Error::InvalidServiceName { name: n });
        }
        if !seen.insert(n.clone()) {
            return Err(Error::RepeatedService {
                name: n,
                location: location.clone(),
            });
        }
        // The position, not the entry: if someone wrote `CLAVE=valor`, the error does not repeat the value.
        if let Some(i) = s.environment.iter().position(|v| !is_variable(v)) {
            return Err(Error::EnvEntryNotVariable {
                name: n,
                position: i + 1,
            });
        }
    }
    validate_kinds(&services)?;
    validate_absolute(&services)?;
    Ok(services)
}

/// A service either runs a container (`image` and `port`) or points at a port of the host (`host_port`),
/// never both: a host entry that also runs something would hide what the agent can reach.
fn validate_kinds(services: &[Service]) -> Result<(), Error> {
    for s in services {
        let runs_something = !s.image.is_empty()
            || s.port != 0
            || s.command.is_some()
            || !s.environment.is_empty()
            || !s.files.is_empty()
            || s.restore.is_some();
        match s.host_port {
            Some(_) if runs_something => {
                return Err(Error::ServiceShape {
                    name: s.name.clone(),
                });
            }
            Some(0) => {
                return Err(Error::ServiceShape {
                    name: s.name.clone(),
                });
            }
            Some(_) => {}
            None if s.image.is_empty() || s.port == 0 => {
                return Err(Error::ServiceShape {
                    name: s.name.clone(),
                });
            }
            None => {}
        }
    }
    Ok(())
}

/// Completes the validation of `files` against the project: that they exist and are not inside, where
/// the agent writes. It is what separates `from_text` from what the CLI accepts.
pub fn validate_files(root: &Path, services: &mut [Service]) -> Result<(), Error> {
    validate_absolute(services)?;
    for s in services {
        let n = s.name.clone();
        for a in &mut s.files {
            // Canonical, so an outside symlink that points inside does not pass either.
            let real = a
                .from
                .canonicalize()
                .map_err(|source| Error::FileNotCanonical {
                    service: n.clone(),
                    path: a.from.clone(),
                    source,
                })?;
            if real.starts_with(root) {
                return Err(Error::FileInsideProject {
                    service: n.clone(),
                    path: a.from.clone(),
                    root: root.to_path_buf(),
                });
            }
            a.from = real;
        }
    }
    Ok(())
}

/// Copies a file or folder of the project into the person's own folder for service files, outside the
/// project, and returns where it is now: that absolute path is what `files.from` takes. The person asks
/// for it (the agent cannot declare a file outside the project), and nothing that is a symlink is
/// followed: the agent writes in the project, so a link in it could point anywhere.
pub fn copy_into_home(root: &Path, service: &str, from: &str) -> Result<PathBuf, Error> {
    if !valid_slug(service) {
        return Err(Error::InvalidServiceName {
            name: service.to_string(),
        });
    }
    let source_error = || Error::ServiceFileSource {
        from: from.to_string(),
    };
    let rel = Path::new(from);
    if from.is_empty()
        || rel.is_absolute()
        || rel.components().any(|c| {
            !matches!(
                c,
                std::path::Component::Normal(_) | std::path::Component::CurDir
            )
        })
    {
        return Err(source_error());
    }
    let name = rel.file_name().ok_or_else(source_error)?;
    // Why: `copy_tree` only looks at the last component; a linked folder earlier in the path
    // (`evil -> ~/.ssh`, `from = evil/id_rsa`) would be followed by the OS.
    crate::container::without_links(root, rel)?;
    let dest = orquesta_core::paths::Project::new(root)
        .service_files()
        .join(service)
        .join(name);
    orquesta_core::file::delete_tree_if_exists(&dest)?;
    copy_tree(&root.join(rel), &dest)?;
    Ok(dest)
}

fn copy_tree(from: &Path, to: &Path) -> Result<(), Error> {
    let meta = std::fs::symlink_metadata(from).map_err(|source| Error::WriteAtPath {
        path: from.to_path_buf(),
        source,
    })?;
    if meta.file_type().is_symlink() {
        return Err(Error::ServiceFileSymlink {
            path: from.to_path_buf(),
        });
    }
    if meta.is_dir() {
        orquesta_core::io(std::fs::create_dir_all(to), to)?;
        for e in orquesta_core::file::list(from).require()? {
            copy_tree(&e.path(), &to.join(e.file_name()))?;
        }
        return Ok(());
    }
    orquesta_core::file::copy(from, to)?;
    Ok(())
}

/// The project's services, validated; none if there is no `services.yaml`. `root` already canonical.
pub fn read(root: &Path) -> Result<Vec<Service>, Error> {
    let path = orquesta_core::paths::Project::new(root).services();
    let Some(text) = orquesta_core::file::read_text(&path).if_exists()? else {
        return Ok(vec![]);
    };
    let mut services = from_text_with(Some(&path), &text)?;
    validate_files(root, &mut services)?;
    Ok(services)
}

fn real_root(root: &Path) -> Result<PathBuf, Error> {
    root.canonicalize()
        .map_err(|source| Error::RootNotCanonical {
            root: root.to_path_buf(),
            source,
        })
}

/// The services that run a container, for starting, stopping and restoring: a host entry has none.
fn chosen(root: &Path, name: Option<&str>) -> Result<Vec<Service>, Error> {
    let mut list = chosen_all(root, name)?;
    list.retain(|s| s.host_port.is_none());
    if list.is_empty() {
        return Err(match name {
            Some(n) => Error::UnknownService {
                name: n.to_string(),
            },
            None => Error::NoServices {
                path: orquesta_core::paths::Project::new(root).services(),
            },
        });
    }
    Ok(list)
}

/// The services to touch: all of them, or the one named.
fn chosen_all(root: &Path, name: Option<&str>) -> Result<Vec<Service>, Error> {
    let all = read(root)?;
    if all.is_empty() {
        return Err(Error::NoServices {
            path: orquesta_core::paths::Project::new(root).services(),
        });
    }
    match name {
        None => Ok(all),
        Some(n) => {
            let one: Vec<Service> = all.into_iter().filter(|s| s.name == n).collect();
            if one.is_empty() {
                Err(Error::UnknownService {
                    name: n.to_string(),
                })
            } else {
                Ok(one)
            }
        }
    }
}

fn docker(args: &[&str]) -> Result<(), Error> {
    let output = Command::new("docker")
        .args(args)
        .output()
        .map_err(|source| Error::DockerNotRunnable { source })?;
    std::io::stdout()
        .write_all(&output.stdout)
        .ignore(Discard::View); // ignored: the dump is informative and does not decide the result
    std::io::stderr()
        .write_all(&output.stderr)
        .ignore(Discard::View); // ignored: the dump is informative and does not decide the result
    if output.status.success() {
        Ok(())
    } else {
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        Err(Error::DockerFailed {
            args: args.join(" "),
            state: output.status,
            output: text,
        })
    }
}

fn ensure_network(root: &Path) -> Result<(), Error> {
    let network = network(root);
    if crate::container::exists("network", &network) {
        Ok(())
    } else {
        docker(&["network", "create", &network])
    }
}

/// The `docker run` arguments that put an agent on the services' network and tell it where each one is.
/// The services' `environment` does not go: their credentials belong to the service, not the agent.
pub fn for_agents(root: &Path) -> Result<Vec<String>, Error> {
    let services = read(root)?;
    if services.is_empty() {
        return Ok(vec![]);
    }
    // Without the network, docker does not start the agent. Whether the services are up is up to the
    // operator: a phase that does not use them has no reason to wait for them.
    ensure_network(root)?;
    let mut a = vec!["--network".to_string(), network(root)];
    if services.iter().any(|s| s.host_port.is_some()) {
        // The agent reaches the person's machine: only with the version of `services.yaml` they accepted.
        require_accepted(root)?;
        a.extend(["--add-host".into(), format!("{HOST_NAME}:host-gateway")]);
    }
    for s in &services {
        let var = format!(
            "ORQUESTA_SERVICE_{}",
            s.name.to_uppercase().replace('-', "_")
        );
        let address = match s.host_port {
            Some(port) => format!("{HOST_NAME}:{port}"),
            None => format!("{}:{}", container(root, &s.name), s.port),
        };
        a.extend(["-e".into(), format!("{var}={address}")]);
    }
    Ok(a)
}

/// The name of each running container. One that already exists is started as it is: to change its
/// configuration, first `stop_service`.
/// Bringing up or recreating a service exposes the host variables that `services.yaml` names: only
/// with the version the person accepted (review 11, C1.13).
fn require_accepted(root: &Path) -> Result<(), Error> {
    let path = orquesta_core::paths::Project::new(root).services();
    match orquesta_core::file::read_text(&path).if_exists()? {
        Some(t) => crate::trust::require(root, crate::trust::Piece::Services, &t),
        None => Ok(()),
    }
}

pub fn bring_up(root: &Path, name: Option<&str>) -> Result<Vec<String>, Error> {
    let root = real_root(root)?;
    require_accepted(&root)?;
    let services = chosen(&root, name)?;
    // Before touching anything: without its credential, a service starts anyway and fails in odd ways.
    for s in &services {
        if let Some(v) = s.environment.iter().find(|v| std::env::var_os(v).is_none()) {
            return Err(Error::MissingVariable {
                variable: v.clone(),
                service: s.name.clone(),
            });
        }
    }
    ensure_network(&root)?;
    let network = network(&root);
    let mut done_count = vec![];
    for s in &services {
        let c = container(&root, &s.name);
        if crate::container::exists("container", &c) {
            docker(&["start", &c])?;
        } else {
            let mut a: Vec<String> = [
                "run",
                "-d",
                "--name",
                &c,
                "--network",
                &network,
                "--restart",
                "unless-stopped",
            ]
            .map(String::from)
            .into();
            a.extend([
                "--label".into(),
                format!("orquesta.huella={}", fingerprint(s)),
            ]);
            for f in &s.files {
                a.extend([
                    "-v".into(),
                    format!("{}:{}:ro", f.from.display(), f.to.display()),
                ]);
            }
            // `-e K` without a value: docker takes it from its environment, which inherits ours.
            for v in &s.environment {
                a.extend(["-e".into(), v.clone()]);
            }
            a.push(s.image.clone());
            if let Some(cmd) = &s.command {
                a.extend(["sh".into(), "-c".into(), cmd.clone()]);
            }
            docker(&a.iter().map(String::as_str).collect::<Vec<_>>())?;
        }
        done_count.push(c);
    }
    Ok(done_count)
}

pub fn stop_service(root: &Path, name: Option<&str>) -> Result<Vec<String>, Error> {
    let root = real_root(root)?;
    let mut done_count = vec![];
    for s in chosen(&root, name)? {
        let c = container(&root, &s.name);
        docker(&["rm", "-f", &c])?;
        done_count.push(c);
    }
    Ok(done_count)
}

/// Takes one down and brings it back up: it loses its data, so the UI asks for confirmation.
pub fn recreate(root: &Path, name: &str) -> Result<Vec<String>, Error> {
    // Before taking anything down: an unaccepted `services.yaml` does not leave the service down.
    require_accepted(&real_root(root)?)?;
    stop_service(root, Some(name))?;
    bring_up(root, Some(name))
}

/// Without a name, restores the ones that declare how; if a named one does not declare it, it is an error.
pub fn restore(root: &Path, name: Option<&str>) -> Result<Vec<String>, Error> {
    let root = real_root(root)?;
    let mut done_count = vec![];
    for s in chosen(&root, name)? {
        let Some(cmd) = &s.restore else {
            if name.is_some() {
                return Err(Error::NoRestore {
                    service: s.name.clone(),
                });
            }
            continue;
        };
        let c = container(&root, &s.name);
        docker(&["exec", &c, "sh", "-c", cmd])?;
        done_count.push(c);
    }
    Ok(done_count)
}

/// `(name, state according to docker or "not running", address for the agent)`.
pub fn state(root: &Path, name: Option<&str>) -> Result<Vec<(String, String, String)>, Error> {
    let root = real_root(root)?;
    Ok(chosen_all(&root, name)?
        .into_iter()
        .map(|s| {
            if let Some(port) = s.host_port {
                return (s.name, "host".to_string(), format!("{HOST_NAME}:{port}"));
            }
            let c = container(&root, &s.name);
            let output = Command::new("docker")
                .args(["container", "inspect", "-f", "{{.State.Status}}", &c])
                .stderr(Stdio::null())
                .output();
            // Only shown: if `docker inspect` does not run, the service appears as not running.
            let state = match output.discard(Discard::View) {
                Some(o) if o.status.success() => {
                    String::from_utf8_lossy(&o.stdout).trim().to_string()
                }
                _ => "not running".to_string(),
            };
            (s.name, state, format!("{c}:{}", s.port))
        })
        .collect())
}

#[cfg(test)]
mod tests {
    #[test]
    fn copying_into_the_home_does_not_follow_links_nor_climb() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().canonicalize().unwrap();
        let init = root.join("db/init");
        std::fs::create_dir_all(&init).unwrap();
        std::fs::write(init.join("a.sql"), "select 1").unwrap();
        let to = copy_into_home(&root, "oracle", "db/init").unwrap();
        assert!(
            !to.starts_with(&root),
            "outside the project: {}",
            to.display()
        );
        assert_eq!(
            std::fs::read_to_string(to.join("a.sql")).unwrap(),
            "select 1"
        );
        for bad in ["../x", "/etc", ""] {
            assert!(copy_into_home(&root, "oracle", bad).is_err(), "{bad}");
        }
        assert!(copy_into_home(&root, "Bad Name", "db/init").is_err());
        std::os::unix::fs::symlink("/etc/hostname", init.join("link")).unwrap();
        let e = copy_into_home(&root, "oracle", "db/init").unwrap_err();
        assert!(
            e.to_string().contains("symlink") || e.to_string().contains("simbólico"),
            "{e}"
        );
    }

    use super::*;
    use std::fs;

    #[test]
    fn copying_into_the_home_does_not_go_through_a_linked_folder() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().canonicalize().unwrap();
        let secret = tempfile::tempdir().unwrap();
        fs::create_dir(secret.path().join(".ssh")).unwrap();
        fs::write(secret.path().join(".ssh/id_rsa"), "key").unwrap();
        std::os::unix::fs::symlink(secret.path(), root.join("evil")).unwrap();
        assert!(copy_into_home(&root, "oracle", "evil/.ssh").is_err());
    }

    fn with(yaml: &str) -> (tempfile::TempDir, Result<Vec<Service>, Error>) {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join(".orquesta")).unwrap();
        fs::write(d.path().join(".orquesta/services.yaml"), yaml).unwrap();
        let r = read(&d.path().canonicalize().unwrap());
        (d, r)
    }

    #[test]
    fn what_operator_gives_cannot_stay_inside_project() {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join(".orquesta")).unwrap();
        fs::write(d.path().join("servidor_pruebas.py"), "").unwrap();
        let root = d.path().canonicalize().unwrap();
        let from = root.join("servidor_pruebas.py");
        let yaml = format!(
            "- name: router\n  image: python:3\n  port: 8000\n  files:\n    - {{ from: {}, to: /srv/s.py }}\n",
            from.display()
        );
        fs::write(root.join(".orquesta/services.yaml"), &yaml).unwrap();
        let e = read(&root).unwrap_err();
        assert!(
            e.message(orquesta_core::Locale::En)
                .contains("what the operator gives the agent cannot be where the agent writes"),
            "{e}"
        );
        assert!(
            e.to_string().contains("router") && e.to_string().contains(&from.display().to_string()),
            "the error names the service and the path: {e}"
        );

        // An outside link that points inside is not valid either.
        let outside = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(&from, outside.path().join("enlace.py")).unwrap();
        fs::write(
            root.join(".orquesta/services.yaml"),
            yaml.replace(
                &from.display().to_string(),
                &outside.path().join("enlace.py").display().to_string(),
            ),
        )
        .unwrap();
        assert!(
            read(&root)
                .unwrap_err()
                .message(orquesta_core::Locale::En)
                .contains("where the agent writes")
        );

        // Outside is fine.
        fs::write(outside.path().join("s.py"), "").unwrap();
        fs::write(
            root.join(".orquesta/services.yaml"),
            yaml.replace(
                &from.display().to_string(),
                &outside.path().join("s.py").display().to_string(),
            ),
        )
        .unwrap();
        assert_eq!(read(&root).unwrap().len(), 1);
    }

    #[test]
    fn from_relative_or_missing_is_rejected() {
        let (_d, r) = with(
            "- name: a\n  image: x\n  port: 1\n  files:\n    - { from: datos/s.py, to: /srv/s.py }\n",
        );
        let e = r.unwrap_err();
        assert!(
            e.message(orquesta_core::Locale::En).contains("datos/s.py")
                && e.message(orquesta_core::Locale::En).contains("absolute"),
            "{e}"
        );
        let (_d, r) = with(
            "- name: a\n  image: x\n  port: 1\n  files:\n    - { from: /no/such/s.py, to: /srv/s.py }\n",
        );
        assert!(r.unwrap_err().to_string().contains("/no/such/s.py"));
    }

    #[test]
    fn unique_names_with_lowercase_letters_digits_and_hyphens() {
        let (d, r) = with("- { name: db, image: x, port: 1 }\n- { name: db, image: y, port: 2 }\n");
        let e = r.unwrap_err();
        assert!(
            e.message(orquesta_core::Locale::En).contains("db")
                && e.message(orquesta_core::Locale::En).contains("repeated"),
            "{e}"
        );
        let path = d
            .path()
            .canonicalize()
            .unwrap()
            .join(".orquesta/services.yaml");
        assert!(
            e.to_string().contains(&path.display().to_string()),
            "the error names the file: {e}"
        );
        let (_d, r) = with("- { name: My_DB, image: x, port: 1 }\n");
        assert!(r.unwrap_err().to_string().contains("My_DB"));
    }

    #[test]
    fn malformed_yaml_names_path() {
        let (d, r) = with("no: [\n");
        let e = r.unwrap_err();
        let path = d
            .path()
            .canonicalize()
            .unwrap()
            .join(".orquesta/services.yaml");
        assert!(
            e.message(orquesta_core::Locale::En).contains("malformed")
                && e.to_string().contains(&path.display().to_string()),
            "{e}"
        );
    }

    #[test]
    fn environment_carries_names_not_values() {
        // `-e K=V` would put the secret on docker's command line.
        let (_d, r) = with("- { name: db, image: x, port: 1, environment: [\"KEY=secret\"] }\n");
        let e = r.unwrap_err();
        assert!(
            e.to_string().contains("db") && !e.to_string().contains("secret"),
            "{e}"
        );
    }

    #[test]
    fn from_text_reads_same_as_read() {
        let yaml = "- name: router\n  image: python:3\n  command: python3 /srv/servidor_pruebas.py\n  port: 8000\n  environment: [ROUTER_KEY]\n  files: [{ from: /home/vos/inerxia/servidor_pruebas.py, to: /srv/servidor_pruebas.py }]\n  restore: cp /srv/limpio.backup /srv/estado\n";
        let services = from_text(yaml).unwrap();
        assert_eq!(services.len(), 1);
        assert_eq!(services[0].name, "router");
        assert_eq!(services[0].port, 8000);
    }

    #[test]
    fn from_text_rejects_relative_paths() {
        let e = from_text(
            "- { name: a, image: x, port: 1, files: [{ from: datos/s.py, to: /srv/s.py }] }\n",
        )
        .unwrap_err();
        assert!(
            e.message(orquesta_core::Locale::En).contains("datos/s.py")
                && e.message(orquesta_core::Locale::En).contains("absolute"),
            "{e}"
        );
    }

    #[test]
    fn from_text_and_read_match_real_file() {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join(".orquesta")).unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("s.py"), "").unwrap();
        let from = outside.path().canonicalize().unwrap().join("s.py");
        let yaml = format!(
            "- name: router\n  image: python:3\n  port: 8000\n  files:\n    - {{ from: {}, to: /srv/s.py }}\n",
            from.display()
        );
        fs::write(d.path().join(".orquesta/services.yaml"), &yaml).unwrap();
        let root = d.path().canonicalize().unwrap();
        assert_eq!(from_text(&yaml).unwrap(), read(&root).unwrap());
    }

    #[test]
    fn a_service_runs_a_container_or_points_at_a_host_port_never_both() {
        let ok = from_text(
            "- {name: app, host_port: 3000}\n- {name: db, image: postgres, port: 5432}\n",
        )
        .unwrap();
        assert_eq!(ok[0].host_port, Some(3000));
        assert_eq!(ok[1].host_port, None);
        let message = |text: &str| from_text(text).unwrap_err().to_string();
        for bad in [
            "- {name: app, host_port: 3000, image: x}",
            "- {name: app, host_port: 3000, command: x}",
            "- {name: app, host_port: 0}",
            "- {name: app}",
            "- {name: app, image: x}",
        ] {
            assert!(
                message(bad).contains("`image` and `port`, or only a `host_port`"),
                "{bad}"
            );
        }
    }

    #[test]
    fn fingerprint_changes_if_declaration_changes() {
        let base = Service {
            name: "router".into(),
            image: "python:3".into(),
            host_port: None,
            command: Some("python3 /srv/s.py".into()),
            port: 8000,
            environment: vec![],
            files: vec![],
            restore: None,
        };
        let mut other = base.clone();
        other.command = Some("python3 /srv/other.py".into());
        assert_ne!(fingerprint(&base), fingerprint(&other));
        assert_eq!(fingerprint(&base), fingerprint(&base));
    }
}
