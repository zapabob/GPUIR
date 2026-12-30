fn main() {
    for i in 0..65536u128 {
        let seed = i.wrapping_mul(0x459dc8c3fa5ed816_ac6ca55f6324b801);
        let steps = (i % 59) as u32;
        let mut expected = seed;
        for j in (1..=steps as u128).rev() {
            if j > 50 {
                expected = expected.wrapping_mul(3);
            } else {
                expected ^= (j << 89) | j.pow(3);
            }
        }
        assert_eq!(wide_flow::small(seed, i), seed ^ i);
        assert_eq!(wide_flow::fold(seed, steps), expected);
    }
    println!("65536 wide switch and loop cases passed");
}
