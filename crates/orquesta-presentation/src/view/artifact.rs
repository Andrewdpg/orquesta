//! The artifacts of a job for the UI: the list of the ones that are read, and the content of one.
//! It does not touch the disk; it asks `orquesta_engine::job::queries` for them.

use orquesta_engine::JobId;
use std::path::Path;

use orquesta_engine::job::queries::{self, ArtifactError};

use super::{AreaFindings, Artifact, ArtifactContent, FindingView};

pub const MAX_ARTIFACT: u64 = 1024 * 1024;

/// The content of an artifact. The path checks (no leaving the job or the project, no symlinks
/// that escape) and the size cap live in the engine.
pub fn artifact(
    root: &Path,
    id: &JobId,
    path: &str,
    from_area: bool,
) -> Result<ArtifactContent, ArtifactError> {
    let original = queries::read_artifact(root, id, path, MAX_ARTIFACT, from_area)?;
    Ok(ArtifactContent {
        path: path.to_string(),
        text: original.text,
        bytes: original.bytes,
    })
}

/// The text artifacts of the job. The ones that are read come first (designs, combinations,
/// reviews, maps); the logs at the end.
pub fn list(root: &Path, id: &JobId) -> Vec<Artifact> {
    readable(queries::files(root, id))
}

/// What the job's research steps wrote in the project (the findings of each area), by path relative
/// to the project. It changes outside the job's folder, so it is read on every request.
pub fn list_area(root: &Path, id: &JobId) -> Vec<Artifact> {
    readable(queries::area_files(root, id))
}

/// The findings of every researched area, for the map's rows.
pub fn findings(root: &Path, id: &JobId) -> Vec<AreaFindings> {
    use orquesta_domain::research::Source;
    queries::area_findings(root, id)
        .into_iter()
        .map(|(area, found)| AreaFindings {
            area,
            findings: found
                .into_iter()
                .map(|f| {
                    let (kind, source) = match f.source {
                        Source::Link(u) => ("link", u),
                        Source::Path(p) => ("path", p),
                        Source::Person { name, interested } => (
                            if interested {
                                "stakeholder"
                            } else {
                                "representative"
                            },
                            name,
                        ),
                    };
                    FindingView {
                        number: f.number,
                        title: f.title,
                        kind: kind.into(),
                        source,
                        quote: f.quote,
                    }
                })
                .collect(),
        })
        .collect()
}

fn readable(files: Vec<queries::JobFile>) -> Vec<Artifact> {
    let mut out: Vec<Artifact> = files
        .into_iter()
        .filter(|a| is_text(&a.extension))
        .map(|a| Artifact {
            large: a.bytes > MAX_ARTIFACT,
            path: a.path,
            bytes: a.bytes,
            kind: a.extension,
        })
        .collect();
    out.sort_by(|a, b| {
        let pa = artifact_priority(&a.kind);
        let pb = artifact_priority(&b.kind);
        pa.cmp(&pb).then_with(|| a.path.cmp(&b.path))
    });
    out
}

fn artifact_priority(kind: &str) -> u8 {
    match kind {
        "md" | "yaml" | "yml" | "diff" => 0,
        "json" | "toml" | "csv" => 1,
        "jsonl" | "err" | "log" => 3,
        _ => 2,
    }
}

fn is_text(ext: &str) -> bool {
    matches!(
        ext,
        "md" | "yaml"
            | "yml"
            | "json"
            | "jsonl"
            | "txt"
            | "diff"
            | "err"
            | "log"
            | "toml"
            | "rs"
            | "py"
            | "js"
            | "ts"
            | "html"
            | "css"
            | "sh"
            | "csv"
    )
}
