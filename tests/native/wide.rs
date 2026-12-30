fn check(a: u128, b: u128) {
    assert_eq!(wide::product(a, b), a.wrapping_mul(b));
    assert_eq!(
        wide::signed_product(a as i128, b as i128),
        (a as i128).wrapping_mul(b as i128)
    );
    assert_eq!(
        wide::scale(a),
        a.wrapping_mul(0x123456789abcdef0fedcba9876543211)
    );
    assert_eq!(wide::high(a), a >> 64);
    check_shift(a, b as u32);
    assert_eq!(wide::add(a, b), a.wrapping_add(b));
    assert_eq!(wide::sub(a, b), a.wrapping_sub(b));
    assert_eq!(wide::and(a, b), a & b);
    assert_eq!(wide::or(a, b), a | b);
    assert_eq!(wide::xor(a, b), a ^ b);
    assert_eq!(wide::mask(a), a ^ 0xfedcba98765432100123456789abcdef);
    assert_eq!(
        wide::signed(a as i128, b as i128),
        (a as i128).wrapping_add(b as i128)
    );
}
fn check_shift(a: u128, count: u32) {
    assert_eq!(wide::left(a, count), a.wrapping_shl(count));
    assert_eq!(wide::right(a, count), a.wrapping_shr(count));
    assert_eq!(
        wide::arithmetic(a as i128, count),
        (a as i128).wrapping_shr(count)
    );
}
fn main() {
    let edges = [
        0,
        1,
        u64::MAX as u128,
        1 << 64,
        i128::MAX as u128,
        1 << 127,
        u128::MAX,
    ];
    for a in edges {
        for count in 0..=256 {
            check_shift(a, count);
        }
        check_shift(a, u32::MAX);
        for b in edges {
            check(a, b);
        }
    }
    let mut x = 1u128;
    for _ in 0..65536 {
        let a = x;
        x = x
            .wrapping_mul(0x123456789abcdef0fedcba9876543211)
            .wrapping_add(12345);
        check(a, x);
    }
    println!("65536 wide integer pairs and 49 boundary pairs passed");
}
