//! The heap limit, on heaps of the tests' own: the process's [`HEAP`] is
//! shared by every test and is never limited here.

use super::*;

/// A layout of `bytes` bytes, aligned as a `u64`.
fn bytes(bytes: usize) -> Layout {
    Layout::from_size_align(bytes, 8).unwrap()
}

#[test]
fn with_no_limit_every_call_passes_and_nothing_is_counted() {
    let heap = Heap::new();
    // SAFETY: each block is freed once with the layout it was made with.
    unsafe {
        let block = heap.alloc(bytes(4096));
        assert!(!block.is_null());
        assert_eq!(heap.live(), 0);
        let block = heap.realloc(block, bytes(4096), 8192);
        assert!(!block.is_null());
        assert_eq!(heap.live(), 0);
        heap.dealloc(block, bytes(8192));
    }
    assert_eq!(heap.live(), 0);
}

#[test]
fn an_allocation_that_would_pass_the_limit_is_refused() {
    let heap = Heap::new();
    heap.set_limit(1000);
    // SAFETY: each block is freed once with the layout it was made with.
    unsafe {
        let first = heap.alloc(bytes(600));
        assert!(!first.is_null());
        assert_eq!(heap.live(), 600);
        assert!(heap.alloc(bytes(600)).is_null(), "600 more pass the limit");
        assert_eq!(heap.live(), 600, "a refused allocation counts nothing");
        let second = heap.alloc(bytes(400));
        assert!(!second.is_null(), "up to the limit itself is allowed");
        assert_eq!(heap.live(), 1000);
        heap.dealloc(first, bytes(600));
        heap.dealloc(second, bytes(400));
    }
    assert_eq!(heap.live(), 0);
}

#[test]
fn a_request_past_the_limit_is_refused_by_the_limit() {
    let heap = Heap::new();
    heap.set_limit(1 << 20);
    // SAFETY: the block is never made.
    let block = unsafe { heap.alloc(bytes(isize::MAX as usize - 7)) };
    assert!(block.is_null());
    assert_eq!(heap.live(), 0);
}

#[test]
fn a_block_the_system_refuses_is_not_counted() {
    let heap = Heap::new();
    heap.set_limit(usize::MAX);
    let huge = isize::MAX as usize - 7;
    // SAFETY: the huge blocks are never made; the small one is freed once
    // with the layout it was made with.
    unsafe {
        assert!(heap.alloc(bytes(huge)).is_null(), "the system refuses it");
        assert_eq!(heap.live(), 0, "a block the system refused is given back");
        assert!(heap.alloc_zeroed(bytes(huge)).is_null());
        assert_eq!(heap.live(), 0);
        let block = heap.alloc(bytes(64));
        assert!(heap.realloc(block, bytes(64), huge).is_null());
        assert_eq!(heap.live(), 64, "a growth the system refused is given back");
        heap.dealloc(block, bytes(64));
    }
    assert_eq!(heap.live(), 0);
}

#[test]
fn a_limit_past_isize_max_counts_and_refuses_nothing_it_can_be_asked() {
    assert_eq!(signed(usize::MAX), isize::MAX);
    assert_eq!(signed(4096), 4096);
    let heap = Heap::new();
    heap.set_limit(usize::MAX);
    // SAFETY: the block is freed once with the layout it was made with.
    unsafe {
        let block = heap.alloc(bytes(4096));
        assert!(!block.is_null());
        assert_eq!(heap.live(), 4096, "the limit is set, so the heap counts");
        heap.dealloc(block, bytes(4096));
    }
}

#[test]
fn alloc_zeroed_is_counted_and_refused_too() {
    let heap = Heap::new();
    heap.set_limit(1000);
    // SAFETY: the block is freed once with the layout it was made with,
    // and read only within it.
    unsafe {
        let block = heap.alloc_zeroed(bytes(800));
        assert!(!block.is_null());
        assert!(
            std::slice::from_raw_parts(block, 800)
                .iter()
                .all(|&b| b == 0)
        );
        assert_eq!(heap.live(), 800);
        assert!(heap.alloc_zeroed(bytes(400)).is_null());
        assert_eq!(heap.live(), 800);
        heap.dealloc(block, bytes(800));
    }
    assert_eq!(heap.live(), 0);
}

#[test]
fn realloc_that_grows_past_the_limit_is_refused_and_keeps_the_block() {
    let heap = Heap::new();
    heap.set_limit(1000);
    // SAFETY: each block is freed once with the layout it was made with,
    // and written and read only within it.
    unsafe {
        let block = heap.alloc(bytes(600));
        block.write_bytes(7, 600);
        assert!(heap.realloc(block, bytes(600), 1200).is_null());
        assert_eq!(heap.live(), 600, "a refused growth counts nothing");
        assert!(
            std::slice::from_raw_parts(block, 600)
                .iter()
                .all(|&b| b == 7)
        );
        let block = heap.realloc(block, bytes(600), 900);
        assert!(!block.is_null(), "a growth within the limit is allowed");
        assert_eq!(heap.live(), 900);
        let block = heap.realloc(block, bytes(900), 100);
        assert!(!block.is_null());
        assert_eq!(heap.live(), 100, "a shrink gives the rest back");
        heap.dealloc(block, bytes(100));
    }
    assert_eq!(heap.live(), 0);
}

#[test]
fn a_block_made_before_the_limit_is_freed_without_wrapping_the_count() {
    let heap = Heap::new();
    // SAFETY: each block is freed once with the layout it was made with.
    unsafe {
        let early = heap.alloc(bytes(600));
        heap.set_limit(1000);
        heap.dealloc(early, bytes(600));
        assert_eq!(heap.live(), 0, "the count does not go below zero");
        let block = heap.alloc(bytes(1000));
        assert!(
            !block.is_null(),
            "the earlier free leaves the limit's room as it was or more"
        );
        heap.dealloc(block, bytes(1000));
    }
}

#[test]
fn threads_that_ask_at_once_cannot_pass_the_limit_together() {
    let heap = Heap::new();
    heap.set_limit(1000);
    let made: Vec<usize> = std::thread::scope(|scope| {
        let asks: Vec<_> = (0..8)
            // SAFETY: the block is freed below, with this layout.
            .map(|_| scope.spawn(|| unsafe { heap.alloc(bytes(600)) } as usize))
            .collect();
        asks.into_iter().map(|ask| ask.join().unwrap()).collect()
    });
    let blocks: Vec<usize> = made.into_iter().filter(|&block| block != 0).collect();
    assert_eq!(blocks.len(), 1, "one of eight blocks of 600 fits in 1000");
    assert_eq!(heap.live(), 600);
    for block in blocks {
        // SAFETY: made above with this layout, freed once.
        unsafe { heap.dealloc(block as *mut u8, bytes(600)) };
    }
    assert_eq!(heap.live(), 0);
}
