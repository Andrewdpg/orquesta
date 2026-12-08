//! A message in the person's language. Every `#[derive(ErrorKind)]` enum implements `Message`; the
//! derive shows a field named in `#[es("{field}")]` through `Tag`, which uses `message(locale)` when
//! the field's type is one of those errors and plain `Display` when it is anything else (a
//! `std::io::Error`, a number, a string).

use std::fmt::Display;

use crate::Locale;

pub trait Message {
    fn message(&self, locale: Locale) -> String;
}

impl<T: Message + ?Sized> Message for Box<T> {
    fn message(&self, locale: Locale) -> String {
        (**self).message(locale)
    }
}

/// The messages of a list of errors, in the person's language and joined by `separator`.
pub fn join_messages<T: Message>(items: &[T], locale: Locale, separator: &str) -> String {
    items
        .iter()
        .map(|item| item.message(locale))
        .collect::<Vec<_>>()
        .join(separator)
}

#[doc(hidden)]
pub struct Tag<'a, T: ?Sized>(pub &'a T, pub Locale);

/// The first choice (autoref specialization: `(&Tag(..)).localized()` finds this one by value).
#[doc(hidden)]
pub trait ViaMessage {
    fn localized(&self) -> String;
}

impl<T: Message + ?Sized> ViaMessage for Tag<'_, T> {
    fn localized(&self) -> String {
        self.0.message(self.1)
    }
}

/// What is left: it has no Spanish text of its own, so its `Display` is what there is.
#[doc(hidden)]
pub trait ViaDisplay {
    fn localized(&self) -> String;
}

impl<T: Display + ?Sized> ViaDisplay for &Tag<'_, T> {
    fn localized(&self) -> String {
        self.0.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Own;
    impl Message for Own {
        fn message(&self, locale: Locale) -> String {
            format!("own in {}", locale.english_name())
        }
    }

    fn show<T: Message + ?Sized>(x: &T, l: Locale) -> String {
        use super::ViaMessage as _;
        Tag(x, l).localized()
    }

    #[test]
    fn our_errors_use_their_message_and_the_rest_its_display() {
        use super::{ViaDisplay as _, ViaMessage as _};
        assert_eq!(Tag(&Own, Locale::Es).localized(), "own in Spanish");
        assert_eq!(
            Tag(&Box::new(Own), Locale::En).localized(),
            "own in English"
        );
        assert_eq!((&Tag("a string", Locale::Es)).localized(), "a string");
        assert_eq!((&Tag(&7, Locale::Es)).localized(), "7");
        assert_eq!(show(&Own, Locale::En), "own in English");
    }

    use std::path::PathBuf;

    #[derive(Debug, thiserror::Error, orquesta_macros::ErrorKind)]
    #[kind(code = "t")]
    enum Inner {
        #[error("no `{path}`")]
        #[es("`{path}`")]
        #[kind(NotFound)]
        Missing { path: PathBuf },
    }

    #[derive(Debug, thiserror::Error, orquesta_macros::ErrorKind)]
    #[kind(code = "t")]
    enum Outer {
        #[error("{0}")]
        #[es("{0}")]
        #[kind(Invalid)]
        Text(String),
        #[error("{} at {n:?}", .path.display())]
        #[es("{} en {n:?}", .path.display())]
        #[kind(Invalid)]
        Arg { path: PathBuf, n: u8 },
        #[error("cannot read: {source}")]
        #[es("no se puede leer: {source}")]
        #[kind(wrap = source)]
        Read { source: Inner },
        #[error(transparent)]
        #[es(transparent)]
        #[kind(Internal)]
        Foreign(std::io::Error),
        #[error(transparent)]
        #[kind(wrap)]
        Pass(#[from] Inner),
        #[error("done")]
        #[es("listo")]
        #[kind(Invalid)]
        Unit,
    }

    #[test]
    fn the_derive_picks_the_text_by_locale_and_localizes_what_it_nests() {
        let (en, es) = (Locale::En, Locale::Es);
        let missing = || Inner::Missing { path: "a/b".into() };
        assert_eq!(missing().message(en), "no `a/b`");
        assert_eq!(missing().message(es), "`a/b`");
        assert_eq!(Outer::Text("x".into()).message(es), "x");
        let arg = Outer::Arg {
            path: "p".into(),
            n: 3,
        };
        assert_eq!(
            (arg.message(en), arg.message(es)),
            ("p at 3".into(), "p en 3".into())
        );
        // The nested error goes by its own `message`, not by `Display`.
        let read = Outer::Read { source: missing() };
        assert_eq!(read.message(en), "cannot read: no `a/b`");
        assert_eq!(read.message(es), "no se puede leer: `a/b`");
        let io = Outer::Foreign(std::io::Error::other("boom"));
        assert_eq!(
            (io.message(en), io.message(es)),
            ("boom".into(), "boom".into())
        );
        assert_eq!(Outer::Pass(missing()).message(es), "`a/b`");
        assert_eq!(Outer::Unit.message(es), "listo");
        assert_eq!(Outer::Unit.kind(), crate::Kind::Invalid);
    }
}
