//! Configuration and utilities: credentials, roles, templates, UI and gates.

use super::port;
use crate::cli::{
    Init, InitWhat, Providers, ProvidersAction, Roles, RolesAction, RolesImport, ServerArgs, Shape,
    Templates, TemplatesAction, Ui, Verdict,
};
use crate::error::{Error, Output, R};
use crate::say::config::{Catalog, Providers as Say, Tools};
use orquesta_core::Locale;
use orquesta_core::{Discard, Discardable};
use orquesta_domain::harness::Harness;
use orquesta_domain::{template, verdict};
use orquesta_engine::job;
use orquesta_env::connection::{self, Login};
use orquesta_env::{credentials, harness, init, roles, templates};
use orquesta_http::{ui, ui_workspace};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

/// Claude agent descriptions are usually paragraphs: the list shows the first sentence.
fn summary(d: &str) -> String {
    let sentence = d.split(". ").next().unwrap_or(d);
    if sentence.chars().count() > 90 {
        format!("{}…", sentence.chars().take(89).collect::<String>())
    } else {
        sentence.to_string()
    }
}

pub fn providers(a: Providers, language: Locale) -> R<Output> {
    let Some(action) = a.action else {
        for harness in harness::all() {
            for credential in harness::declared_credentials(harness) {
                match credential.state {
                    Ok(Some(origin)) => println!(
                        "{}",
                        Say::Present {
                            name: credential.name,
                            origin: &origin.to_string()
                        }
                        .text(language)
                    ),
                    Ok(None) => println!(
                        "{}",
                        Say::Missing {
                            name: credential.name,
                            fix: credential.fix
                        }
                        .text(language)
                    ),
                    Err(e) => println!(
                        "{}",
                        Say::Failed {
                            name: credential.name,
                            reason: &e.message(language)
                        }
                        .text(language)
                    ),
                }
            }
        }
        return Ok(Output::ok());
    };
    match action {
        ProvidersAction::Connect { harness, provider } => {
            connect(harness.parse::<Harness>()?, provider.as_deref(), language)?
        }
        ProvidersAction::Disconnect { harness } => {
            connection::disconnect(harness.parse::<Harness>()?)?;
            println!("{}", Say::Disconnected { harness: &harness }.text(language));
        }
        ProvidersAction::Test { harness } => {
            let a = harness.parse::<Harness>()?;
            if let Err(reason) = connection::probe(a)? {
                return Err(orquesta_env::Error::TestFailed { harness, reason }.into());
            }
            println!("{}", Say::Responds { harness: &harness }.text(language));
        }
        ProvidersAction::Import { harness } => {
            match connection::import(harness.parse::<Harness>()?)? {
                Some(r) => println!(
                    "{}",
                    Say::Imported {
                        path: &r.display().to_string()
                    }
                    .text(language)
                ),
                None => println!(
                    "{}",
                    Say::NoOldCredential { harness: &harness }.text(language)
                ),
            }
        }
    }
    Ok(Output::ok())
}

fn connect(a: Harness, provider: Option<&str>, language: Locale) -> R<()> {
    let name = a.name().to_string();
    let failure = |reason: String| orquesta_env::Error::LoginFailed {
        harness: name.clone(),
        reason,
    };
    match harness::login(a)? {
        Login::ApiKey { providers, path } => {
            let p = provider.unwrap_or_default();
            if !providers.contains(&p) {
                return Err(orquesta_env::Error::UnknownProvider {
                    harness: name,
                    provider: p.to_string(),
                    options: format!("--provider {}", providers.join(" | ")),
                }
                .into());
            }
            let key = credentials::read_no_echo(&Say::PasteKey { provider: p }.text(language))?;
            connection::save_key(&path, p, &key)?;
        }
        Login::Oauth(o) => {
            let c = connection::command(a, &o)?;
            let mut x = connection::Connection::start_login(
                c,
                o.token,
                Some(connection::container_name(a)),
            )?;
            match x.wait_change(std::time::Duration::from_secs(120)) {
                connection::State::Waiting { link } => {
                    println!("{}", Say::OpenLink { link: &link }.text(language));
                    eprint!("{}", Say::Code.text(language));
                    let mut code = String::new();
                    std::io::stdin()
                        .read_line(&mut code)
                        .map_err(|e| failure(e.to_string()))?;
                    x.code(&code)?;
                }
                connection::State::Starting => {
                    x.cancel();
                    return Err(failure(Say::NoLink.text(language)).into());
                }
                _ => {}
            }
            if let connection::State::Failure { reason } =
                x.wait_end(std::time::Duration::from_secs(180))
            {
                return Err(failure(reason).into());
            }
        }
    }
    println!("{}", Say::Connected { harness: &name }.text(language));
    Ok(())
}

