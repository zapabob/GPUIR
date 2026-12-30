use std::panic::{catch_unwind, AssertUnwindSafe};
fn main() {
    let mut drops = 0;
    for n in 1..=65536u32 {
        let x = n.wrapping_mul(0x9e3779b1);
        let mask = (1..=11).fold(0, |acc, i| acc ^ x.wrapping_add(i));
        assert_eq!(spills::leaf(x), x ^ mask);
        assert_eq!(spills::divide(x), (1000 / x) ^ mask);
        assert_eq!(spills::callback(x, |v| !v, &mut drops), !x ^ mask);
        assert_eq!(drops, n);
        let a = (x as u128).wrapping_mul(0xd90f13c7b52d9459_87f89248b5624587);
        let b = a.rotate_left(53);
        let c = !a;
        let m = (1..=10).fold(0, |acc, i| acc ^ a.wrapping_add(i));
        let divisor = if n & 1 == 0 { n as i128 } else { -(n as i128) };
        assert_eq!(
            spills::signed(a as i128, divisor),
            (a as i128 / divisor) ^ m as i128
        );
        assert_eq!(
            spills::mixed(a, x as u64, b, c),
            b.wrapping_add(c) ^ x as u128 ^ m
        );
    }
    assert!(catch_unwind(|| spills::divide(0)).is_err());
    assert!(catch_unwind(AssertUnwindSafe(|| spills::callback(
        1,
        |_| panic!("callback"),
        &mut drops
    )))
    .is_err());
    assert_eq!(drops, 65537);
    assert!(catch_unwind(|| spills::signed(17, 0)).is_err());
    assert!(catch_unwind(|| spills::signed(i128::MIN, -1)).is_err());
    println!("65536 spill cases and four unwinds passed");
}
