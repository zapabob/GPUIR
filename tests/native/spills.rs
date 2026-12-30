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
    }
    assert!(catch_unwind(|| spills::divide(0)).is_err());
    assert!(catch_unwind(AssertUnwindSafe(|| spills::callback(
        1,
        |_| panic!("callback"),
        &mut drops
    )))
    .is_err());
    assert_eq!(drops, 65537);
    println!("65536 spill cases and two unwinds passed");
}