pub fn roles(root: &Path, a: Roles, language: Locale) -> R<Output> {
    match a.action {
        None => {
            let catalog = roles::catalog(root)?;
            for r in catalog.entries() {
                match r {
                    Ok(r) => println!(
                        "{:<24} {}  ({})",
                        r.name,
                        summary(&r.description),
                        r.reason.as_ref().map_or_else(
                            || Catalog::NoReason.text(language),
                            |m| Catalog::Reason { text: m }.text(language)
                        )
                    ),
                    Err(e) => eprintln!("error: {}", e.message(language)),
                }
            }
        }
        Some(RolesAction::Available) => {
            for r in roles::available(root)? {
                println!(
                    "{:<24} {}  ({})",
                    r.name,
                    summary(&r.description),
                    r.path.display()
                );
            }
        }
        Some(RolesAction::Import(a)) => return import_role(root, a, language),
    }
    Ok(Output::ok())
}

fn import_role(root: &Path, a: RolesImport, language: Locale) -> R<Output> {
    let (target, ignored) = roles::import(root, &a.name, a.project, &a.reason)?;
    println!(
        "{}",
        Catalog::RoleImported {
            name: &a.name,
            target: &target.display().to_string()
        }
        .text(language)
    );
    if !ignored.is_empty() {
        eprintln!(
            "{}",
            Catalog::IgnoredFields {
                list: &ignored.join(", ")
            }
            .text(language)
        );
    }
    Ok(Output::ok())
}

pub fn templates(root: &Path, a: Templates, language: Locale) -> R<Output> {
    match a.action {
        None => {
            let all = templates::catalog(root)?;
            for r in &all {
                if let Err(e) = r {
                    eprintln!("error: {}", e.message(language));
                }
            }
            for p in templates::offered(root)? {
                let state = if p.confirmed {
                    Catalog::Confirmed
                } else {
                    Catalog::Unconfirmed
                }
                .text(language);
                println!(
                    "{:<24} {:<14} {:<9} {state}",
                    p.name,
                    p.phase.as_deref().unwrap_or("-"),
                    match p.place {
                        orquesta_domain::templates::Place::Project =>
                            Catalog::PlaceProject.text(language),
                        orquesta_domain::templates::Place::Global => "global".into(),
                    }
                );
            }
        }
        Some(TemplatesAction::Extract(x)) => return extract(root, x, language),
        Some(TemplatesAction::Confirm(x)) => {
            let path = templates::confirm(root, &x.name, x.project)?;
            println!(
                "{}",
                Catalog::TemplateConfirmed {
                    name: &x.name,
                    path: &path.display().to_string()
                }
                .text(language)
            );
        }
    }
    Ok(Output::ok())
}

fn extract(root: &Path, x: crate::cli::Extract, language: Locale) -> R<Output> {
    // From the file, or from the structure that a person approved in a job.
    let file = match (x.file, x.job, x.step) {
        (Some(file), None, None) => PathBuf::from(file),
        (None, Some(id), Some(step)) => {
            job::queries::approved_structure(root, &job::verify_id(&id)?, &step)?
        }
        _ => unreachable!("clap validates the `origin` group of `templates extract`"),
    };
    let target = templates::extract(root, &file, &x.name, x.project)?;
    println!(
        "{}",
        Catalog::TemplateExtracted {
            name: &x.name,
            path: &target.display().to_string()
        }
        .text(language)
    );
    Ok(Output::ok())
}

pub fn ui(root: &Path, a: Ui, language: Locale) -> R<Output> {
    if a.show_token {
        let token = ui_workspace::installation_token()?;
        println!("{token}");
        return Ok(Output::ok());
    }
    let listen = match (a.listen, a.port) {
        (Some(e), _) => e,
        (None, Some(p)) => {
            let p = port(Some(p))?.unwrap_or_else(ui::default_port);
            format!("127.0.0.1:{p}")
        }
        (None, None) => format!("127.0.0.1:{}", ui::default_port()),
    };
    // With `--workspace`, that one; without it, the one in the current folder if it has a manifest.
    // Without either, the server starts with the workspaces that were already open.
    let workspace = a.workspace.as_deref().map(Path::new).or_else(|| {
        orquesta_core::paths::Project::new(root)
            .workspace()
            .is_file()
            .then_some(root)
    });
    ui_workspace::serve(
        workspace,
        &listen,
        if a.no_open {
            ui_workspace::Entry::Print
        } else {
            ui_workspace::Entry::Open
        },
        a.read_only,
        a.require_token,
        language,
    )?;
    Ok(Output::ok())
}

pub fn server(a: ServerArgs, language: Locale) -> R<Output> {
    if a.background {
        if let Some(s) = crate::client::live_socket() {
            println!(
                "{}",
                Tools::ServerRunning {
                    socket: &s.display().to_string()
                }
                .text(language)
            );
        } else {
            crate::client::start_in_background(language)?;
        }
        return Ok(Output::ok());
    }
    if let Some(e) = a.listen {
        ui_workspace::serve(
            None,
            &e,
            ui_workspace::Entry::Nothing,
            false,
            false,
            language,
        )?;
        return Ok(Output::ok());
    }
    // Without `--listen`, the usual port; if it is busy, a free one: the URL is left in
    // `server.json` and `orquesta ui` reports it.
    let default_listen = format!("127.0.0.1:{}", ui::default_port());
    match ui_workspace::serve(
        None,
        &default_listen,
        ui_workspace::Entry::Nothing,
        false,
        false,
        language,
    ) {
        Err(orquesta_http::error::Error::Server(orquesta_http::error::server::Error::Listen {
            source,
            ..
        })) if source.kind() == std::io::ErrorKind::AddrInUse => {
            ui_workspace::serve(
                None,
                "127.0.0.1:0",
                ui_workspace::Entry::Nothing,
                false,
                false,
                language,
            )?;
        }
        other => other?,
    }
    Ok(Output::ok())
}

