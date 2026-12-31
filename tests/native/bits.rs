fn main() {
    for i in 0..=u16::MAX {
        let k = if i == 1 {
            u32::MAX
        } else {
            u32::from(i.rotate_left(8))
        };
        let padded = 0xdead_beef_abcd_0000 | u64::from(i);
        macro_rules! check {
            ($module:ident, $t:ty) => {{
                use bits::$module as b;
                let x = i as $t;
                assert_eq!(b::left(x, k), x.rotate_left(k));
                assert_eq!(b::right(x, k), x.rotate_right(k));
                assert_eq!(b::swap(x), x.swap_bytes());
                assert_eq!(b::reverse(x), x.reverse_bits());
                assert_eq!(b::leading(x), x.leading_zeros());
                assert_eq!(b::trailing(x), x.trailing_zeros());
                assert_eq!(b::ones(x), x.count_ones());
                assert_eq!(b::widen(x), x.reverse_bits() as i64);
                assert_eq!(b::truncate(padded), x.rotate_left(3));
            }};
        }
        check!(byte, u8);
        check!(signed_byte, i8);
        check!(word, u16);
        check!(signed_word, i16);
        assert_eq!(bits::extend_byte(i as i8), (i as i8 as u16).count_ones());
    }
    for i in 0..65536u64 {
        let x = match i {
            0 => 0,
            1 => u64::MAX,
            2..=65 => 1 << (i - 2),
            66..=129 => !(1 << (i - 66)),
            _ => i.wrapping_mul(0x9e37_79b9_7f4a_7c15),
        };
        let k = if i == 1 { u32::MAX } else { i as u32 };
        assert_eq!(bits::rotate_left32(x as u32, k), (x as u32).rotate_left(k));
        assert_eq!(
            bits::rotate_right32(x as i32, k),
            (x as i32).rotate_right(k)
        );
        assert_eq!(bits::swap_bytes32(x as u32), (x as u32).swap_bytes());
        assert_eq!(bits::leading_zeros32(x as i32), (x as i32).leading_zeros());
        assert_eq!(
            bits::trailing_zeros32(x as u32),
            (x as u32).trailing_zeros()
        );
        assert_eq!(bits::count_ones32(x as i32), (x as i32).count_ones());
        assert_eq!(bits::reverse_bits32(x as u32), (x as u32).reverse_bits());
        assert_eq!(bits::rotate_left64(x as i64, k), (x as i64).rotate_left(k));
        assert_eq!(
            bits::rotate_right64(x as u64, k),
            (x as u64).rotate_right(k)
        );
        assert_eq!(bits::swap_bytes64(x as i64), (x as i64).swap_bytes());
        assert_eq!(bits::leading_zeros64(x as u64), (x as u64).leading_zeros());
        assert_eq!(
            bits::trailing_zeros64(x as i64),
            (x as i64).trailing_zeros()
        );
        assert_eq!(bits::count_ones64(x as u64), (x as u64).count_ones());
        assert_eq!(bits::reverse_bits64(x as i64), (x as i64).reverse_bits());
        let mut y = x;
        for _ in 0..(k & 7) {
            y = y
                .rotate_left(y.trailing_zeros())
                .wrapping_add(y.swap_bytes())
                ^ y.reverse_bits();
        }
        assert_eq!(bits::fold(x, k & 7), y);
    }
    println!("65536 bit patterns, rotations and loop cases passed");
}
