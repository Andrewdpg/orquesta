//! The grammar of a run's log name, `NN-<base>[-shape][.jsonl]`: the one place that takes it apart.
//! The engine writes the names; the views and the presentation read them. A name is a run number, a
//! base (the step, or the step and the element it fans out to) and, when the run is the retry that
//! fixes the shape of its output, a `-shape` suffix.

const SHAPE: &str = "-shape";

/// A log name taken apart. It borrows from the name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LogName<'a> {
    /// The engine's run number, if the name carries one.
    pub number: Option<&'a str>,
    /// The name without number, extension or shape suffix.
    pub base: &'a str,
    /// A retry made because the output did not have the requested shape.
    pub shape: bool,
}

impl<'a> LogName<'a> {
    pub fn parse(name: &'a str) -> Self {
        let name = name.strip_suffix(".jsonl").unwrap_or(name);
        let (number, rest) = match name.split_once('-') {
            Some((n, rest)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => {
                (Some(n), rest)
            }
            _ => (None, name),
        };
        match rest.strip_suffix(SHAPE) {
            Some(base) => Self {
                number,
                base,
                shape: true,
            },
            None => Self {
                number,
                base: rest,
                shape: false,
            },
        }
    }

    /// The name of the shape retry of `step` (without number).
    pub fn shape_retry(step: &str) -> String {
        format!("{step}{SHAPE}")
    }

    /// The index of the step that owns the run, among `steps` (their names), and the element it names
    /// (`<step>-<element>`). The longest name wins: `map-long` does not hand its runs to `map`.
    pub fn owner<'s>(
        &self,
        steps: impl IntoIterator<Item = &'s str>,
    ) -> Option<(usize, Option<&'a str>)> {
        steps
            .into_iter()
            .enumerate()
            .filter(|(_, s)| {
                self.base == *s
                    || self
                        .base
                        .strip_prefix(*s)
                        .is_some_and(|r| r.starts_with('-'))
            })
            .max_by_key(|(_, s)| s.len())
            .map(|(i, s)| (i, (self.base != s).then(|| &self.base[s.len() + 1..])))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_number_shape_and_extension_apart() {
        let n = LogName::parse("56-research-users-shape.jsonl");
        assert_eq!(
            (n.number, n.base, n.shape),
            (Some("56"), "research-users", true)
        );
        let n = LogName::parse("author");
        assert_eq!((n.number, n.base, n.shape), (None, "author", false));
        assert_eq!(LogName::parse("1x-a").number, None);
        assert_eq!(
            LogName::parse(&format!("01-{}", LogName::shape_retry("write"))).base,
            "write"
        );
    }

    #[test]
    fn the_longest_step_owns_the_run() {
        let steps = ["map", "map-long"];
        let owner = |l| LogName::parse(l).owner(steps.iter().copied());
        assert_eq!(owner("03-map-long-x.jsonl"), Some((1, Some("x"))));
        assert_eq!(owner("03-map-x-shape.jsonl"), Some((0, Some("x"))));
        assert_eq!(owner("03-map"), Some((0, None)));
        assert_eq!(owner("03-maps"), None);
    }
}
