use crate::actions;
use crate::dto;
use crate::error::Error;
use crate::server::Server;
use orquesta_engine::cases;
use orquesta_engine::{job, preparation};
use orquesta_presentation::view;
use std::sync::Arc;

use super::projects::project;
use super::{Answer, Request, answer, body};
use orquesta_core::{Discard, Discardable, Text};

/// The id of a job at the UI's edge: the same rule as the engine, with the same error.
fn edge_id(job: &str) -> Result<orquesta_engine::JobId, Answer> {
    orquesta_engine::job::verify_id(job).map_err(|e| Answer::from(Error::from(e)))
}

pub(super) fn action(server: &Arc<Server>, p: &Request) -> Answer {
    match actions::launch_json(server, &p.body) {
        Ok(id) => Answer::json_status(202, view::OperationCreated { operation: id }),
        Err(e) => Answer::from(e),
    }
}

/// The bounded plan edit: only models of agent steps, only in proposal and without a project action
/// in progress. It is not a free YAML editor.
pub(super) fn edit_models(server: &Arc<Server>, p: &Request, pid: &str, job: &str) -> Answer {
    answer(|| {
        let body: dto::EditModels = body(&p.body, crate::error::actions::Body::Changes)?;
        let models = body
            .models
            .ok_or(crate::error::actions::Error::MissingModels)?;
        let root = project(pid)?;
        with_free_project(server, pid, Some(job), busy_simple(), |guard| {
            cases::EditModels {
                job: edge_id(job)?,
                models,
            }
            .execute(&guard.environment(&root))
            .map_err(Error::from)?;
            Ok(Answer::json(view::Ok { ok: true }))
        })
    })
}

/// The research map as the person left it, while it waits for approval or after it with nothing running,
/// and only what `read_map` accepts. It is not a free text editor.
pub(super) fn edit_map(server: &Arc<Server>, p: &Request, pid: &str, job: &str) -> Answer {
    answer(|| {
        let body: dto::EditMap = body(&p.body, crate::error::actions::Body::Changes)?;
        let confirm_models = body.confirm_models;
        let map = body.map.ok_or(crate::error::actions::Error::MissingMap)?;
        let root = project(pid)?;
        with_free_project(server, pid, Some(job), busy_simple(), |guard| {
            let edited = cases::EditMap {
                job: edge_id(job)?,
                map,
                confirm_models,
                expected: body.expected,
            }
            .execute(&guard.environment(&root))
            .map_err(Error::from)?;
            Ok(Answer::json(match edited {
                orquesta_engine::job::Edited::Saved => view::MapEdited {
                    saved: true,
                    confirm: Vec::new(),
                },
                orquesta_engine::job::Edited::NeedsConfirmation(confirm) => view::MapEdited {
                    saved: false,
                    confirm,
                },
            }))
        })
    })
}

/// Bounded edit of the plan's dependencies. Only in proposal, only for a DAG and without a project
/// action in progress.
pub(super) fn edit_dependencies(server: &Arc<Server>, p: &Request, pid: &str, job: &str) -> Answer {
    answer(|| {
        let body: dto::EditDependencies = body(&p.body, crate::error::actions::Body::Changes)?;
        let changes = body
            .dependencies
            .ok_or(crate::error::actions::Error::MissingDependencies)?;
        let root = project(pid)?;
        with_free_project(server, pid, Some(job), busy_simple(), |guard| {
            cases::EditDependencies {
                job: edge_id(job)?,
                dependencies: changes,
            }
            .execute(&guard.environment(&root))
            .map_err(Error::from)?;
            Ok(Answer::json(view::Ok { ok: true }))
        })
    })
}

/// Archiving belongs to the workspace: it removes the project from its manifest, which names it by
/// its local id.
pub(super) fn archive_project(server: &Arc<Server>, wid: &str, pid: &str) -> Answer {
    answer(|| {
        let ws = super::workspace::root_of(wid)?;
        let root = project(pid)?;
        let manifest = orquesta_engine::workspace::read(&ws).map_err(|e| {
            crate::error::views::Error::EngineView {
                source: Box::new(e.into()),
            }
        })?;
        let alias = orquesta_engine::workspace::declared_in(&ws, &manifest, &root)
            .map(|p| p.id.clone())
            .ok_or_else(|| crate::error::operations::Error::ProjectNotFound {
                project: pid.to_string(),
            })?;
        with_free_project(server, pid, None, busy_simple(), |guard| {
            cases::ArchiveProject { project: alias }
                .execute(&guard.environment(&ws))
                .map_err(Error::from)?;
            Ok(Answer::json(view::Ok { ok: true }))
        })
    })
}

