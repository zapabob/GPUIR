use release_buffers::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

struct Audit;
#[global_allocator]
static ALLOCATOR: Audit = Audit;
static WATCH: AtomicUsize = AtomicUsize::new(0);
static SIZE: AtomicUsize = AtomicUsize::new(0);
static ALIGN: AtomicUsize = AtomicUsize::new(0);
static COUNT: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Audit {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        if p as usize == WATCH.load(Relaxed) {
            SIZE.store(l.size(), Relaxed);
            ALIGN.store(l.align(), Relaxed);
            COUNT.fetch_add(1, Relaxed);
        }
        unsafe { System.dealloc(p, l) }
    }
}
fn audit<T>(ptr: *const T, cap: usize, release: impl FnOnce()) {
    COUNT.store(0, Relaxed);
    WATCH.store(ptr as usize, Relaxed);
    release();
    WATCH.store(0, Relaxed);
    let bytes = cap * size_of::<T>();
    assert_eq!(COUNT.load(Relaxed), usize::from(bytes != 0));
    if bytes != 0 {
        assert_eq!(SIZE.load(Relaxed), bytes);
        assert_eq!(ALIGN.load(Relaxed), align_of::<T>());
    }
}
fn check<T>(v: Vec<T>, release: fn(Vec<T>)) {
    audit(v.as_ptr(), v.capacity(), || release(v));
}
fn main() {
    check(Vec::new(), discard);
    discard_text(String::new());
    check(vec![(); 65536], discard_units);
    for i in 0..65536usize {
        let n = i % 31 + 1;
        check(Vec::with_capacity(n), discard);
        let numbers = vec![17u64; n];
        audit(numbers.as_ptr(), numbers.capacity(), || {
            assert_eq!(consume(numbers, u64::MAX - i as u64), u64::MAX - i as u64);
        });
        let mut triples = Vec::with_capacity(n);
        triples.push([1, 2, 3]);
        check(triples, discard_triples);
        check(Vec::with_capacity(n), discard_aligned);
        let s = String::with_capacity(n);
        audit(s.as_ptr(), s.capacity(), || discard_text(s));
        let a = String::from("はくあ");
        let b = String::from("other");
        let first = i % 2 == 0;
        let (keep, lose) = if first { (&a, &b) } else { (&b, &a) };
        let ptr = keep.as_ptr();
        let mut result = None;
        audit(lose.as_ptr(), lose.capacity(), || {
            result = Some(choose(a, b, first))
        });
        let s = result.unwrap();
        assert_eq!(s.as_ptr(), ptr);
        assert_eq!(s, if first { "はくあ" } else { "other" });
    }
    println!("65536 buffer release cases passed");
}
