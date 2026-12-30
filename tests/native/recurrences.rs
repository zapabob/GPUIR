use recurrences::*;
fn main() {
    for i in 0..65536u32 {
        let a = i.wrapping_mul(0x9e3779b9);
        let b = if i % 11 == 0 { a } else { a.rotate_left(17) };
        let n = i % 97;
        let (mut x, mut y, mut z, mut w) = (a, b, a, a);
        let (mut left, mut right) = (a, b);
        for j in 0..n {
            z = z
                .wrapping_add(j * 7)
                .wrapping_add(b.wrapping_mul(11))
                .wrapping_add(13);
            w = w.wrapping_mul(3).wrapping_add(j);
            if left <= right {
                left = left.wrapping_add(right.wrapping_mul(4))
            } else {
                right = right.wrapping_mul(7).wrapping_add(left)
            }
        }
        assert_eq!(scaled(&mut x, &mut y, n), left | right);
        assert_eq!((x, y), (left, right));
        x = a;
        assert_eq!(polynomial(&mut x, &b, n), z);
        assert_eq!(x, z);
        x = a;
        assert_eq!(non_linear(&mut x, n), w);
        assert_eq!(x, w);
        assert_eq!(
            affine(a, b),
            a.wrapping_mul(123)
                .wrapping_sub(b.wrapping_mul(73))
                .wrapping_add(19)
        );
        assert_eq!(
            variant(a, b),
            if a >= b {
                Ok(a.wrapping_add(b))
            } else {
                Err(a)
            }
        );
    }
    for n in [65535u32, 65536, 0x8000_0000, u32::MAX] {
        let mut x = 91;
        let expected =
            (91u128 + 7 * (n as u128) * (n as u128 - 1) / 2 + (11 * 37 + 13) * n as u128) as u32;
        assert_eq!(polynomial(&mut x, &37, n), expected);
        assert_eq!(x, expected);
    }
    println!("65536 differential inputs and four large lengths passed");
}
