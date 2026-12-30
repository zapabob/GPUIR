use records::*;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Mutex;
static FAILURES: Mutex<Vec<(String, u32, String)>> = Mutex::new(Vec::new());
fn main() {
    let mut seed = 7u32;
    for n in 0..65536u32 {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let mut data = [seed, n, 0, u32::MAX, 17, 31, 55];
        let mut pair = Pair {
            left: n,
            right: seed,
        };
        let len = n as usize % 8;
        let mut a = n;
        let mut b = seed;
        for &x in &data[..len] {
            a = a.wrapping_add(x);
            b ^= x;
        }
        assert_eq!(apply(&mut pair, &data[..len]), a ^ b);
        assert_eq!((pair.left, pair.right), (a, b));
        let mut counts = Counts {
            odd: n,
            total: u64::MAX,
            even: seed,
        };
        let total = u64::MAX.wrapping_add(n.wrapping_add(a) as u64 + (seed ^ b) as u64);
        assert_eq!(record(&mut counts, a, b), total);
        assert_eq!(
            (counts.odd, counts.even, counts.total),
            (n.wrapping_add(a), seed ^ b, total)
        );
        let i = n as usize % data.len();
        let mut expected = data;
        let old = std::mem::replace(&mut expected[i], a);
        assert_eq!(replace(&mut data, i, a), old);
        assert_eq!(data, expected);
        assert_eq!(divide(seed, n + 1), seed / (n + 1));
        assert_eq!(modulo(total, seed as u64 + 1), total % (seed as u64 + 1));
    }
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|info| {
        let loc = info.location().unwrap();
        FAILURES
            .lock()
            .unwrap()
            .push((loc.file().to_owned(), loc.line(), format!("{info}")));
    }));
    let mut data = [3u32, 5u32];
    let mut trapped = Vec::new();
    for index in [2, usize::MAX, 1usize << 32] {
        trapped.push(catch_unwind(AssertUnwindSafe(|| replace(&mut data, index, 99))).is_err());
    }
    trapped.push(catch_unwind(|| divide(11, 0)).is_err());
    trapped.push(catch_unwind(|| modulo(11, 0)).is_err());
    std::panic::set_hook(hook);
    assert_eq!(data, [3, 5]);
    assert_eq!(trapped, [true; 5]);
    let failures = FAILURES.lock().unwrap();
    assert_eq!(failures.len(), 5);
    for (id, (file, line, msg)) in failures.iter().enumerate() {
        assert!(
            file.ends_with(if id < 3 { "array_ops.rs" } else { "records.rs" }),
            "{msg}"
        );
        assert!(*line > 0);
        assert!(
            msg.contains(
                [
                    "index out of bounds",
                    "index out of bounds",
                    "index out of bounds",
                    "divide by zero",
                    "remainder"
                ][id]
            ),
            "{msg}"
        );
    }
    println!("65536 record and slice cases plus five caught Rust panics passed");
}
