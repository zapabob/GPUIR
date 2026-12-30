#![feature(alloc_error_hook)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

struct Counting;
#[global_allocator]
static ALLOCATOR: Counting = Counting;
static ALLOCS: AtomicUsize = AtomicUsize::new(0);
static FREES: AtomicUsize = AtomicUsize::new(0);
static FAIL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

// Delegate unchanged to System and count only the distinctive aligned test layout.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if FAIL.load(Relaxed) && layout.size() == 768 && layout.align() == 256 {
            return std::ptr::null_mut();
        }
        if layout.size() == 768 && layout.align() == 256 {
            ALLOCS.fetch_add(1, Relaxed);
        }
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if layout.size() == 768 && layout.align() == 256 {
            FREES.fetch_add(1, Relaxed);
        }
        unsafe { System.dealloc(ptr, layout) }
    }
}

fn check<T>(mut v: Vec<T>, n: usize, item: T) {
    assert!(v.is_empty());
    assert_eq!(v.capacity(), n);
    assert!(v.as_ptr().is_aligned());
    if n == 0 {
        let empty = Vec::<T>::new();
        assert_eq!(v.as_ptr(), empty.as_ptr());
    }
    let ptr = v.as_ptr();
    v.push(item);
    if n != 0 {
        assert_eq!(v.as_ptr(), ptr);
    }
    assert_eq!(v.len(), 1);
}

fn main() {
    // A real null return must reach Rust's allocation error hook with the
    // original layout. Isolate this diverging path from the rest of the test.
    if std::env::args().nth(1).as_deref() == Some("fail-allocation") {
        std::alloc::set_alloc_error_hook(|layout| {
            std::process::exit(if layout.size() == 768 && layout.align() == 256 {
                73
            } else {
                74
            });
        });
        FAIL.store(true, Relaxed);
        std::mem::forget(capacity::aligned(3));
        panic!("allocation unexpectedly succeeded");
    }
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .arg("fail-allocation")
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(73));
    let a = ALLOCS.load(Relaxed);
    let f = FREES.load(Relaxed);
    check(capacity::aligned(3), 3, capacity::Aligned(42));
    assert_eq!(ALLOCS.load(Relaxed) - a, 1);
    assert_eq!(FREES.load(Relaxed) - f, 1);
    check(capacity::fixed(), 4, 9);
    for i in 0..16384 {
        let n = i % 129;
        check(capacity::bytes(n), n, 7);
        check(capacity::words(n), n, 3);
        check(capacity::triples(n), n, [1, 2, 3]);
        check(capacity::aligned(n), n, capacity::Aligned(i as u64));
    }
    std::panic::set_hook(Box::new(|_| {}));
    assert!(std::panic::catch_unwind(|| capacity::bytes(usize::MAX)).is_err());
    assert!(std::panic::catch_unwind(|| capacity::words(isize::MAX as usize / 8 + 1)).is_err());
    assert!(std::panic::catch_unwind(|| capacity::triples(isize::MAX as usize / 12 + 1)).is_err());
    assert!(std::panic::catch_unwind(|| capacity::aligned(usize::MAX)).is_err());
    println!("65536 capacity cases, global allocator and four overflow panics passed");
}
