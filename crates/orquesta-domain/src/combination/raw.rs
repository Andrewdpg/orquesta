//! Reading of the raw YAML format: the flags that validation and the floor still need before a growth
//! request turns into validated steps.

use super::types::{DeclaredShape, RawStep, Session, StepView};
use crate::divergence;

/// The structure is what the step that proposes it produces: this is how the approval shows and freezes it.
pub(crate) fn raw_structure_file(p: &RawStep) -> Option<String> {
    match p.writes.as_deref() {
        Some([d]) if p.proposes_structure => {
            Some(format!("{}/structure.yaml", d.trim_end_matches('/')))
        }
        _ => None,
    }
}

/// The map is what the step that proposes it produces, just like the structure.
pub(crate) fn raw_map_file(p: &RawStep) -> Option<String> {
    match p.writes.as_deref() {
        Some([d]) if p.proposes_map => Some(format!("{}/map.yaml", d.trim_end_matches('/'))),
        _ => None,
    }
}

/// The mode and the approaches of a divergence that is still raw. `read` guarantees it does not declare both.
pub(crate) fn raw_divergence_mode(p: &RawStep) -> Option<(&'static divergence::Mode, &[String])> {
    match (&p.divergence, &p.map_divergence) {
        (Some(e), _) => Some((&divergence::CREATIVE, e)),
        (None, Some(e)) => Some((&divergence::MAP, e)),
        (None, None) => None,
    }
}

/// The author of a plan that is still raw: a new session, and not an instrument, a divergence, a
/// structure or map proposal, nor a research step.
pub(crate) fn is_raw_author(p: &RawStep) -> bool {
    p.session == Some(Session::New)
        && !p.instrument
        && raw_divergence_mode(p).is_none()
        && !p.proposes_structure
        && !p.proposes_map
        && p.researches.is_none()
}

impl StepView for RawStep {
    fn name(&self) -> &str {
        &self.name
    }

    fn depends_on(&self) -> Option<&[String]> {
        self.depends_on.as_deref()
    }

    fn writes(&self) -> Option<&[String]> {
        self.writes.as_deref()
    }

    fn shape(&self) -> DeclaredShape {
        self.shape
    }

    fn session(&self) -> Option<Session> {
        self.session
    }

    fn approval_of(&self) -> Option<&str> {
        self.approves.as_deref()
    }

    fn is_instrument(&self) -> bool {
        self.instrument
    }

    fn proposes_a_map(&self) -> bool {
        self.proposes_map
    }

    fn researched(&self) -> Option<&str> {
        self.researches.as_deref()
    }

    fn measured(&self) -> Option<&str> {
        self.measures.as_deref()
    }

    fn structure(&self) -> Option<&str> {
        self.structure.as_deref()
    }

    fn deliverable(&self) -> Option<&str> {
        self.deliverable.as_deref()
    }

    fn divergence_mode(&self) -> Option<(&'static divergence::Mode, &[String])> {
        raw_divergence_mode(self)
    }

    fn is_author(&self) -> bool {
        is_raw_author(self)
    }
}
