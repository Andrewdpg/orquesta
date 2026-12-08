use super::operations::{progress_key, running_progress};
use crate::server::Server;
use orquesta_core::Locale;
use orquesta_owner::operation::{Control, Operation, OperationKind};
use orquesta_presentation::view;

/// The operation as the person reads it; a failed one says why in `locale` (its typed error, not the
/// English text it was closed with).
fn to_view(o: &Operation, locale: Locale) -> view::Operation {
    {
        view::Operation {
            action: o.kind.name().to_string(),
            stop_requested: o.state.stop_requested(),
            state: o.state.name().to_string(),
            end: o.state.end(),
            id: o.id.clone(),
            start: o.start,
            message: match &o.error {
                Some(error) => error.message(locale),
                None => o.message.get(locale).to_string(),
            },
            reason: o.state.reason().map(str::to_string),
            pause_requested: o.state.pause_requested(),
            progress: running_progress(o, locale),
            progress_key: progress_key(o),
            project: o.project.clone(),
            project_name: o.project_name.clone(),
            can_stop: o.allowed(Control::Stop),
            can_pause: o.allowed(Control::Pause),
            can_resume: o.allowed(Control::Resume),
            title: o.kind.title(locale).to_string(),
            job: o.job.as_ref().map(ToString::to_string),
            halt: o.error.as_ref().map(|f| f.reason().to_string()),
            kind: o.error.as_ref().map(|f| f.kind().name().to_string()),
            run: o.detail.run.clone(),
            baselines: o.detail.baselines.clone(),
            effect: o.detail.effect,
            path: o.detail.path.clone(),
        }
    }
}

/// One operation by its id, for whoever follows it (`orquesta run`, without the UI).
pub(crate) fn operation(server: &Server, id: &str, locale: Locale) -> Option<view::Operation> {
    server.ops.get(id).as_ref().map(|o| to_view(o, locale))
}

/// What the UI shows in the rail and above the project. Newest first.
pub(crate) fn operations(server: &Server, locale: Locale) -> Vec<view::Operation> {
    let ops = server.ops.list();
    let mut list: Vec<Operation> = ops
        .into_iter()
        .filter(|o| o.kind != OperationKind::Sync)
        .collect();
    list.sort_by_key(|o| std::cmp::Reverse((o.start, o.id.clone())));
    list.iter().take(40).map(|o| to_view(o, locale)).collect()
}
