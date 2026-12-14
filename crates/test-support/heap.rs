//! Allocation checks local to the measured callback thread. Include once per test binary.

use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    marker::PhantomData,
};

thread_local! {
    static COUNTS: Cell<Option<(usize, usize)>> = const { Cell::new(None) };
}

// The guard must finish on the thread that started it, even on unwind.
#[must_use]
pub struct HeapProbe(PhantomData<*mut ()>);

impl HeapProbe {
    pub fn start() -> Self {
        assert!(!Self::active(), "nested heap measurement");
        COUNTS.set(Some((0, 0)));
        Self(PhantomData)
    }

    pub fn active() -> bool {
        COUNTS.get().is_some()
    }

    #[track_caller]
    pub fn assert_empty(self) {
        let counts = COUNTS.get();
        drop(self);
        assert_eq!(counts, Some((0, 0)), "callback allocated or freed storage");
    }
}

impl Drop for HeapProbe {
    fn drop(&mut self) {
        COUNTS.set(None);
    }
}

fn record(alloc: usize, free: usize) {
    // The allocator can run during TLS destruction. Never unwind or allocate here.
    let _ = COUNTS.try_with(|counts| {
        if let Some((a, f)) = counts.get() {
            counts.set(Some((a.saturating_add(alloc), f.saturating_add(free))));
        }
    });
}

struct CountingAllocator;

// SAFETY: every operation forwards the caller's arguments unchanged to System.
#[allow(unsafe_code)]
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record(1, 0);
        // SAFETY: the caller supplied a valid nonzero layout.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record(1, 0);
        // SAFETY: same layout, preserving the zero-initialization guarantee.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        record(0, 1);
        // SAFETY: all storage came from System with the given layout.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        record(1, 1);
        // SAFETY: original System allocation and caller-validated new size.
        unsafe { System.realloc(ptr, layout, size) }
    }
}

#[global_allocator]
static GLOBAL: CountingAllocator = CountingAllocator;
