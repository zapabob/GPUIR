//! Compare the GPU-built rlib with a direct Rust implementation.
fn main() {
    let mut seed = 19u32;
    for i in 0..65536u32 {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let n = i % 64;
        let step = seed.rotate_right(13);
        let mut sum = seed;
        let expected = seed.wrapping_add(step.wrapping_mul(n));
        assert_eq!(kernels::accumulate(&mut sum, &step, n), expected);
        assert_eq!(sum, expected);
        let triangular = expected.wrapping_add(n * (n.saturating_sub(1)) / 2);
        assert_eq!(kernels::triangular(&mut sum, n), triangular);
        assert_eq!(sum, triangular);
        let mut combined = seed;
        assert_eq!(kernels::combined(&mut combined, &step, n), triangular);
        assert_eq!(combined, triangular);
        let (mut a, mut b) = (seed, step);
        let (mut x, mut y) = (a, b);
        for _ in 0..n {
            if x < y {
                x = x.wrapping_add(y);
            } else {
                y = y.wrapping_mul(3).wrapping_add(x);
            }
        }
        assert_eq!(kernels::mix(&mut a, &mut b, n), x ^ y);
        assert_eq!((a, b), (x, y));
        assert_eq!(kernels::local_ref(seed, step), seed.wrapping_add(step));
    }
    println!("65536 inputs passed including zero trips and both mutable outputs");
}
