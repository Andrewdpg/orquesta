//! The controls of an operation in progress: pause, stop and resume. The rules and the effects
//! live in the engine's registry; resume launches the action again, which is the only thing on the wire.

use super::launch;
use crate::actions::{Action, RunRequest};
use crate::error::R;
use crate::server::Server;
use orquesta_owner::operation::Control;
use orquesta_presentation::view;
use std::sync::Arc;

/// Control of an operation in progress: it does not take the project's action lock.
pub(crate) fn apply_control(
    server: &Arc<Server>,
    operation: &str,
    control: Control,
    reason: Option<&str>,
) -> R<view::ControlCreated> {
    match control {
        Control::Pause => {
            server.ops.pause(operation, reason)?;
            Ok(view::ControlCreated {
                operation: operation.to_string(),
                state: "pausando".into(),
            })
        }
        Control::Stop => {
            server.ops.stop(operation, reason)?;
            Ok(view::ControlCreated {
                operation: operation.to_string(),
                state: "deteniendo".into(),
            })
        }
        Control::Resume => {
            let o = server.ops.for_control(operation, Control::Resume)?;
            let job = o
                .job
                .ok_or(orquesta_owner::operation::Error::OperationWithoutJobToResume)?;
            let action_request = Action::Resume(RunRequest {
                project: o.project.clone(),
                job: Some(job.to_string()),
                reason: reason.map(str::to_string),
                ..RunRequest::default()
            });
            let new = launch(server, action_request)?;
            Ok(view::ControlCreated {
                operation: new,
                state: "running".into(),
            })
        }
    }
}
