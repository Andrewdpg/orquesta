//! The proof that this process is the owner of the state of its home (review 11, F3; 12b-6).
//!
//! It is obtained only by taking the flock of `server.lock` in the home: a second process cannot
//! hold it. The store's writes ask for it by type (`orquesta_store::transaction`), so without being
//! the owner there is no way to write the state:
//!
//! ```compile_fail
//! // Without an `Owner` no transaction is opened: it does not compile.
//! let root = std::path::Path::new(".");
//! let id = orquesta_core::JobId::new("t").unwrap();
//! orquesta_store::with_section(root, &id, |_| Ok(()));
//! ```

use crate::R;
use std::fs;
use std::path::Path;

/// The owner of the home. While it lives, the open file holds the flock: the kernel releases it if
/// the process dies.
#[derive(Debug)]
pub struct Owner {
    _lock: Option<fs::File>,
}

impl Owner {
    /// Takes `server.lock` of the home without waiting. `None` if another process is already the
    /// owner.
    pub fn take(home: &Path) -> R<Option<Self>> {
        crate::io(fs::create_dir_all(home), home)?;
        let path = home.join("server.lock");
        let f = crate::file::open_lock(&path)?;
        Ok(crate::file::try_flock(&f, &path, false)?.then_some(Self { _lock: Some(f) }))
    }

    /// Only for tests (feature `test-support`): an owner without a lock, for those that write the
    /// state in their process without starting a server.
    #[cfg(any(test, feature = "test-support"))]
    pub fn for_test() -> Self {
        Self { _lock: None }
    }
}
