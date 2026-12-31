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
pub fn watch(ptrs: &[usize]) {
    COUNT.store(0, Relaxed);
    for (i, &ptr) in ptrs.iter().enumerate() {
        ORDER[i].store(0, Relaxed);
        WATCH[i].store(ptr, Relaxed);
    }
}
pub fn check(n: usize) {
    assert_eq!(COUNT.load(Relaxed), n);
    for (i, v) in ORDER.iter().take(n).enumerate() {
        assert_eq!(v.load(Relaxed), i + 1);
    }
}
