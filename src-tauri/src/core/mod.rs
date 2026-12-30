pub mod clock;
pub(crate) mod transaction;
pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
pub(crate) mod context;
pub(crate) mod integrity;
pub(crate) mod kernel_jobs;
pub mod limits;
pub mod model;
pub(crate) mod paths;
pub mod state;
pub mod storage;
pub mod validation;
pub mod vault;

// Inline on the healthy path. Never format the protected value on failure.
pub(crate) trait RecoverLock<T> {
    fn or_recover(self) -> T;
}
impl<T> RecoverLock<T> for std::sync::LockResult<T> {
    #[inline]
    fn or_recover(self) -> T {
        self.unwrap_or_else(recover_poison)
    }
}
#[cold]
fn recover_poison<T>(error: std::sync::PoisonError<T>) -> T {
    use std::io::Write;
    let _ = writeln!(
        std::io::stderr(),
        "Warning: recovering poisoned {}",
        std::any::type_name::<T>()
    );
    error.into_inner()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn poisoned_locks_are_recoverable() {
        let lock = std::sync::Mutex::new(42);
        let _ = std::panic::catch_unwind(|| {
            let _guard = lock.lock().or_recover();
            panic!("simulate failed writer");
        });
        assert_eq!(*lock.lock().or_recover(), 42);
    }
}
#[cfg(test)]
mod architecture;
