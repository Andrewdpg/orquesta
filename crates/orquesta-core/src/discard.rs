//! The only way to lose the error of a `Result` (review 8, phase 8s).
//!
//! `Result::{ok, unwrap_or, unwrap_or_default, unwrap_or_else, is_ok, is_err, is_ok_and, is_err_and,
//! map_or, map_or_else}` are in `disallowed-methods` in every crate, and `let _ = <Result>` is
//! forbidden by `clippy::let_underscore_must_use`. Whoever wants to go on without the error says so
//! with [`Discardable::discard`] or [`Discardable::ignore`], naming why with a variant of
//! [`Discard`]. The list of reasons is closed: a new reason is a new variant, visible in review,
//! not a loose line.

/// Why one goes on without the error. If none describes the case, the error changes a decision
/// and is not discarded: it is propagated or handled by name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Discard {
    /// The `Err` is not a failure: it is the other possible answer to the question. A text that is
    /// not a number, a line of a foreign log that is not a JSON event, a path that is not under the
    /// root, a format that is not this one.
    NotTheShape,
    /// Display only. If that is not possible, the view is left empty or with whatever there is;
    /// it never decides what runs, what is approved or what is written.
    View,
    /// Cleanup of what is being dropped, or of a path that already failed and returns its own error:
    /// deleting a temporary file, killing or reaping a process, stopping an orphaned container.
    Cleanup,
    /// Something incidental that, if missing or unavailable, goes on without it and decides the same:
    /// an unset environment variable, a provider's model catalog, the canonicalization of a path that
    /// does not exist yet, the durability of a directory fsync after a completed rename.
    Accessory,
    /// If it fails, the most restrictive choice is made: a less permitted root, a credential that is
    /// missing, a cache that is rebuilt, an image that is rebuilt, a repo that is not treated as
    /// clean, an origin that becomes inaccessible. It never opens a permission or skips a gate.
    SafeSide,
}

/// [`Discard`] on a `Result`. It is the only implementation that calls the forbidden methods.
pub trait Discardable<T> {
    /// The value, or `None` if it failed, for the reason named.
    fn discard(self, by: Discard) -> Option<T>;

    /// Neither the value nor the error, for the reason named (what used to be `let _ = …`).
    fn ignore(self, by: Discard);
}

impl<T, E> Discardable<T> for Result<T, E> {
    #[expect(
        clippy::disallowed_methods,
        reason = "the only implementation of discarding an error with a named reason"
    )]
    fn discard(self, _reason: Discard) -> Option<T> {
        self.ok()
    }

    fn ignore(self, by: Discard) {
        drop(self.discard(by));
    }
}

/// Takes a `Mutex` even if it is poisoned. It does not lose an error: a panic in another thread with
/// the lock held does not leave the data inconsistent when each critical section leaves it
/// consistent, which is the rule for every `Mutex` in orquesta (the operation registry, the
/// connections, the outputs).
pub fn take<T: ?Sized>(m: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    match m.lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discard_gives_the_value_or_nothing() {
        let good: Result<u8, ()> = Ok(1);
        let bad: Result<u8, ()> = Err(());
        assert_eq!(good.discard(Discard::NotTheShape), Some(1));
        assert_eq!(bad.discard(Discard::NotTheShape), None);
        bad.ignore(Discard::Cleanup);
    }

    #[test]
    fn take_recovers_a_poisoned_lock() {
        let m = std::sync::Mutex::new(1);
        std::panic::catch_unwind(|| {
            let _g = m.lock();
            panic!("envenena");
        })
        .ignore(Discard::Cleanup);
        assert!(m.is_poisoned());
        assert_eq!(*take(&m), 1);
    }
}
