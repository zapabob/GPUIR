use push_owned::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::mem::{align_of, size_of};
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
fn main() {
    let mut strings = Vec::new();
    let mut vectors = Vec::new();
    for i in 0..65536u64 {
        let s = i.to_string();
        let words = vec![i, !i];
        let ptr = s.as_ptr();
        let data = words.as_ptr();
        text(&mut strings, s);
        nested(&mut vectors, words);
        assert_eq!(strings.last().unwrap().as_ptr(), ptr);
        assert_eq!(vectors.last().unwrap().as_ptr(), data);
    }
    for i in 0..65536u64 {
        assert_eq!(strings[i as usize], i.to_string());
        assert_eq!(vectors[i as usize], [i, !i]);
    }
    let s = String::from("tracked");
    audit(s.as_ptr(), s.capacity(), || {
        text(&mut strings, s);
        assert_eq!(COUNT.load(Relaxed), 0);
        drop(strings);
    });
    let inner = vec![42u64; 17];
    audit(inner.as_ptr(), inner.capacity(), || {
        nested(&mut vectors, inner);
        assert_eq!(COUNT.load(Relaxed), 0);
        drop(vectors);
    });
    std::panic::set_hook(Box::new(|_| {}));
    for len in [0, usize::MAX] {
        let mut v = Vec::new();
        // Unit values require no storage and are always initialised.
        unsafe { v.set_len(len) };
        let s = String::from("live");
        audit(s.as_ptr(), s.capacity(), || {
            let caught =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| guarded(&mut v, s)));
            assert_eq!(caught.is_err(), len == usize::MAX);
        });
        let list = vec![String::from("first"), String::from("second")];
        audit(list[1].as_ptr(), list[1].capacity(), || {
            let caught =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| guard2(&mut v, list)));
            assert_eq!(caught.is_err(), len == usize::MAX);
        });
        assert_eq!(v.len(), len.saturating_add(2));
    }
    println!("65536 owned pairs and normal and unwind drops passed");
}
