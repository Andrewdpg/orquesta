use crate::error::R;
use orquesta_presentation::view;
use orquesta_presentation::view::detail;
use std::path::Path;

use crate::server::JobCache;
use orquesta_core::{Locale, take};

fn cache_read(cache: &JobCache, key: &str, signature: u128) -> Option<view::JobDetail> {
    if signature == 0 {
        return None;
    }
    let c = take(cache);
    match c.get(key) {
        Some((f, v)) if *f == signature => Some(v.clone()),
        _ => None,
    }
}

fn cache_store(cache: &JobCache, key: &str, signature: u128, value: &view::JobDetail) {
    if signature == 0 {
        return;
    }
    let mut c = take(cache);
    // A project with many jobs cannot make the cache grow without end.
    if c.len() >= 64 {
        c.clear();
    }
    c.insert(key.to_string(), (signature, value.clone()));
}

/// `all` includes the full history of a long job; the side panel keeps the last 40 so as not to drag
/// 96 logs along on every refresh. The session view asks for it when a person chooses "show all".
#[cfg(test)]
pub(crate) fn job_json_with(
    root: &Path,
    id: &str,
    f: u128,
    all: bool,
    locale: Locale,
) -> R<serde_json::Value> {
    job_json_with_cache(
        root,
        id,
        f,
        all,
        locale,
        &std::sync::Mutex::new(std::collections::HashMap::new()),
    )
}

/// As [`job_json_with`], with the cache of the server that serves the request.
pub(crate) fn job_json_with_cache(
    root: &Path,
    id: &str,
    f: u128,
    all: bool,
    locale: Locale,
    cache: &JobCache,
) -> R<serde_json::Value> {
    let key = format!("{}|job|{id}|{all}|{}", root.display(), locale.tag());
    // An id that is not a job id names no job: it is the same 404 as one that does not exist.
    let id = &orquesta_engine::JobId::new(id)
        .map_err(|e| crate::error::operations::Error::JobNotFound { id: e.id })?;
    if let Some(v) = cache_read(cache, &key, f) {
        return with_changes(root, id, v);
    }
    let detail = detail::build(root, id, all, locale)?
        .ok_or_else(|| crate::error::operations::Error::JobNotFound { id: id.to_string() })?;
    cache_store(cache, &key, f, &detail);
    with_changes(root, id, detail)
}

/// The git state changes outside `.orquesta`; it is computed on every read instead of being cached.
fn with_changes(
    root: &Path,
    id: &orquesta_engine::JobId,
    mut detail: view::JobDetail,
) -> R<serde_json::Value> {
    detail::complete_changes(root, id, &mut detail)?;
    // The HTTP edge keeps the alphabetical key order that the usual `Value` emitted.
    serde_json::to_value(&detail)
        .map_err(|source| crate::error::views::Error::DetailNotSerializable { source }.into())
}
