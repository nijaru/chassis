//! Exclusive processor lane. No waiting, owner transfer or wakeup on release.

use super::{boundary, kInternalError, kResultFalse, tresult};
use std::{
    cell::UnsafeCell,
    sync::atomic::{AtomicBool, Ordering},
};

pub(super) struct Lane<T> {
    occupied: AtomicBool,
    value: UnsafeCell<T>,
}

// SAFETY: T can move between threads. Only a successful acquire grants access;
// release follows the last use of the scoped borrow. The host must retain a
// COM owner through each call, including synchronous reentry. No access via
// &self bypasses the gate. Destruction requires exclusive ownership as usual.
unsafe impl<T: Send> Sync for Lane<T> {}

impl<T> Lane<T> {
    pub(super) fn new(value: T) -> Self {
        Self {
            occupied: AtomicBool::new(false),
            value: UnsafeCell::new(value),
        }
    }

    pub(super) fn try_with<R>(&self, f: impl FnOnce(&mut T) -> R) -> Option<R> {
        self.occupied
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .ok()?;
        // SAFETY: only one caller can pass the exchange. R cannot carry the
        // borrow out of f. An unexpected unwind deliberately leaves the lane
        // closed until final destruction, never exposing damaged state again.
        let result = f(unsafe { &mut *self.value.get() });
        self.occupied.store(false, Ordering::Release);
        Some(result)
    }

    pub(super) fn call(&self, f: impl FnOnce(&mut T) -> tresult) -> tresult {
        boundary(kInternalError, || self.try_with(f).unwrap_or(kResultFalse))
    }
}
