//! Writer admission and exclusive ownership of non-cloneable I/O resources.
//! Never call external code while holding the bookkeeping mutex.
use super::RecoverLock;
use std::sync::{Condvar, LockResult, Mutex, RwLock, RwLockReadGuard, RwLockWriteGuard};

#[derive(Default)]
pub struct Gate {
    busy: Mutex<bool>,
    ready: Condvar,
}
#[must_use]
pub struct Permit<'a>(&'a Gate);

impl Gate {
    pub const fn new() -> Self {
        Self {
            busy: Mutex::new(false),
            ready: Condvar::new(),
        }
    }
    pub fn try_reserve(&self) -> Option<Permit<'_>> {
        let mut busy = self.busy.lock().or_recover();
        if *busy {
            return None;
        }
        *busy = true;
        Some(Permit(self))
    }
    pub fn reserve(&self) -> Permit<'_> {
        let busy = self.busy.lock().or_recover();
        *self.ready.wait_while(busy, |b| *b).or_recover() = true;
        Permit(self)
    }
}
impl Drop for Permit<'_> {
    fn drop(&mut self) {
        *self.0.busy.lock().or_recover() = false;
        self.0.ready.notify_one();
    }
}

/// Readers keep seeing the committed value during durable writes. Reserve
/// before capturing a snapshot. A failed transaction simply drops its permit.
#[derive(Default)]
pub struct Staged<T> {
    writers: Gate,
    value: RwLock<T>,
}
pub struct Reservation<'a, T> {
    _permit: Permit<'a>,
    value: &'a RwLock<T>,
}
impl<T> Staged<T> {
    pub fn new(value: T) -> Self {
        Self {
            writers: Gate::new(),
            value: RwLock::new(value),
        }
    }
    pub fn read(&self) -> LockResult<RwLockReadGuard<'_, T>> {
        self.value.read()
    }
    pub fn write(&self) -> LockResult<RwLockWriteGuard<'_, T>> {
        let _turn = self.writers.reserve();
        self.value.write()
    }
    pub fn reserve(&self) -> Reservation<'_, T> {
        let permit = self.writers.reserve();
        // Drain a previous in-memory writer before starting the transaction.
        drop(self.value.read().or_recover());
        Reservation {
            _permit: permit,
            value: &self.value,
        }
    }
}
impl<T> Reservation<'_, T> {
    pub fn write(&self) -> RwLockWriteGuard<'_, T> {
        self.value.write().or_recover()
    }
}

/// redb compaction requires &mut Database. Move ownership out of the slot
/// for the entire operation, then return it even on unwind.
pub struct Resource<T> {
    slot: Mutex<Option<T>>,
    ready: Condvar,
}
impl<T> Resource<T> {
    pub fn new(value: T) -> Self {
        Self {
            slot: Mutex::new(Some(value)),
            ready: Condvar::new(),
        }
    }
    pub fn with<R>(&self, operation: impl FnOnce(&mut T) -> R) -> R {
        let mut value = {
            let mut slot = self.slot.lock().or_recover();
            loop {
                if let Some(value) = slot.take() {
                    break value;
                }
                slot = self.ready.wait(slot).or_recover();
            }
        };
        let result =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| operation(&mut value)));
        *self.slot.lock().or_recover() = Some(value);
        self.ready.notify_one();
        match result {
            Ok(result) => result,
            Err(payload) => std::panic::resume_unwind(payload),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn readers_see_committed_state_and_writers_queue() {
        let data = Staged::new(1);
        let change = data.reserve();
        assert!(data.writers.busy.try_lock().is_ok());
        assert_eq!(*data.read().unwrap(), 1);
        std::thread::scope(|s| {
            let next = s.spawn(|| {
                *data.write().unwrap() += 1;
            });
            *change.write() = 10;
            drop(change);
            next.join().unwrap();
        });
        assert_eq!(*data.read().unwrap(), 11);
        drop(data.reserve());
        assert_eq!(*data.write().unwrap(), 11);
    }
    #[test]
    fn database_ownership_is_returned_after_unwind() {
        let db = Resource::new(7);
        let res = std::panic::catch_unwind(|| {
            db.with(|_| {
                assert!(db.slot.try_lock().unwrap().is_none());
                panic!("interrupted");
            })
        });
        assert!(res.is_err());
        assert_eq!(db.with(|n| *n), 7);
    }
}
