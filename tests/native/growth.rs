#![feature(alloc_error_hook)]
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
struct Audit;
#[global_allocator]
static GLOBAL: Audit = Audit;
static FAIL: AtomicBool = AtomicBool::new(false);
unsafe impl GlobalAlloc for Audit {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        if FAIL.load(Relaxed) && l.size() == 40 && l.align() == 8 && n == 80 {
            return std::ptr::null_mut();
        }
        unsafe { System.realloc(p, l, n) }
    }
}
fn check<T: Copy + Eq + std::fmt::Debug>(push: fn(&mut Vec<T>, T), value: fn(u64) -> T) {
    for initial in 0..16 {
        let mut v = Vec::with_capacity(initial);
        let mut expected = Vec::with_capacity(initial);
        for i in 0..1024u64 {
            let x = value(i.wrapping_mul(0x9e3779b97f4a7c15) ^ u64::MAX);
            let old = v.as_ptr();
            let spare = v.len() < v.capacity();
            push(&mut v, x);
            expected.push(x);
            assert_eq!(v.capacity(), expected.capacity());
            assert_eq!(v, expected);
            if spare {
                assert_eq!(old, v.as_ptr());
            }
        }
    }
}
fn main() {
    if std::env::args().nth(1).as_deref() == Some("fail") {
        std::alloc::set_alloc_error_hook(|l| {
            std::process::exit(if l.size() == 80 && l.align() == 8 {
                75
            } else {
                76
            })
        });
        let mut v = vec![5u64; 5];
        FAIL.store(true, Relaxed);
        growth::wide(&mut v, 6);
        panic!("expected allocation failure");
    }
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .arg("fail")
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(75));
    check(growth::byte, |x| x as u8);
    check(growth::short, |x| x as i16);
    check(growth::word, |x| x as u32);
    check(growth::wide, |x| x);
    println!("65536 vector pushes and failed reallocation passed");
}
