//! An allocator that counts, for tests and benchmarks that check memory bounds.
//!
//! ```
//! #[global_allocator]
//! static ALLOC: alloc_counter::Counting = alloc_counter::Counting;
//!
//! let (sum, usage) = alloc_counter::measure(|| vec![1_u8; 1000].iter().map(|&b| u32::from(b)).sum::<u32>());
//! assert_eq!((sum, usage.allocations), (1000, 1));
//! assert!(usage.peak_bytes >= 1000);
//! ```
//!
//! The counters cover the whole process, worker threads included. A test binary that measures
//! therefore holds a single test: a second one running beside it would be counted too.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);
static CURRENT: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

/// The system's allocator with counters. Install it with `#[global_allocator]`.
#[derive(Clone, Copy, Debug)]
pub struct Counting;

fn grown(bytes: usize) {
    ALLOCATIONS.fetch_add(1, Relaxed);
    let now = CURRENT.fetch_add(bytes, Relaxed).saturating_add(bytes);
    PEAK.fetch_max(now, Relaxed);
}

// SAFETY: every call goes unchanged to the system's allocator, which keeps the contract; the
// counters are atomics and never allocate.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        grown(layout.size());
        // SAFETY: the caller keeps the contract of `alloc`.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        grown(layout.size());
        // SAFETY: the caller keeps the contract of `alloc_zeroed`.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        CURRENT.fetch_sub(layout.size(), Relaxed);
        grown(new_size);
        // SAFETY: the caller keeps the contract of `realloc`; `ptr` came from the same allocator.
        unsafe { System.realloc(ptr, layout, new_size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        CURRENT.fetch_sub(layout.size(), Relaxed);
        // SAFETY: the caller keeps the contract of `dealloc`; `ptr` came from the same allocator.
        unsafe { System.dealloc(ptr, layout) }
    }
}

/// What a measured piece of work took from the allocator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Usage {
    /// Calls that asked for memory: new blocks and resized ones.
    pub allocations: usize,
    /// The most bytes held at once, above what was held before.
    pub peak_bytes: usize,
}

/// Runs `work` and measures it. All zeros unless [`Counting`] is the global allocator.
pub fn measure<T>(work: impl FnOnce() -> T) -> (T, Usage) {
    let before = CURRENT.load(Relaxed);
    let calls = ALLOCATIONS.load(Relaxed);
    PEAK.store(before, Relaxed);
    let result = work();
    let usage = Usage {
        allocations: ALLOCATIONS.load(Relaxed).wrapping_sub(calls),
        peak_bytes: PEAK.load(Relaxed).saturating_sub(before),
    };
    (result, usage)
}
