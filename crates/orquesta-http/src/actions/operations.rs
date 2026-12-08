use super::action::Action;
use super::conversion::{Execution, prepare};
use super::types::{LinkRequest, OriginRequest};
use crate::error::Error;
use crate::error::R;
use crate::server::Server;
use orquesta_core::{Discard, Discardable, Locale, Text};
use orquesta_engine::cases;
use orquesta_engine::job;
use orquesta_env::harness::{progress, touches};
use orquesta_owner::operation::{Description, Operation, OperationKind, State};
use std::path::{Path, PathBuf};
use std::sync::Arc;

mod control;

pub(crate) use control::apply_control;

/// What the engine's registry needs to know about an action, without knowing the wire format.
impl From<&Action> for Description {
    fn from(a: &Action) -> Self {
        Description {
            name: a.name(),
            title: a.title(),
            from_project: a.is_of_project(),
            run: matches!(a, Action::RunJob(_) | Action::Resume(_)),
            exclusive: !matches!(a, Action::Decide(_)),
        }
    }
}

/// The last thing the operation wrote, read from the most recent log. It is cheap: the UI already
/// polls the workspace every few seconds, and this keeps a long proposal from looking like a black box.
pub(crate) fn running_progress(o: &Operation, locale: Locale) -> Option<String> {
    progress_parts(o, locale).map(|(text, _)| text)
}

/// Changes with what the agent does, not with the seconds that pass: one line per tool, not per second.
pub(crate) fn progress_key(o: &Operation) -> Option<String> {
    progress_parts(o, Locale::En).map(|(_, key)| key)
}

fn progress_parts(o: &Operation, locale: Locale) -> Option<(String, String)> {
    if !o.state.in_progress() {
        return None;
    }
    let Some(job) = o.job.as_ref() else {
        return o.kind.is_of_project().then(|| {
            let text = o.message.get(locale).to_string();
            (text.clone(), text)
        });
    };
    let last = job::queries::latest_log(&o.root, job)?;
    let Some((step, text, modified)) = last else {
        let text: String = locale
            .pick("preparing the step…", "preparando el paso…")
            .into();
        return Some((text, "preparing".into()));
    };
    let harness = job::queries::log_harness(&text);
    let pr = progress(harness, &text);
    let tq = touches(harness, &text, &o.root);
    let ago = orquesta_core::now()
        .duration_since(modified)
        .map(|d| d.as_secs())
        .discard(Discard::View)
        .unwrap_or(0);
    let touched = tq
        .files
        .last()
        .map(|a| format!(" · {} {a}", locale.pick("touched", "tocó")))
        .or_else(|| {
            tq.commands
                .last()
                .map(|c| format!(" · {} `{c}`", locale.pick("ran", "corrió")))
        })
        .unwrap_or_default();
    let key = format!("{step}|{}|{touched}", pr.tools);
    let text = locale.pick(
        format!(
            "{step} · {} events · {} tools · {ago}s{touched}",
            pr.events, pr.tools
        ),
        format!(
            "{step} · {} eventos · {} herramientas · {ago}s{touched}",
            pr.events, pr.tools
        ),
    );
    Some((text, key))
}

pub(crate) fn launch_json(server: &Arc<Server>, body: &[u8]) -> R<String> {
    #[derive(serde::Deserialize)]
    struct ActionRequest {
        #[serde(rename = "action", default)]
        _action: Option<String>,
    }
    // First only the type of `action` is checked: this way a value that is not text keeps the
    // historical "cuerpo mal formado" error and the struct name in the error, before the variant is looked at.
    serde_json::from_slice::<ActionRequest>(body)
        .map_err(|source| crate::error::actions::Error::MalformedRequest { source })?;
    let (body, confirm_shared_tree) = without_confirmation(body)?;
    let s: Action = serde_json::from_slice(&body).map_err(|source| {
        if let Some(action) = super::unknown_variant(&source) {
            return crate::error::Error::from(crate::error::actions::Error::UnknownAction {
                action,
            });
        }
        crate::error::Error::from(crate::error::actions::Error::MalformedRequest { source })
    })?;
    launch_confirming(server, s, confirm_shared_tree)
}

/// `confirm_shared_tree: true` says the person saw that other jobs hold the tree and launches anyway
/// (A.5). It belongs to the launch, not to any action: it is taken out before reading the action.
/// Without it the body stays as it came, so the errors keep their line and column.
/// Why it parses to a `Value` and back: the key is a sibling of the action's own fields (which are
/// `deny_unknown_fields`), so it has to leave the object before `Action` reads it; the re-serialized
/// body is only used when the key was there.
fn without_confirmation(body: &[u8]) -> R<(Vec<u8>, bool)> {
    const KEY: &str = "confirm_shared_tree";
    let mut value: serde_json::Value = serde_json::from_slice(body)
        .map_err(|source| crate::error::actions::Error::MalformedRequest { source })?;
    let Some(flag) = value.as_object_mut().and_then(|o| o.remove(KEY)) else {
        return Ok((body.to_vec(), false));
    };
    let body = serde_json::to_vec(&value)
        .map_err(|source| crate::error::actions::Error::MalformedRequest { source })?;
    Ok((body, flag == serde_json::Value::Bool(true)))
}

