use push_many::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

struct Audit;
#[global_allocator]
static ALLOCATOR: Audit = Audit;
// Only watch the owners under test. The panic runtime can allocate too.
static WATCH: [AtomicUsize; 5] = [const { AtomicUsize::new(0) }; 5];
static ORDER: [AtomicUsize; 5] = [const { AtomicUsize::new(0) }; 5];
static COUNT: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Audit {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        for (i, w) in WATCH.iter().enumerate() {
            if w.compare_exchange(p as usize, 0, Relaxed, Relaxed).is_ok() {
                ORDER[i].store(COUNT.fetch_add(1, Relaxed) + 1, Relaxed);
            }
        }
        unsafe { System.dealloc(p, l) }
    }
}
fn watch(ptrs: &[usize]) {
    COUNT.store(0, Relaxed);
    for (i, &ptr) in ptrs.iter().enumerate() {
        ORDER[i].store(0, Relaxed);
        WATCH[i].store(ptr, Relaxed);
    }
}
fn check(n: usize) {
    assert_eq!(COUNT.load(Relaxed), n);
    for (i, v) in ORDER.iter().take(n).enumerate() {
        assert_eq!(v.load(Relaxed), i + 1);
    }
}
fn main() {
    std::panic::set_hook(Box::new(|_| {}));
    for len in [0, usize::MAX - 1, usize::MAX] {
        let mut v = Vec::<()>::new();
        // Unit values occupy no bytes and always have a valid representation.
        unsafe { v.set_len(len) };
        let a = String::from("one");
        let b = vec![2u64; 7];
        let c = vec![String::from("three"), String::from("four")];
        watch(&[
            c[0].as_ptr() as usize,
            c[1].as_ptr() as usize,
            c.as_ptr() as usize,
            b.as_ptr() as usize,
            a.as_ptr() as usize,
        ]);
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| many(&mut v, a, b, c)));
        assert_eq!(r.is_err(), len >= usize::MAX - 1);
        assert_eq!(v.len(), len.saturating_add(2));
        check(5);
    }
    let mut out = Vec::new();
    for i in 0..65536u64 {
        let s = i.to_string();
        let ptr = s.as_ptr();
        let b = vec![i; 3];
        if i % 2 == 0 {
            watch(&[b.as_ptr() as usize]);
            pair(&mut out, s, b);
            check(1);
        } else {
            let a = String::from("live");
            watch(&[b.as_ptr() as usize, a.as_ptr() as usize]);
            last(&mut out, a, b, s);
            check(2);
        }
        assert_eq!(out.last().unwrap().as_ptr(), ptr);
    }
    for (i, s) in out.iter().enumerate() {
        assert_eq!(*s, i.to_string());
    }
    println!("65536 mixed transfers and five ordered deallocations on return and unwind passed");
}
