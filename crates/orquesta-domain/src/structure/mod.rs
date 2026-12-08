//! The structure of a deliverable made of several files. The author proposes it as typed YAML, a person
//! approves it, and orquesta checks at the end that the deliverable fulfills it. What is not mechanical
//! (prose, data model, meaningful diagrams) is left for the reviewer.

mod formats;
mod shapes;
mod validation;
mod verification;

pub use formats::{from_template, read_diagrams};
pub use shapes::{
    Count, Diagrams, EXAMPLE, Entry, Field, FixedDiagram, Format, Kind, Mode, Prefix, Repeated,
    Requirement, Section, SectionDiagram, Structure,
};
pub use validation::read;
pub use verification::{DeliverableContent, Diagram, Event, PendingDiagram, verify};
