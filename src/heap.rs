//! The heap limit of a kiri process: its global allocator, which counts the
//! live heap and refuses an allocation that would pass a limit.
//!
//! [`HEAP`] wraps the system allocator. Until [`Heap::set_limit`] is called
//! it passes every call through and counts nothing, as in the pager; kiri's
//! worker, which draws a PDF's pages, sets the limit once when it starts, and
//! from then on [`Heap::live`] counts the bytes allocated and not yet freed.
//! An allocation that would take the count past the limit is refused before
//! the system is asked, so that a file that asks for gigabytes in one request
//! gets none of them. A refused allocation ends the process through Rust's
//! own abort ("memory allocation of N bytes failed"), unless the code that
//! asked uses fallible allocation and handles it.
//!
//! The counter is the one exception to "No global mutable state" in
//! AGENTS.md: a global allocator is the process's own. What it does not
//! cover: the stack, memory that code maps directly with `mmap`, and the
//! blocks allocated before the limit was set.
//!
//! Counting took no CPU time that could be measured: a text page drawn 40
//! times at 1920 pixels took 0.56 s of it with the limit and 0.55 s without.

use std::alloc::{GlobalAlloc, Layout, System};
use std::ptr;
use std::sync::atomic::AtomicIsize;
use std::sync::atomic::Ordering::Relaxed;

/// The allocator of every kiri process.
#[global_allocator]
pub static HEAP: Heap = Heap::new();

/// The system allocator with a heap limit.
pub struct Heap {
    /// The limit in bytes, or [`NO_LIMIT`].
    limit: AtomicIsize,
    /// The bytes allocated and not freed since the limit was set. A free of
    /// a block allocated before then takes it below zero.
    live: AtomicIsize,
}

/// The `limit` of a heap that counts nothing.
const NO_LIMIT: isize = -1;

impl Heap {
    /// A heap with no limit.
    #[must_use]
    pub const fn new() -> Heap {
        Heap {
            limit: AtomicIsize::new(NO_LIMIT),
            live: AtomicIsize::new(0),
        }
    }

    /// Sets the limit of the live heap to `bytes`, and starts counting.
    pub fn set_limit(&self, bytes: usize) {
        self.limit.store(signed(bytes), Relaxed);
    }

    /// The bytes allocated and not freed since the limit was set; 0 with no
    /// limit. Only the tests read it: the handle of the worker keeps its own
    /// estimate of the worker's heap, since the count is not exact.
    #[cfg(test)]
    pub fn live(&self) -> usize {
        usize::try_from(self.live.load(Relaxed)).unwrap_or(0)
    }

    /// The limit, if one is set.
    fn limit(&self) -> Option<isize> {
        let limit = self.limit.load(Relaxed);
        (limit != NO_LIMIT).then_some(limit)
    }

    /// Counts `bytes` more, unless that would pass `limit`: checked and
    /// counted in one step, so that two threads cannot both pass it.
    fn reserve(&self, bytes: isize, limit: isize) -> bool {
        self.live
            .try_update(Relaxed, Relaxed, |live| {
                live.checked_add(bytes).filter(|&after| after <= limit)
            })
            .is_ok()
    }

    /// Counts `bytes` fewer.
    fn release(&self, bytes: isize) {
        self.live.fetch_sub(bytes, Relaxed);
    }

    /// The block that `allocate` makes for `layout`, counted, or null without
    /// calling it when the block would pass the limit.
    fn counted(&self, layout: Layout, allocate: impl FnOnce() -> *mut u8) -> *mut u8 {
        let Some(limit) = self.limit() else {
            return allocate();
        };
        let bytes = signed(layout.size());
        if !self.reserve(bytes, limit) {
            return ptr::null_mut();
        }
        let block = allocate();
        if block.is_null() {
            self.release(bytes);
        }
        block
    }
}

/// `bytes` as a count. A layout's size is at most `isize::MAX`, and a limit
/// past it is no limit.
fn signed(bytes: usize) -> isize {
    isize::try_from(bytes).unwrap_or(isize::MAX)
}

impl Default for Heap {
    fn default() -> Heap {
        Heap::new()
    }
}

// SAFETY: every call goes to `System` with the caller's arguments; the
// count only decides whether to make it.
unsafe impl GlobalAlloc for Heap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller keeps `alloc`'s contract.
        self.counted(layout, || unsafe { System.alloc(layout) })
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller keeps `alloc_zeroed`'s contract.
        self.counted(layout, || unsafe { System.alloc_zeroed(layout) })
    }

    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        // SAFETY: the caller keeps `dealloc`'s contract, and every block of
        // this heap is `System`'s.
        unsafe { System.dealloc(block, layout) };
        if self.limit().is_some() {
            self.release(signed(layout.size()));
        }
    }

    unsafe fn realloc(&self, block: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // SAFETY: the caller keeps `realloc`'s contract, and every block of
        // this heap is `System`'s.
        let resize = || unsafe { System.realloc(block, layout, new_size) };
        let Some(limit) = self.limit() else {
            return resize();
        };
        let grown = signed(new_size) - signed(layout.size());
        if grown > 0 && !self.reserve(grown, limit) {
            return ptr::null_mut();
        }
        let moved = resize();
        if moved.is_null() {
            if grown > 0 {
                self.release(grown);
            }
        } else if grown < 0 {
            self.release(-grown);
        }
        moved
    }
}

#[cfg(test)]
mod tests;
