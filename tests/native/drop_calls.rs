use drop_calls::*;
use std::panic::{catch_unwind, AssertUnwindSafe};

fn expected(x: u64, y: u64) -> u64 {
    if x & 1 == 0 {
        x.wrapping_add(y)
    } else {
        x.wrapping_mul(3).wrapping_add(7)
    }
}
fn check((a, b): (u64, u64)) -> (u64, u64) {
    let next = expected(a, b);
    (next, expected(b, next))
}
fn fail() {
    panic!("callback panic")
}
fn main() {
    let mut values: Vec<_> = (0..65536u64)
        .map(|n| (n.wrapping_mul(0x9e3779b97f4a7c15), !n))
        .collect();
    let before = values.clone();
    consume(values.iter_mut().map(|(a, b)| Pair(a, b)).collect());
    for (actual, original) in values.into_iter().zip(before) {
        assert_eq!(actual, check(original));
    }
    std::panic::set_hook(Box::new(|_| {}));
    for len in [0, usize::MAX] {
        let mut dst = Vec::<()>::new();
        // Every unit is initialised without writing storage.
        unsafe { dst.set_len(len) }
        let mut data = [(1, 4), (2, 5), (u64::MAX, 1 << 48)];
        let want = data.map(check);
        let live = data.iter_mut().map(|(a, b)| Pair(a, b)).collect();
        let r = catch_unwind(AssertUnwindSafe(|| guarded(&mut dst, live)));
        assert_eq!(r.is_err(), len == usize::MAX);
        assert_eq!(dst.len(), len.saturating_add(1));
        assert_eq!(data, want);
    }
    for start in [0, 1, 1 << 55, u64::MAX] {
        for panic in [false, true] {
            let mut value = start;
            let f: fn() = if panic { fail } else { || {} };
            let r = catch_unwind(AssertUnwindSafe(|| apply(&mut value, f)));
            assert_eq!(r.is_err(), panic);
            assert_eq!(value, expected(start, 13));
        }
    }
    println!("65536 nested destructor calls, two vector paths and eight stack paths passed");
}
