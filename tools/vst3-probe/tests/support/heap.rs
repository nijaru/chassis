use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
};

thread_local! {
    pub(crate) static COUNTS: Cell<Option<(usize, usize)>> = const { Cell::new(None) };
}

struct ProbeAllocator;

// SAFETY: Forward the same allocation arguments to System; counters do not allocate.
unsafe impl GlobalAlloc for ProbeAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = COUNTS.try_with(|counts| {
            if let Some((allocated, freed)) = counts.get() {
                counts.set(Some((allocated.saturating_add(1), freed)));
            }
        });
        // SAFETY: Same layout supplied by the caller.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        let _ = COUNTS.try_with(|counts| {
            if let Some((allocated, freed)) = counts.get() {
                counts.set(Some((allocated, freed.saturating_add(1))));
            }
        });
        // SAFETY: Same allocation and layout supplied by the caller.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: ProbeAllocator = ProbeAllocator;
