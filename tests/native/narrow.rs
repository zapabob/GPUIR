use std::panic::catch_unwind;
macro_rules! check {
    ($module:ident,$t:ty) => {{
        use narrow::$module as n;
        // Every byte pair, and every word with a varying second operand.
        for i in 0..=u16::MAX {
            let a = i as $t;
            let b = if <$t>::BITS == 8 {
                (i >> 8) as $t
            } else {
                i.rotate_left(7).wrapping_add(17) as $t
            };
            let k = u32::from(i.rotate_left(8));
            assert_eq!(n::wrap_add(a, b), a.wrapping_add(b));
            assert_eq!(n::wrap_sub(a, b), a.wrapping_sub(b));
            assert_eq!(n::wrap_mul(a, b), a.wrapping_mul(b));
            assert_eq!(n::wrap_left(a, k), a.wrapping_shl(k));
            assert_eq!(n::wrap_right(a, k), a.wrapping_shr(k));
            assert_eq!(n::bits(a, b), (!a & b) ^ (a | !b));
            assert_eq!(n::less(a, b), a < b);
            assert_eq!(n::add_flag(a, b), a.overflowing_add(b).1);
            assert_eq!(n::sub_flag(a, b), a.overflowing_sub(b).1);
            assert_eq!(n::mul_flag(a, b), a.overflowing_mul(b).1);
            if let Some(q) = a.checked_div(b) {
                assert_eq!(n::div(a, b), q);
                assert_eq!(n::rem(a, b), a % b);
            }
        }
        let values = [
            <$t>::MIN,
            <$t>::MIN + 1,
            0,
            1,
            2,
            7,
            (-1i32) as $t,
            (-2i32) as $t,
            <$t>::MAX - 1,
            <$t>::MAX,
        ];
        for a in values {
            for b in values {
                assert_eq!(catch_unwind(|| n::add(a, b)).ok(), a.checked_add(b));
                assert_eq!(catch_unwind(|| n::sub(a, b)).ok(), a.checked_sub(b));
                assert_eq!(catch_unwind(|| n::mul(a, b)).ok(), a.checked_mul(b));
                assert_eq!(catch_unwind(|| n::div(a, b)).ok(), a.checked_div(b));
                assert_eq!(catch_unwind(|| n::rem(a, b)).ok(), a.checked_rem(b));
            }
            for k in [0, 1, 7, 8, 15, 16, 31, 32, u32::MAX] {
                assert_eq!(catch_unwind(|| n::left(a, k)).ok(), a.checked_shl(k));
                assert_eq!(catch_unwind(|| n::right(a, k)).ok(), a.checked_shr(k));
            }
        }
    }};
}
fn main() {
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    check!(byte, u8);
    check!(signed_byte, i8);
    check!(word, u16);
    check!(signed_word, i16);
    for x in [i8::MIN, -1, 0, 1, i8::MAX] {
        assert_eq!(catch_unwind(|| narrow::neg8(x)).ok(), x.checked_neg());
    }
    for x in [i16::MIN, -1, 0, 1, i16::MAX] {
        assert_eq!(catch_unwind(|| narrow::neg16(x)).ok(), x.checked_neg());
    }
    std::panic::set_hook(hook);
    println!("65536 inputs per narrow type and 2730 checked cases passed");
}