pub(super) fn save_preparation(server: &Arc<Server>, p: &Request, pid: &str) -> Answer {
    answer(|| {
        let root = project(pid)?;
        let g: preparation::Save = serde_json::from_slice(&p.body)
            .map_err(|source| crate::error::actions::Error::MalformedPreparation { source })?;
        // It does not occupy the project on purpose: the preparation is saved even while an action runs
        // (test `saving_preparation_still_allowed_with_project_in_progress`). Against another writer, the
        // engine's lock (`preparation::ProjectSection`) protects it; an agent that reads it sees the old or
        // the new version, never a half-written one. The origin is the UI's.
        let environment = server.ops.loose_environment(&root);
        cases::SavePreparation { save: g }
            .execute(&environment)
            .map_err(Error::from)?;
        Ok(Answer::json(view::Ok { ok: true }))
    })
}

/// Accepts the on-disk version of the `Dockerfile` and of `services.yaml`. The UI offers it after
/// showing them (`unaccepted` in the preparation view).
pub(super) fn accept_preparation(server: &Arc<Server>, pid: &str) -> Answer {
    answer(|| {
        let root = project(pid)?;
        let environment = server.ops.loose_environment(&root);
        cases::AcceptPreparation
            .execute(&environment)
            .map_err(Error::from)?;
        Ok(Answer::json(view::Ok { ok: true }))
    })
}

pub(super) fn create_project(server: &Arc<Server>, p: &Request, wid: &str) -> Answer {
    answer(|| {
        let ws = super::workspace::root_of(wid)?;
        let body: dto::CreateProject = body(&p.body, crate::error::actions::Body::Project)?;
        let Some(name) = body.name.as_deref().filter(|s| !s.trim().is_empty()) else {
            return Err(crate::error::actions::Error::ProjectNeedsName.into());
        };
        let path = body
            .path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        // Remotely, creating a folder has the same limit as listing them: the allowed roots.
        if server.require_token
            && let Some(r) = path
        {
            let target = orquesta_engine::workspace::resolve(&ws, r)
                .map_err(|e| Error::from(orquesta_engine::Error::from(e)))?;
            within_roots(server, &target.display().to_string(), &target)?;
        }
        // Creating a project does not occupy any existing one: the engine protects the manifest with its
        // lock. The operation is still named as the UI's.
        let environment = server.ops.loose_environment(&ws);
        let id = cases::CreateProject {
            name: name.to_string(),
            path: path.map(str::to_string),
        }
        .execute(&environment)
        .map_err(Error::from)?;
        Ok(Answer::json(view::ProjectCreated { ok: true, id }))
    })
}

/// Creates a git worktree of project `pid` for a module (`orquesta worktree add`, «New worktree»):
/// a project of its own, registered in the open workspaces that declare `pid`.
pub(super) fn create_worktree(server: &Arc<Server>, p: &Request, pid: &str) -> Answer {
    answer(|| {
        let root = project(pid)?;
        let body: dto::CreateWorktree = body(&p.body, crate::error::actions::Body::Project)?;
        let Some(branch) = body.branch.filter(|s| !s.trim().is_empty()) else {
            return Err(crate::error::actions::Error::WorktreeNeedsBranch.into());
        };
        // Remotely, the new folder has the same limit as creating a project: the allowed roots.
        if server.require_token {
            let (_, target) = orquesta_env::git::new_worktree::destination(&root, &branch)
                .map_err(|e| Error::from(orquesta_engine::Error::from(e)))?;
            within_roots(server, &target.display().to_string(), &target)?;
        }
        // Like creating a project, it occupies no project: git and the manifest's lock protect it.
        let environment = server.ops.loose_environment(&root);
        let w = cases::CreateWorktree {
            branch,
            base: body.base,
        }
        .execute(&environment)
        .map_err(Error::from)?;
        Ok(Answer::json(view::WorktreeCreated {
            ok: true,
            id: w.id,
            root: w.root.display().to_string(),
            workspaces: w.workspaces,
        }))
    })
}

