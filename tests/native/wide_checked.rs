use std::panic::catch_unwind;
macro_rules! check {
    ($module:ident,$t:ty) => {{
        use wide_checked::$module as w;
        let compare = |x: $t, y: $t, z: $t| {
            assert_eq!(w::add(x, y), x.saturating_add(y), "add {x} {y}");
            assert_eq!(w::sub(x, y), x.saturating_sub(y), "sub {x} {y}");
            assert_eq!(w::mul(x, y), x.saturating_mul(y), "mul {x} {y}");
            assert_eq!(
                w::overflow(x, y),
                x.overflowing_mul(y).1,
                "overflow {x} {y}"
            );
            assert_eq!(
                w::chain(x, y, z),
                x.saturating_add(y).saturating_sub(z).saturating_mul(y),
                "chain {x} {y} {z}"
            );
        };
        let values = [
            <$t>::MIN,
            <$t>::MIN + 1,
            0,
            1,
            2,
            3,
            (-1i128) as $t,
            (-2i128) as $t,
            (-3i128) as $t,
            (1 << 63) - 1,
            1 << 63,
            (1 << 64) - 1,
            1 << 64,
            (1 << 64) + 1,
            1 << 96,
            <$t>::MAX / 2,
            <$t>::MAX - 1,
            <$t>::MAX,
        ];
        for x in values {
            for y in values {
                compare(x, y, 1 << 64);
                assert_eq!(catch_unwind(|| w::plus(x, y)).ok(), x.checked_add(y));
                assert_eq!(catch_unwind(|| w::minus(x, y)).ok(), x.checked_sub(y));
                assert_eq!(catch_unwind(|| w::product(x, y)).ok(), x.checked_mul(y));
            }
        }
        for i in 0..65536u128 {
            let a = i.wrapping_mul(0x9e3779b97f4a7c15_4d9a5f7c94f8ab71);
            let b = a.rotate_left(47).wrapping_add(1);
            let (x, y) = match i % 5 {
                0 => (a, b),
                1 => (a, i & 7),
                2 => (a >> 64, b >> 64),
                3 => (a >> 32, b >> 96),
                _ => (a >> 96, b >> 32),
            };
            compare(x as $t, y as $t, b as $t);
        }
    }};
}
fn main() {
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    check!(signed, i128);
    check!(unsigned, u128);
    for x in [i128::MIN, -1, 0, 1, i128::MAX] {
        assert_eq!(catch_unwind(|| wide_checked::neg(x)).ok(), x.checked_neg());
    }
    std::panic::set_hook(hook);
    println!("65860 wide pairs per type and 1949 checked cases passed");
}
