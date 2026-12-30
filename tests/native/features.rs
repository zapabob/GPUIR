//! Cross-crate ABI and panic checks for the GPU-built library.
use features::{apply, choose32, choose_index, replace, require, tuple, Pair};

#[cfg(panic = "unwind")]
fn failures() {
    use std::{
        cell::Cell,
        panic::{catch_unwind, AssertUnwindSafe},
    };
    struct Guard<'a>(&'a Cell<u32>);
    impl Drop for Guard<'_> {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1)
        }
    }
    let drops = Cell::new(0);
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    for index in [2, usize::MAX, 1usize << 32] {
        let mut data = [123, 456];
        let err = catch_unwind(AssertUnwindSafe(|| {
            let _guard = Guard(&drops);
            replace(&mut data, index, 777)
        }))
        .expect_err("out of bounds must panic");
        let message = err.downcast_ref::<String>().unwrap();
        assert_eq!(
            message,
            &format!("index out of bounds: the len is 2 but the index is {index}")
        );
        assert_eq!(data, [123, 456]);
    }
    let err = catch_unwind(|| require(0)).expect_err("assertion must panic");
    assert!(catch_unwind(|| features::divide(123, 0)).is_err());
    let text = err
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| err.downcast_ref::<String>().map(String::as_str));
    assert_eq!(text, Some("assertion failed: x != 0"));
    let mut dest = 456;
    assert!(catch_unwind(AssertUnwindSafe(|| features::store_validated(&mut dest, 0))).is_err());
    assert_eq!(dest, 456);
    assert_eq!(features::store_validated(&mut dest, 12), 12);
    assert_eq!(dest, 12);
    assert_eq!(drops.get(), 3);
    std::panic::set_hook(hook);
    println!("caught 6 panics; 3 caller guards dropped; failed stores left data intact");
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("bounds") {
        replace(&mut [], 0, 1);
        std::process::exit(42);
    }
    let mut a = 0u32;
    for i in 0..65536usize {
        a = a.wrapping_mul(1664525).wrapping_add(1013904223);
        let b = a.rotate_left(13);
        assert_eq!(features::maybe(a, b), (a < b).then_some(a));
        assert_eq!(features::difference(a, b), a.checked_sub(b).ok_or(b));
        assert_eq!(features::divide(a, b | 1), a / (b | 1));
        assert_eq!(choose32(a, b), a.min(b));
        let x = ((a as usize) << 32) | i;
        let y = ((b as usize) << 32) | (65535 - i);
        assert_eq!(choose_index(x, y), x.max(y));
        assert_eq!(tuple((a, b)), a.wrapping_mul(3).wrapping_add(b));
        let mut values = [a, b, 0, u32::MAX, 23, 45, 78, 9];
        let n = i % 9;
        let mut pair = Pair { left: b, right: a };
        let want = values[..n]
            .iter()
            .fold((b, a), |(s, t), v| (s.wrapping_add(*v), t ^ v));
        assert_eq!(apply(&mut pair, &values[..n]), want.0 ^ want.1);
        assert_eq!((pair.left, pair.right), want);
        let at = i % 8;
        let mut expected = values;
        let old = std::mem::replace(&mut expected[at], i as u32);
        assert_eq!(replace(&mut values, at, i as u32), old);
        assert_eq!(values, expected);
        assert_eq!(require(i as u32 + 1), i as u32 + 1);
    }
    println!("65536 generic, tuple, struct and slice inputs passed");
    #[cfg(panic = "unwind")]
    failures();
}