/// Replaces the read-only context of project `pid` (the page of its settings). Remotely the paths have
/// the same limit as creating a project: the allowed roots, because what is listed is mounted for agents.
///
/// Why the limit is only remote: on loopback the caller is the person who owns the machine (session
/// cookie) and already reads any path with their own account; the roots limit what a token holder of a
/// server exposed to others can reach (review 8, A6). The check and the engine's own canonicalization
/// (`normalize_context`) are two steps, so a folder swapped for a link in between could slip past the
/// check; the stored path is the canonical one and the mount is read-only, which bounds the damage.
pub(super) fn set_context(server: &Arc<Server>, p: &Request, pid: &str) -> Answer {
    answer(|| {
        let root = project(pid)?;
        let body: dto::ProjectContextBody = body(&p.body, crate::error::actions::Body::Project)?;
        if server.require_token {
            for path in &body.paths {
                within_roots(server, path, std::path::Path::new(path))?;
            }
        }
        let paths =
            orquesta_engine::project_context::set(&root, &body.paths).map_err(Error::from)?;
        Ok(Answer::json(view::ProjectContextSaved { ok: true, paths }))
    })
}

pub(super) fn set_policy(p: &Request, pid: &str) -> Answer {
    answer(|| {
        let root = project(pid)?;
        let body: dto::ModelPolicyBody = body(&p.body, crate::error::actions::Body::Project)?;
        let edit = orquesta_env::models::Edit {
            by_default: body.by_default,
            allowed: body.allowed,
            require_confirmation: body.require_confirmation,
            allow_mixing: body.allow_mixing,
            by_role: body
                .by_role
                .into_iter()
                .map(|(role, r)| {
                    (
                        role,
                        orquesta_domain::models::RoleModel {
                            harness: r.harness,
                            model: r.model.trim().to_string(),
                        },
                    )
                })
                .collect(),
        };
        let policy = orquesta_env::models::write(&root, &edit)
            .map_err(|message| crate::error::actions::Error::PolicyRejected { message })?;
        Ok(Answer::json(policy.to_json()))
    })
}

pub(super) fn create_plan(server: &Arc<Server>, p: &Request, pid: &str) -> Answer {
    answer(|| {
        let root = project(pid)?;
        let body: dto::CreatePlan = body(&p.body, crate::error::actions::Body::Plan)?;
        let id = body
            .id
            .as_deref()
            .ok_or(crate::error::actions::Error::MissingPlanId)?;
        let text = body
            .combination
            .as_deref()
            .ok_or(crate::error::actions::Error::MissingCombination)?;
        let module = body.module.as_deref().filter(|s| !s.trim().is_empty());
        with_free_project(server, pid, Some(id), busy_simple(), |guard| {
            cases::Propose {
                job: edge_id(id)?,
                combination: text.to_string(),
                module: module.map(str::to_string),
            }
            .execute(&guard.environment(&root))
            .map_err(Error::from)?;
            Ok(Answer::json(view::PlanCreated {
                ok: true,
                job: id.to_string(),
            }))
        })
    })
}

pub(super) fn archive_job(server: &Arc<Server>, pid: &str, job: &str) -> Answer {
    answer(|| {
        let root = project(pid)?;
        // One that cannot be read is not "no existe" (8s).
        let exists = match orquesta_engine::JobId::new(job).discard(Discard::NotTheShape) {
            None => false,
            Some(id) => match job::queries::load(&root, &id) {
                Ok(_) => true,
                Err(e) if e.kind() == orquesta_engine::Kind::NotFound => false,
                Err(e) => return Err(crate::error::Error::from(e).into()),
            },
        };
        if !exists {
            return Err(crate::error::operations::Error::JobNotFound {
                id: job.to_string(),
            }
            .into());
        }
        let busy = crate::error::operations::Error::JobBusy.into();
        with_free_project(server, pid, Some(job), busy, |guard| {
            cases::Archive { job: edge_id(job)? }
                .execute(&guard.environment(&root))
                .map_err(Error::from)?;
            Ok(Answer::json(view::Ok { ok: true }))
        })
    })
}

