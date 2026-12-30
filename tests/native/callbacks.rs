use std::panic::catch_unwind;
use std::sync::atomic::{AtomicUsize, Ordering};
static DROPS: AtomicUsize = AtomicUsize::new(0);
struct Guard;
impl Drop for Guard {
    fn drop(&mut self) {
        DROPS.fetch_add(1, Ordering::Relaxed);
    }
}
fn mix(a: u64, b: u64, c: u64, d: u64) -> u64 {
    a.rotate_left(11) ^ b.wrapping_mul(37) ^ c.rotate_right(7) ^ d
}
fn derive(x: u32) -> u32 {
    x.rotate_left(5) ^ 0xfeed3210
}
fn step(a: u64, b: u64) -> u64 {
    a.wrapping_mul(17).wrapping_add(b)
}
struct Scale(u64);
impl callbacks::Transform for Scale {
    fn apply(&self, x: u64) -> u64 {
        x.wrapping_mul(self.0)
    }
    fn bias(&self) -> u64 {
        self.0
    }
}
struct Offset(u64);
impl callbacks::Transform for Offset {
    fn apply(&self, x: u64) -> u64 {
        if x == u64::MAX {
            panic!("virtual call failed")
        }
        x.wrapping_add(self.0)
    }
    fn bias(&self) -> u64 {
        self.0
    }
}
fn reference(x: u64, n: u32) -> u64 {
    let mut acc = (x + 17 * n as u64) / 3;
    for i in 0..n {
        acc ^= x + 17 * i as u64;
    }
    acc.wrapping_add(1)
}
fn main() {
    for i in 0..65536u32 {
        let x = i as u64 * 0x12481234;
        let y = !x;
        let (op, expected): (&dyn callbacks::Transform, u64) = if i % 2 == 0 {
            (&Scale(5), x.wrapping_mul(5) ^ 5)
        } else {
            (&Offset(7), x.wrapping_add(7) ^ 7)
        };
        assert_eq!(callbacks::dispatch(op, x), expected);
        let z = x.rotate_left(23);
        let n = i % 13;
        assert_eq!(callbacks::start(x, n), reference(x, n));
        assert_eq!(
            callbacks::fold(step, x, n, z),
            (0..n).fold(x, |a, _| step(a, z))
        );
        assert_eq!(
            callbacks::twice(derive, i),
            derive(derive(i)).wrapping_add(i)
        );
        assert_eq!(
            callbacks::mix(mix, x, y, z),
            mix(x, y, z, 0x123456789abcdef0) ^ x ^ y ^ z
        );
        assert_eq!(
            callbacks::checked(|j| j % 2, &[i, !i], i as usize),
            if i % 2 == 0 { i } else { !i }
        );
    }
    let first = catch_unwind(|| {
        let _guard = Guard;
        callbacks::twice(|_| panic!("callback failed"), 77)
    });
    assert_eq!(
        first.unwrap_err().downcast_ref::<&str>(),
        Some(&"callback failed")
    );
    let second = catch_unwind(|| {
        let _guard = Guard;
        callbacks::checked(|x| x + 1, &[33], 0)
    });
    assert!(second.is_err());
    let third = catch_unwind(|| {
        let _guard = Guard;
        callbacks::dispatch(&Offset(1), u64::MAX)
    });
    assert_eq!(
        third.unwrap_err().downcast_ref::<&str>(),
        Some(&"virtual call failed")
    );
    let fourth = catch_unwind(|| {
        let _guard = Guard;
        callbacks::nested(7, 64, 0)
    });
    assert!(fourth.is_err());
    assert_eq!(DROPS.load(Ordering::Relaxed), 4);
    println!("65536 callback, virtual and recursive cases, four caught panics and four guard drops passed");
}
