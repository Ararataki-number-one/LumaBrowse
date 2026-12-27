pub mod model;
pub mod state;
pub mod storage;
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
    use std::{fs, path::Path};

    #[test]
    fn poisoned_locks_are_recoverable() {
        let lock = std::sync::Mutex::new(42);
        let _ = std::panic::catch_unwind(|| {
            let _guard = lock.lock().or_recover();
            panic!("simulate failed writer");
        });
        assert_eq!(*lock.lock().or_recover(), 42);
    }

    #[test]
    fn production_core_has_no_unwrap() {
        fn check(path: &Path) {
            if path.is_dir() {
                for entry in fs::read_dir(path).unwrap() {
                    check(&entry.unwrap().path());
                }
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                let source = fs::read_to_string(path).unwrap().replace("\r\n", "\n");
                // Only skip complete, rustfmt-indented test modules. Individual
                // cfg attributes must not hide production code further down.
                let mut code = String::new();
                let mut lines = source.lines().peekable();
                while let Some(line) = lines.next() {
                    if line == "#[cfg(test)]"
                        && lines
                            .peek()
                            .is_some_and(|l| l.starts_with("mod ") && l.ends_with(" {"))
                    {
                        assert!(lines.by_ref().any(|l| l == "}"));
                    } else {
                        code.push_str(line);
                    }
                }
                let compact: String = code.split_whitespace().collect();
                assert!(
                    !compact.contains(".unwrap()"),
                    "unchecked unwrap in {}",
                    path.display()
                );
            }
        }
        for name in [
            "sync",
            "commands",
            "network/proxy_bridge.rs",
            "automation/control_api.rs",
            "plugins/transfers.rs",
            "updater/mod.rs",
            "core/state.rs",
        ] {
            check(&Path::new("src").join(name));
        }
    }
}
