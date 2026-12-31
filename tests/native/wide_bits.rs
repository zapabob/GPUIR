macro_rules! check {
    ($module:ident,$t:ty) => {{
        use wide_bits::$module as w;
        let compare = |a: $t, b: $t, k: u32| {
            assert_eq!(w::left(a, k), a.rotate_left(k), "left {a} {k}");
            assert_eq!(w::right(a, k), a.rotate_right(k), "right {a} {k}");
            assert_eq!(w::swap(a), a.swap_bytes());
            assert_eq!(w::reverse(a), a.reverse_bits());
            assert_eq!(w::leading(a), a.leading_zeros());
            assert_eq!(w::trailing(a), a.trailing_zeros());
            assert_eq!(w::ones(a), a.count_ones());
            let x = a.rotate_left(b.leading_zeros()) ^ b.rotate_right(k);
            assert_eq!(
                w::chain(a, b, k),
                x.reverse_bits()
                    .wrapping_add(a.swap_bytes())
                    .rotate_left(65)
            );
        };
        for bit in 0..128 {
            let x = (1u128 << bit) as $t;
            for k in [0, 1, 63, 64, 65, 127, 128, 129, 255, 256, u32::MAX] {
                compare(x, !x, k);
                compare(!x, x, k);
            }
        }
        for i in 0..65536u128 {
            let x = i.wrapping_mul(0x9e3779b97f4a7c15_4d9a5f7c94f8ab71);
            let y = if i == 1 { u128::MAX } else { x.rotate_left(51) };
            compare(x as $t, y as $t, i as u32);
        }
    }};
}
fn main() {
    check!(unsigned, u128);
    check!(signed, i128);
    println!("68352 wide bit cases per type passed");
}
