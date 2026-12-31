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
// Record without allocating from inside GlobalAlloc.
static RECORD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static LOG: [AtomicUsize; 16] = [const { AtomicUsize::new(0) }; 16];
static USED: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Audit {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        if RECORD.load(Relaxed) {
            if let Some(slot) = LOG.get(USED.fetch_add(1, Relaxed)) {
                slot.store(p as usize, Relaxed);
            }
        }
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
fn ordered<R>(expected: &[usize], f: impl FnOnce() -> R) -> R {
    USED.store(0, Relaxed);
    RECORD.store(true, Relaxed);
    let result = f();
    RECORD.store(false, Relaxed);
    assert_eq!(USED.load(Relaxed), expected.len());
    for (i, &address) in expected.iter().enumerate() {
        assert_eq!(LOG[i].load(Relaxed), address);
    }
    result
}
fn strings(text: &str) -> Vec<String> {
    let mut v = Vec::with_capacity(7);
    v.extend([text.to_owned(), String::new(), String::with_capacity(29)]);
    v
}
fn addresses(v: &Vec<String>) -> [usize; 3] {
    [
        v[0].as_ptr() as usize,
        v[2].as_ptr() as usize,
        v.as_ptr() as usize,
    ]
}
fn main() {
    ordered(&[], || nested(Vec::new()));
    let reserved = Vec::with_capacity(8);
    ordered(&[reserved.as_ptr() as usize], || nested(reserved));
    let tree = vec![strings("one"), Vec::new(), strings("はくあ")];
    let mut order = addresses(&tree[0]).to_vec();
    order.extend(addresses(&tree[2]));
    order.push(tree.as_ptr() as usize);
    ordered(&order, || deep(tree));
    check(Vec::new(), discard);
    discard_text(String::new());
    check(vec![(); 65536], discard_units);
    for i in 0..65536usize {
        let n = i % 31 + 1;
        let vv = vec![vec![42; n], Vec::new(), Vec::with_capacity(n)];
        ordered(
            &[
                vv[0].as_ptr() as usize,
                vv[2].as_ptr() as usize,
                vv.as_ptr() as usize,
            ],
            || nested(vv),
        );
        let (a, b) = (strings("left"), strings("right"));
        let pick = i % 2 == 0;
        let (keep, discarded) = if pick { (&a, &b) } else { (&b, &a) };
        let expected = addresses(keep);
        let kept = ordered(&addresses(discarded), || choose_strings(a, b, pick));
        assert_eq!(addresses(&kept), expected);
        assert_eq!(kept[0], if pick { "left" } else { "right" });
        ordered(&expected, || drop(kept));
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