/// [`launch_confirming`] for whoever already decided: resuming an operation continues what was
/// launched, and the tests of other rules.
pub(crate) fn launch(server: &Arc<Server>, s: Action) -> R<String> {
    launch_confirming(server, s, true)
}

/// Validates, takes the project's lock and launches. Returns the operation's id; the UI polls.
/// A writer over a tree that other jobs hold is not blocked silently: without `confirm_shared_tree`
/// it is a 409 that names them, and the UI and the CLI ask before sending it again.
pub(crate) fn launch_confirming(
    server: &Arc<Server>,
    s: Action,
    confirm_shared_tree: bool,
) -> R<String> {
    let root = root_of(s.project())?;
    let name = orquesta_env::project::name(&root);
    // First the fields, then the origins, and only then the reading of `@archivo`: this way a missing
    // field still beats an invalid origin, as before.
    // `link` without origins first validates that the job exists, as the CLI always did: the
    // "missing which job it starts from" error is for a job that does exist.
    if let Action::Link(LinkRequest {
        job: Some(t),
        part_of,
        ..
    }) = &s
        && part_of.is_empty()
    {
        let id = super::validation::parse_job_id(t)?;
        orquesta_engine::job::load(&root, &id).map_err(crate::error::Error::from)?;
    }
    let execution: Execution = prepare(&s)?;
    let origins = match s.origins() {
        Some(requests) => resolve_origins(&root, requests)?,
        None => Vec::new(),
    };
    confirm_and_admit(&root, &s)?;
    if !confirm_shared_tree && s.writes_tree() {
        let me = s.job().map(super::validation::parse_job_id).transpose()?;
        let holders = orquesta_engine::changes::tree_holders(&root, me.as_ref());
        if !holders.is_empty() {
            let jobs = holders
                .iter()
                .map(|j| format!("`{j}`"))
                .collect::<Vec<_>>()
                .join(", ");
            return Err(crate::error::actions::Error::SharedTree { jobs }.into());
        }
    }

    let job = s
        .operation_job()
        .map(|t| super::validation::parse_job_id(&t))
        .transpose()?;
    let cleanup_job = s.job().map(super::validation::parse_job_id).transpose()?;
    let operation = Operation {
        id: server.ops.new_id(),
        root,
        project: s.project().to_string(),
        project_name: name,
        kind: OperationKind::Action(Description::from(&s)),
        job,
        state: State::running(false, false, None),
        message: Text::new("in progress", "en curso"),
        error: None,
        detail: Default::default(),
        start: orquesta_core::now_unix(),
    };
    Ok(server.ops.launch(
        operation,
        cleanup_job,
        Box::new(move |environment, registry| execution(environment, registry, &origins)),
    )?)
}

/// The folder of project `id` (the stable one from `.orquesta/project.yaml`). It is the only place
/// where the API goes from an id to a folder, and it does not depend on where it is requested from
/// (E2): neither on the server's folder nor on a "current" workspace.
pub(crate) fn root_of(id: &str) -> R<PathBuf> {
    orquesta_env::project::path_of(id).ok_or_else(|| {
        crate::error::operations::Error::ProjectNotFound {
            project: id.to_string(),
        }
        .into()
    })
}

/// The checks before launching: the pending model confirmation and, if the action is on a job, that
/// the job's state admits it.
fn confirm_and_admit(root: &Path, s: &Action) -> R<()> {
    // The same rule the case applies when running; here it only anticipates the rejection, so the UI
    // gets it in the response and not as a failed operation.
    if let Some((job, confirm_models)) = s.model_confirmation() {
        cases::Approve {
            job: orquesta_engine::job::verify_id(job).map_err(Error::from)?,
            seen: false,
            confirm_models,
        }
        .validate(root)
        .map_err(Error::from)?;
    }
    if !matches!(s, Action::NewJob(_)) && !s.is_of_project() {
        let job = s.job().ok_or(crate::error::actions::Error::MissingJob)?;
        let job = super::validation::parse_job_id(job)?;
        // The stage is validated by the case, the same for the UI and the CLI: that the action shows
        // as pending is what the UI offers, not a rule of the job (12b-6).
        orquesta_views::pending::admits_kind(root, &job, &s.verb()).map_err(Error::from)?;
    }
    Ok(())
}

/// Each origin names a project by its stable id; its folder is resolved the same way as the one of
/// the project that launches, and `cases::resolve_origins` checks that the job exists before launching.
pub(crate) fn resolve_origins(
    root: &Path,
    requests: &[OriginRequest],
) -> R<Vec<orquesta_domain::links::Origin>> {
    let mut values = Vec::new();
    for o in requests {
        let r = root_of(&o.project)?;
        values.push(format!("{}@{}", o.job, r.display()));
    }
    cases::resolve_origins(root, &values).map_err(Error::from)
}