/// Both gates run outside the sandbox when an operator agent launches them (`init::EXEMPT`), so what
/// they read, and the verdict file they consume, must stay inside the current folder and never pass
/// through a symlink that the agent may have planted.
fn in_cwd(path: &str) -> R<(PathBuf, PathBuf)> {
    let base = Path::new(".").canonicalize().map_err(|source| {
        Error::from(orquesta_core::Error::Io {
            path: PathBuf::from("."),
            source,
        })
    })?;
    let p = Path::new(path);
    // An absolute path outside the folder stays absolute and the read rejects it (`LeavesBase`).
    let rel = p
        .strip_prefix(&base)
        .discard(Discard::NotTheShape)
        .unwrap_or(p)
        .to_path_buf();
    Ok((base, rel))
}

pub fn verdict(a: Verdict, language: Locale) -> R<Output> {
    use orquesta_core::file::agent;
    let original = in_cwd(&a.path)
        .discard(Discard::SafeSide)
        .and_then(|(base, rel)| {
            let text = agent::read_text(&base, &rel, agent::CAP).for_view()?;
            Some((base, rel, text))
        });
    // It is consumed: a judge that in the next round (or in another run) does not write its file
    // cannot inherit the previous verdict. It is left as `.leido` for review.
    if let Some((base, rel, text)) = &original {
        let mut read = rel.clone().into_os_string();
        read.push(".leido");
        // ignored: the verdict was already consumed in memory; the `.leido` is only for review.
        agent::write_text(base, &read, text, true)
            .and_then(|_| agent::delete_file(base, rel))
            .ignore(Discard::Accessory);
    }
    let (code, text) = verdict::evaluate(original.as_ref().map(|(_, _, t)| t.as_str()), language);
    println!("{text}");
    Ok(Output::with_code(code))
}

fn read_in_cwd(path: &str, what: crate::error::Readable) -> R<String> {
    use orquesta_core::file::agent;
    let (base, rel) = in_cwd(path)?;
    agent::read_text(&base, &rel, agent::CAP)
        .require()
        .map_err(|e| Error::Read {
            what,
            path: path.to_string(),
            source: orquesta_core::Error::SourceIo { source: e.in_io() },
        })
}

pub fn shape(a: Shape, language: Locale) -> R<Output> {
    match template::verify_shape(
        &read_in_cwd(&a.template, crate::error::Readable::Template)?,
        &read_in_cwd(&a.deliverable, crate::error::Readable::Deliverable)?,
    ) {
        Ok(()) => {
            println!(
                "{}",
                Tools::ShapeOk {
                    deliverable: &a.deliverable,
                    template: &a.template
                }
                .text(language)
            );
            Ok(Output::ok())
        }
        Err(errors) => {
            eprintln!(
                "{}",
                Tools::ShapeWrong {
                    deliverable: &a.deliverable
                }
                .text(language)
            );
            for err in errors {
                eprintln!("  - {}", err.message(language));
            }
            Ok(Output::with_code(crate::error::exit::REJECTED))
        }
    }
}

pub fn init(a: Init, language: Locale) -> R<Output> {
    match a.what {
        InitWhat::Claude { project, write } => init_claude(&project, write, language),
    }
}

fn init_claude(project: &str, write: Option<String>, language: Locale) -> R<Output> {
    let project = init::real(Path::new(project))?;
    let protected = [credentials::dir()?, credentials::store()?]
        .iter()
        .map(|p| init::real(p))
        .collect::<Result<Vec<_>, _>>()?;
    let binary = std::env::current_exe().map_err(|source| Error::Binary { source })?;
    let binary = init::real(&binary)?;
    let text = format!("{:#}\n", init::configuration(&project, &protected, &binary));
    match write {
        Some(target) => {
            init::allowed_target(&project, Path::new(&target))?;
            orquesta_core::file::write_atomic(Path::new(&target), &text).map_err(|e| {
                Error::Write {
                    target: target.clone(),
                    source: e.in_io(),
                }
            })?;
            println!("{}", Tools::InitWritten { target: &target }.text(language));
        }
        None => print!("{text}"),
    }
    eprintln!("{}", Tools::InitNote.text(language));
    // The permission rules deny Edit on the binary, but the operating system guarantees that the user
    // cannot write it: owned by root, like its directory.
    let under_root = |p: &Path| {
        std::fs::metadata(p)
            .discard(Discard::SafeSide)
            .is_some_and(|m| m.uid() == 0)
    };
    if !under_root(&binary) || !binary.parent().is_some_and(under_root) {
        eprintln!(
            "{}",
            Tools::InitNotRoot {
                binary: &binary.display().to_string()
            }
            .text(language)
        );
    }
    Ok(Output::ok())
}
