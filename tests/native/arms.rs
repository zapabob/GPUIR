use arms::Many;

fn make(i: u32, x: u64) -> Many {
    match i {
        0 => Many::A0(x, !x),
        1 => Many::A1,
        2 => Many::A2,
        3 => Many::A3,
        4 => Many::A4,
        5 => Many::A5,
        6 => Many::A6,
        7 => Many::A7,
        8 => Many::A8,
        9 => Many::A9,
        10 => Many::A10,
        11 => Many::A11,
        12 => Many::A12,
        13 => Many::A13,
        14 => Many::A14,
        15 => Many::A15,
        16 => Many::A16,
        17 => Many::A17,
        18 => Many::A18,
        19 => Many::A19,
        20 => Many::A20,
        21 => Many::A21,
        22 => Many::A22,
        23 => Many::A23,
        24 => Many::A24,
        25 => Many::A25,
        26 => Many::A26,
        27 => Many::A27,
        28 => Many::A28,
        29 => Many::A29,
        30 => Many::A30,
        31 => Many::A31,
        _ => unreachable!(),
    }
}
fn check(v: Many, x: u64) -> u32 {
    match v {
        Many::A0(a, b) => {
            assert_eq!((a, b), (x, !x));
            0
        }
        Many::A1 => 1,
        Many::A2 => 2,
        Many::A3 => 3,
        Many::A4 => 4,
        Many::A5 => 5,
        Many::A6 => 6,
        Many::A7 => 7,
        Many::A8 => 8,
        Many::A9 => 9,
        Many::A10 => 10,
        Many::A11 => 11,
        Many::A12 => 12,
        Many::A13 => 13,
        Many::A14 => 14,
        Many::A15 => 15,
        Many::A16 => 16,
        Many::A17 => 17,
        Many::A18 => 18,
        Many::A19 => 19,
        Many::A20 => 20,
        Many::A21 => 21,
        Many::A22 => 22,
        Many::A23 => 23,
        Many::A24 => 24,
        Many::A25 => 25,
        Many::A26 => 26,
        Many::A27 => 27,
        Many::A28 => 28,
        Many::A29 => 29,
        Many::A30 => 30,
        Many::A31 => 31,
    }
}
fn main() {
    for i in 0..65536u32 {
        let x = u64::from(i).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let tag = i % 32;
        assert_eq!(check(arms::move_many(make(tag, x)), x), tag);
        let k = i % 41;
        let expected = if k == 40 {
            x.wrapping_sub(1)
        } else if k % 2 == 0 {
            x ^ u64::from(k * 5 + 17)
        } else {
            x.wrapping_add(u64::from(k * 7 + 1))
        };
        assert_eq!(arms::many_blocks(k, x), expected);
    }
    println!("65536 enum moves and 41-way matches passed");
}