// Why `edit_plan` and `change_module` read the body inside the lease: a project that is taken answers 409
// before a malformed body answers 400, so the caller learns it must wait first (test
// `with_taken_project_409_wins_over_malformed_body`, revision 2).
pub(super) fn edit_plan(server: &Arc<Server>, p: &Request, pid: &str, job: &str) -> Answer {
    answer(|| {
        let root = project(pid)?;
        with_free_project(server, pid, Some(job), busy_simple(), |guard| {
            let body: dto::EditPlan = body(&p.body, crate::error::actions::Body::Plan)?;
            let text = body
                .combination
                .as_deref()
                .ok_or(crate::error::actions::Error::MissingCombination)?;
            cases::EditPlan {
                job: edge_id(job)?,
                combination: text.to_string(),
            }
            .execute(&guard.environment(&root))
            .map_err(Error::from)?;
            Ok(Answer::json(view::Ok { ok: true }))
        })
    })
}

pub(super) fn change_module(server: &Arc<Server>, p: &Request, pid: &str, job: &str) -> Answer {
    answer(|| {
        let root = project(pid)?;
        with_free_project(server, pid, Some(job), busy_simple(), |guard| {
            let body: dto::ChangeModule = body(&p.body, crate::error::actions::Body::Module)?;
            cases::Module {
                job: edge_id(job)?,
                module: body.module.clone(),
            }
            .execute(&guard.environment(&root))
            .map_err(Error::from)?;
            Ok(Answer::json(view::Ok { ok: true }))
        })
    })
}

fn busy_simple() -> Error {
    crate::error::operations::Error::ProjectBusySimple.into()
}

/// The path must be inside the allowed roots: the limit of a server that others can reach.
fn within_roots(server: &Server, shown: &str, path: &std::path::Path) -> Result<(), Answer> {
    if super::files::inside_roots(server, path) {
        Ok(())
    } else {
        Err(crate::error::server::Error::PathOutsideRoots {
            path: shown.to_string(),
        }
        .into())
    }
}

/// Control of an operation in progress. It does not go through the action lock: pause and stop have to
/// work while an action is running.
pub(super) fn control(server: &Arc<Server>, p: &Request, operation: &str) -> Answer {
    // The body is fully validated as text before `action` is converted: this way a malformed `reason`
    // is reported first, and a non-text `action` keeps the usual message.
    #[derive(serde::Deserialize)]
    struct Control {
        #[serde(default)]
        action: Option<String>,
        #[serde(default)]
        reason: Option<String>,
    }
    let body: Control = match body(&p.body, crate::error::actions::Body::Control) {
        Ok(c) => c,
        Err(e) => return Answer::from(e),
    };
    let Some(action) = body.action.as_deref() else {
        return Answer::from(crate::error::actions::Error::MissingControlAction);
    };
    // `Control` has only unit variants and the value is text, so the one way to fail is a label it does
    // not have (no need to read serde's message to know it).
    let Some(control) = serde_json::from_value::<orquesta_owner::operation::Control>(
        serde_json::Value::String(action.to_string()),
    )
    .discard(Discard::NotTheShape) else {
        if !server.ops.exists(operation) {
            return Answer::from(crate::error::Error::from(
                orquesta_owner::operation::Error::OperationNotFound {
                    operation: operation.to_string(),
                },
            ));
        }
        return Answer::from(crate::error::operations::Error::UnknownControl {
            action: action.to_string(),
        });
    };
    let reason = body.reason.as_deref();
    match actions::apply_control(server, operation, control, reason) {
        Ok(c) => Answer::json_status(202, c),
        Err(e) => Answer::from(e),
    }
}

/// Runs a synchronous mutation with the project taken. The operation is registered under the
/// registry's lock and removed when it finishes, also if `f` fails or panics.
pub(super) fn with_free_project<T>(
    server: &Arc<Server>,
    pid: &str,
    job: Option<&str>,
    busy: Error,
    f: impl FnOnce(&orquesta_owner::operation::SyncOperation<'_>) -> Result<T, Answer>,
) -> Result<T, Answer> {
    // Busy is the other possible response: it is answered with the endpoints' simple error.
    let Some(guard) = server
        .ops
        .lease_project(pid, job, Text::new("editing", "editando"))
        .discard(Discard::NotTheShape)
    else {
        return Err(Answer::from(busy));
    };
    f(&guard)
}
