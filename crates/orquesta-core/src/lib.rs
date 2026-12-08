//! Utilities shared by the crates: the result type, atomic writes, the paths of `.orquesta/`,
//! reading and writing files, and the stable identifiers and hashes.

use std::path::Path;

pub mod discard;
pub mod error;
pub mod file;
pub mod id;
pub mod locale;
mod message;
pub mod owner;
pub mod paths;
pub mod state;
pub mod time;

pub use discard::{Discard, Discardable, take};
pub use error::{Error, Kind, R};
pub use owner::Owner;

// What `orquesta_macros::ErrorKind` generates names `::orquesta_core::Kind`, also in here.
extern crate self as orquesta_core;
pub use id::{InvalidId, JobId};
pub use locale::{Locale, Text};
pub use message::{Message, join_messages};
#[doc(hidden)]
pub use message::{Tag, ViaDisplay, ViaMessage};
pub use time::{ago, duration, now, now_unix};

pub fn io<T>(r: std::io::Result<T>, path: &Path) -> R<T> {
    r.map_err(|source| Error::Io {
        path: path.to_path_buf(),
        source,
    })
}

/// FNV-1a: stable across Rust versions and platforms, unlike `DefaultHasher`. Every identity that
/// is persisted or reaches a name on disk or in docker (project key, image tag, cache file) hashes
/// with this one function; changing it renames them all.
pub fn fnv_bytes(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf29ce484222325, |h, b| {
        (h ^ *b as u64).wrapping_mul(0x100000001b3)
    })
}

/// Fails to compile if the type implements any of the traits. It is for what a type **must not**
/// be able to do: a `Default` that would be the broadest permission or an assumed identity, a
/// `From<&str>` that would build an id without validation.
///
/// If the type implements the trait, the call to `name` has two candidates and does not compile.
#[macro_export]
macro_rules! not_implements {
    ($t:ty: $($tr:path),+ $(,)?) => {
        const _: fn() = || {
            trait Ambiguous<A> {
                fn name() {}
            }
            impl<T: ?Sized> Ambiguous<()> for T {}
            $({
                struct WithTrait;
                impl<T: ?Sized + $tr> Ambiguous<WithTrait> for T {}
                let _ = <$t as Ambiguous<_>>::name;
            })+
        };
    };
}

/// Fails to compile if any of the types implements `Default` (see [`not_implements!`]).
#[macro_export]
macro_rules! without_default {
    ($($t:ty),+ $(,)?) => {
        $( $crate::not_implements!($t: Default); )+
    };
}

/// The error codes of this crate with their class, for the error table
/// (`crates/orquesta/tests/error_table.rs`).
pub fn error_codes() -> Vec<(&'static str, Option<Kind>)> {
    [Error::CODES].concat()
}
