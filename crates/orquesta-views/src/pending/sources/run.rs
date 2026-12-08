//! The two cases of a job that has already run and still waits for a plan step before asking for
//! approval: a review is missing after writing, or the review has findings not yet applied.

use super::super::{Pending, Verb, alt, base, with};
use super::{choose, relative, review_has_findings};
use orquesta_core::Text;
use orquesta_core::paths::Project;
use orquesta_domain::combination::Combination;
use orquesta_engine::job::Row;
use std::path::Path;

/// The last step that writes has no review after it: the review is added to the plan and run.
pub(super) fn no_review_after(root: &Path, f: &Row, mut evidence: Vec<String>) -> Pending {
    let project = Project::new(root);
    let paths = project.job(&f.id);
    evidence.extend(choose(root, vec![relative(&project, paths.loose_review())]));
    with(
        base(
            f,
            Verb::Review,
            Text::new(
                "the last step that writes has no review after it",
                "el último paso que escribe no tiene una revisión después",
            ),
            evidence,
            Text::new(
                "a reviewer in a new session looks for what the author did not see; the review is added to the plan and run",
                "un revisor con sesión nueva busca lo que el autor no vio; la revisión se suma al plan y se corre",
            ),
        ),
        vec![alt(
            Verb::ApproveJob,
            Text::new(
                "approves the job without a review; orquesta rejects it if the plan has a step that writes with no review after it",
                "da la tarea por aprobada sin revisión; orquesta lo rechaza si el plan tiene un paso que escribe sin revisión después",
            ),
        )],
    )
}

/// The last review has findings and the author has not applied them yet: the author fixes them. If there
/// is nothing to fix, it returns `None` and does not touch the evidence.
pub(super) fn fix_findings(
    root: &Path,
    f: &Row,
    c: &Combination,
    i: usize,
    evidence: &mut Vec<String>,
) -> Option<Pending> {
    let project = Project::new(root);
    let paths = project.job(&f.id);
    let step = &c.steps()[i];
    let fixed = c.steps()[i + 1..]
        .iter()
        .any(|p| p.shape == orquesta_domain::combination::DeclaredShape::Answer);
    if !review_has_findings(root, &f.id, &step.name) || fixed {
        return None;
    }
    evidence.extend(choose(
        root,
        vec![relative(&project, paths.review(&step.name))],
    ));
    if let Some(reason) = orquesta_engine::job::rounds_exhausted(root, &f.id) {
        return Some(with(
            base(
                f,
                Verb::Rounds,
                reason,
                std::mem::take(evidence),
                Text::new(
                    "the job may run the extra reviews you grant; nothing runs by itself",
                    "la tarea podrá hacer las revisiones extra que concedas; nada corre solo",
                ),
            ),
            vec![alt(
                Verb::ApproveJob,
                Text::new(
                    "approves the job as it is; the open findings stay on record as observations",
                    "da la tarea por aprobada como está; los hallazgos abiertos quedan registrados como observaciones",
                ),
            )],
        ));
    }
    Some(with(
        base(
            f,
            Verb::Fix,
            Text::new(
                format!(
                    "the review `{}` has findings and the author has not applied it yet",
                    step.name
                ),
                format!(
                    "la revisión `{}` tiene hallazgos y el autor todavía no la aplicó",
                    step.name
                ),
            ),
            std::mem::take(evidence),
            Text::new(
                "the author resumes their session, checks each finding and answers what was applied and what was discarded",
                "el autor reanuda su sesión, verifica cada hallazgo y responde qué aplicó y qué descartó",
            ),
        ),
        vec![
            alt(
                Verb::Review,
                Text::new(
                    "adds another review before fixing",
                    "suma otra revisión antes de corregir",
                ),
            ),
            alt(
                Verb::Continue,
                Text::new(
                    "the author continues where they left off, without applying the review",
                    "el autor sigue donde quedó, sin aplicar la revisión",
                ),
            ),
            alt(
                Verb::ApproveJob,
                Text::new(
                    "approves the job without fixing",
                    "da la tarea por aprobada sin corregir",
                ),
            ),
        ],
    ))
}
