fn main() {
    let mut r = layout::Record {
        tag: 5,
        count: 1u64 << 50,
        sample: 12u16,
        total: 18,
    };
    let (mut total, mut count) = (18u32, 1u64 << 50);
    for i in 0..65536u32 {
        let tag = i as u8;
        let sample = (65535 - i) as u16;
        let delta = match tag {
            0 => 11,
            1 => sample as u32,
            2 => total,
            _ => tag as u32,
        };
        total = total.wrapping_add(delta);
        count = count.wrapping_add(total as u64);
        assert_eq!(layout::update(&mut r, &[1, tag], &[45, sample], 1), count);
        assert_eq!(
            (r.tag, r.count, r.sample, r.total),
            (tag, count, sample, total)
        );
        assert_eq!(layout::wide(count), count ^ 0x1234_5678_aaaa_bbbb);
        let mut a = [8, u64::MAX, count];
        assert_eq!(layout::swap64(&mut a, 1, count), u64::MAX);
        assert_eq!(a, [8, count, count]);
    }
    println!("65536 generic record, slice-width, switch and u64 tests passed");
}
