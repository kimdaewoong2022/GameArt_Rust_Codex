use crate::{Result, Studio};
use rusqlite::TransactionBehavior::Immediate;

impl Studio {
    /// Run only final read checks and a single same-volume rename inside this guard.
    /// Rights decisions and asset reviews cannot change until publication has finished.
    pub fn with_publication_lock<T, E>(
        &self,
        pid: &str,
        publish: impl FnOnce() -> std::result::Result<T, E>,
    ) -> Result<std::result::Result<T, E>> {
        let mut conn = self.connection(pid)?;
        let _guard = conn.transaction_with_behavior(Immediate)?;
        Ok(publish())
    }
}
