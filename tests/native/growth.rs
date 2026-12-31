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
fn elements() {
    check(growth::triples, |x| [x as u32, (x >> 32) as u32, !x as u32]);
    check(growth::packed, |x| {
        [
            x as u16,
            (x >> 16) as u16,
            (x >> 32) as u16,
            (x >> 48) as u16,
        ]
    });
    check(growth::point, |x| (x, !x as u32));
    check(growth::record, |x| growth::Record {
        tag: x as u8,
        payload: x,
        tail: [0x1234, (x >> 16) as u16, !x as u16],
    });
    let mut blocks = Vec::new();
    let mut reference = Vec::new();
    for i in 0..65 {
        growth::block(&mut blocks, growth::Block(i));
        reference.push(growth::Block(i));
        assert!(blocks.as_ptr().is_aligned());
        assert_eq!(blocks.capacity(), reference.capacity());
        assert_eq!(blocks, reference);
    }
    let mut singles = Vec::new();
    let mut doubles = Vec::new();
    let special = [
        0,
        0x8000000000000000,
        0x7ff000007f800000,
        0xfff00000ff800000,
        0x7ff812347fc05678,
        0x7ff000017f800001,
        0x80000000,
    ];
    let bits: Vec<u64> = special
        .into_iter()
        .chain((0..16384u64).map(|x| x.wrapping_mul(0x9e3779b97f4a7c15)))
        .collect();
    for &x in &bits {
        growth::single(&mut singles, f32::from_bits(x as u32));
        growth::double(&mut doubles, f64::from_bits(x));
    }
    assert_eq!(singles.len(), bits.len());
    assert_eq!(doubles.len(), bits.len());
    for (i, x) in bits.into_iter().enumerate() {
        assert_eq!(singles[i].to_bits(), x as u32);
        assert_eq!(doubles[i].to_bits(), x);
    }
}
fn flow() {
    for i in 0..65536u64 {
        let mut a = Vec::with_capacity((i % 9) as usize);
        let mut b = Vec::with_capacity((i % 5) as usize);
        let mut left = Vec::with_capacity(a.capacity());
        let mut right = Vec::with_capacity(b.capacity());
        let x = i.wrapping_mul(0x9e3779b97f4a7c15);
        growth::pair(&mut a, x, !x);
        left.push(x);
        left.push(!x);
        let pick = i % 2 == 0;
        growth::branch(&mut a, &mut b, x, pick);
        if pick {
            right.push(x)
        } else {
            left.push(x)
        }
        left.push(77);
        let n = i % 67;
        for j in (1..=n).rev() {
            left.push(j);
        }
        assert_eq!(growth::countdown(&mut a, n), left.len());
        assert_eq!(
            (a.capacity(), b.capacity()),
            (left.capacity(), right.capacity())
        );
        assert_eq!(a, left);
        assert_eq!(b, right);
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
    flow();
    elements();
    println!("65536 integer pushes, 65536 flow cases, 65536 aggregate pushes, aligned blocks, float bits and failed reallocation passed");
}
