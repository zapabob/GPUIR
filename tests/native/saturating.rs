macro_rules! check {
    ($name:ident,$t:ty) => {{
        use saturating::$name as s;
        let compare = |x: $t, y: $t| {
            let sum = x.saturating_add(y);
            let diff = x.saturating_sub(y);
            assert_eq!(s::add(x, y), sum, "add {x} {y}");
            assert_eq!(s::sub(x, y), diff, "sub {x} {y}");
            assert_eq!(s::mul(x, y), x.saturating_mul(y), "mul {x} {y}");
            assert_eq!(
                s::chain(x, y),
                sum.saturating_sub(diff).saturating_add(x),
                "chain {x} {y}"
            );
        };
        let limits = [
            <$t>::MIN,
            <$t>::MIN + 1,
            0,
            1,
            2,
            (-1i64) as $t,
            (-2i64) as $t,
            <$t>::MAX / 2,
            <$t>::MAX - 1,
            <$t>::MAX,
        ];
        for x in limits {
            for y in limits {
                compare(x, y);
            }
        }
        for i in 0..65536u64 {
            let (x, y) = if <$t>::BITS == 8 {
                (i, i >> 8)
            } else {
                let x = i.wrapping_mul(0x9e3779b97f4a7c15);
                (x, x.rotate_left(29).wrapping_add(i))
            };
            compare(x as $t, y as $t);
        }
    }};
}
fn main() {
    check!(byte, u8);
    check!(signed_byte, i8);
    check!(word, u16);
    check!(signed_word, i16);
    check!(dword, u32);
    check!(signed_dword, i32);
    check!(qword, u64);
    check!(signed_qword, i64);
    check!(size, usize);
    check!(signed_size, isize);
    println!("65636 saturating pairs per type across ten integer types passed");
}
