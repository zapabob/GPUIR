use drop_flow::*;
use std::panic::{catch_unwind, AssertUnwindSafe};

fn expected(mut x: u64, count: u32, factor: u64) -> u64 {
    for _ in 0..count {
        x = if x & 1 == 0 {
            x.wrapping_add(factor)
        } else {
            x.wrapping_mul(3).wrapping_add(1)
        };
    }
    x
}
fn fail() {
    panic!("caller panic")
}
fn main() {
    std::panic::set_hook(Box::new(|_| {}));
    let mut data: Vec<_> = (0..65536u64)
        .map(|i| i.wrapping_mul(0x9e3779b97f4a7c15))
        .collect();
    let original = data.clone();
    let steps = data
        .iter_mut()
        .enumerate()
        .map(|(i, value)| Step {
            count: (i % 23) as u32,
            value,
            factor: (i as u64) << 33 | 7,
        })
        .collect();
    run(steps);
    for (i, &x) in original.iter().enumerate() {
        assert_eq!(data[i], expected(x, (i % 23) as u32, (i as u64) << 33 | 7));
    }
    for len in [0, usize::MAX] {
        let mut dst = Vec::<()>::new();
        // Every zero-sized unit is valid without initialising any bytes.
        unsafe { dst.set_len(len) }
        let mut a = [1u64, 2, 3, u64::MAX];
        let old = a;
        let steps = a
            .iter_mut()
            .map(|value| Step {
                count: 11,
                value,
                factor: 0x100000007,
            })
            .collect();
        let r = catch_unwind(AssertUnwindSafe(|| guarded(&mut dst, steps)));
        assert_eq!(r.is_err(), len == usize::MAX);
        assert_eq!(dst.len(), len.saturating_add(1));
        assert_eq!(a, old.map(|x| expected(x, 11, 0x100000007)));
    }
    for (start, want) in [(0, 42), (1, 7), (2, 0x55555557), (u32::MAX, 0xaaaaaaaa)] {
        for panic in [false, true] {
            let mut value = start;
            let f: fn() = if panic { fail } else { || {} };
            let result = catch_unwind(AssertUnwindSafe(|| apply(&mut value, f)));
            assert_eq!(result.is_err(), panic);
            assert_eq!(value, want);
        }
    }
    println!("65536 looping drops, two vector paths and eight guard paths passed");
}
