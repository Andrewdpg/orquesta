//! What the creation of a job tells the person: from an intent, from a plan request or directly.

use orquesta_core::Text;
use orquesta_engine::cases;

/// What a new job says. With an intent: which one wrote its plan and, if the project lacked what the
/// asked one requires, that it started as another.
pub(super) fn message(
    id: &impl std::fmt::Display,
    asked: Option<&str>,
    outcome: &cases::NewJobOutcome,
) -> Text {
    match (&outcome.run, asked, &outcome.degraded) {
        (None, Some(_), Some(d)) => Text::new(
            format!(
                "`{id}` left a plan from the intent `{}`: `{}` needs tests and this project declares no checks to verify with, so it started as `{}`",
                d.used, d.asked, d.used
            ),
            format!(
                "`{id}` dejó un plan de la intención `{}`: `{}` necesita pruebas y este proyecto no declara verificaciones, así que empezó como `{}`",
                d.used, d.asked, d.used
            ),
        ),
        (None, Some(name), None) => Text::new(
            format!("`{id}` left a plan from the intent `{name}`"),
            format!("`{id}` dejó un plan de la intención `{name}`"),
        ),
        (Some(c), _, _) => {
            let session = c.session.as_deref().unwrap_or("?");
            Text::new(
                format!(
                    "author and review finished in {}s; session {session}",
                    c.seconds
                ),
                format!(
                    "autor y revisión terminaron en {}s; sesión {session}",
                    c.seconds
                ),
            )
        }
        (None, None, _) => Text::new(
            format!("`{id}` left a proposed plan to review and approve"),
            format!("`{id}` dejó una propuesta de pasos para revisar y aprobar"),
        ),
    }
}
