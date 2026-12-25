//! The lock of a mutex, taken also after a thread panicked while it held it.
//!
//! Such a panic leaves the data as it was and marks the mutex poisoned; the
//! other threads ignore the mark and go on with the data.

use std::sync::{Mutex, MutexGuard};

/// The lock of `mutex`, poisoned or not: the data is as the thread that
/// panicked left it.
pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}
