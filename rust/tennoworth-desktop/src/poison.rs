//! Poison-recovering lock helper.
//!
//! A panic while a `std::sync::Mutex` is held poisons it, so every later
//! `lock()` panics too and one crash becomes permanently broken state.
//! [`guard`] recovers the guard; a panic inside a critical section is still a
//! bug, the lock just must not become a second one.

use std::sync::{Mutex, MutexGuard, PoisonError};

pub fn guard<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovers_poisoned_mutex_guard() {
        let m = Mutex::new(41u32);
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _g = m.lock().unwrap();
            panic!("simulated critical-section panic");
        }));
        assert!(m.is_poisoned());
        assert_eq!(*guard(&m), 41);
        *guard(&m) = 42;
        // A poisoned mutex stays poisoned; recovering the guard is what guard() is for.
        assert_eq!(*guard(&m), 42);
        assert!(m.lock().is_err());
    }
}
