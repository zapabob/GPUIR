use std::alloc::{GlobalAlloc, Layout, System};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use zero_size::*;

struct Count;
#[global_allocator]
static GLOBAL: Count = Count;
static ALLOC: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Count {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        ALLOC.fetch_add(1, Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) }
    }
}
fn main() {
    let before = ALLOC.load(Relaxed);
    let mut x = units(usize::MAX);
    let mut y = markers(usize::MAX);
    assert_eq!((x.capacity(), y.capacity()), (usize::MAX, usize::MAX));
    assert!(y.as_ptr().is_aligned());
    let ptr = y.as_ptr();
    let mut expected = 0;
    for i in 0..65536usize {
        append(&mut x);
        aligned(&mut y, Marker);
        expected += 1 + i % 9;
        assert_eq!(many(&mut x, i % 9), expected);
        assert_eq!(y.len(), i + 1);
        assert_eq!(y.as_ptr(), ptr);
    }
    // Both types are inhabited and have no bytes to initialise. Their
    // declared capacity permits constructing the boundary without a long loop.
    unsafe {
        x.set_len(usize::MAX - 1);
        y.set_len(usize::MAX - 1);
    }
    append(&mut x);
    aligned(&mut y, Marker);
    assert_eq!(x.len(), usize::MAX);
    assert_eq!(y.len(), usize::MAX);
    assert_eq!(ALLOC.load(Relaxed), before);
    std::panic::set_hook(Box::new(|_| {}));
    assert!(catch_unwind(AssertUnwindSafe(|| append(&mut x))).is_err());
    assert!(catch_unwind(AssertUnwindSafe(|| aligned(&mut y, Marker))).is_err());
    assert_eq!(x.len(), usize::MAX);
    assert_eq!(y.len(), usize::MAX);
    assert_eq!(y.as_ptr(), ptr);
    unsafe {
        x.set_len(usize::MAX - 2);
    }
    assert!(catch_unwind(AssertUnwindSafe(|| many(&mut x, 3))).is_err());
    assert_eq!(x.len(), usize::MAX);
    println!("65536 zero-sized cases, no allocations and three overflow panics passed");
}
