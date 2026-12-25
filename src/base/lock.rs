//! The lock of a mutex that a panic of another thread does not poison.
//!
//! A thread that panicked while it held the lock leaves the data as it was,
//! and the other threads go on with it.

use std::sync::{Mutex, MutexGuard};

/// The lock of `mutex`, which a panic elsewhere does not poison: the data
/// is given as the thread that panicked left it.
pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}
