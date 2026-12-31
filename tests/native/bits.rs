fn main() {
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
