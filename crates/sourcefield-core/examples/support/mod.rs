//! Single-threaded benchmark instrumentation for requested heap bytes and allocation counts.

use std::{
    alloc::{GlobalAlloc, Layout, System},
    sync::atomic::{AtomicUsize, Ordering},
};

struct MeasuredAllocator;

pub(super) static LIVE_BYTES: AtomicUsize = AtomicUsize::new(0);
pub(super) static PEAK_BYTES: AtomicUsize = AtomicUsize::new(0);
pub(super) static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

#[global_allocator]
static ALLOCATOR: MeasuredAllocator = MeasuredAllocator;

fn record_allocation(bytes: usize) {
    let live = LIVE_BYTES.fetch_add(bytes, Ordering::Relaxed) + bytes;
    PEAK_BYTES.fetch_max(live, Ordering::Relaxed);
    ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
}

// SAFETY: Every allocation operation delegates the identical layout and pointer to System.
// Counters never access allocation contents and use atomics without allocating recursively.
unsafe impl GlobalAlloc for MeasuredAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: The caller supplies a valid allocator layout; it is forwarded unchanged.
        let pointer = unsafe { System.alloc(layout) };

        if !pointer.is_null() {
            record_allocation(layout.size());
        }

        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        LIVE_BYTES.fetch_sub(layout.size(), Ordering::Relaxed);
        // SAFETY: The caller's System allocation pointer and original layout are preserved.
        unsafe { System.dealloc(pointer, layout) };
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        // SAFETY: Forwarding preserves the caller's realloc contract and original layout.
        let replacement = unsafe { System.realloc(pointer, layout, size) };

        if !replacement.is_null() {
            LIVE_BYTES.fetch_sub(layout.size(), Ordering::Relaxed);
            record_allocation(size);
        }

        replacement
    }
}
