//! Measure the same CPU workload from each compiled library. No compilation or I/O in the sample.
use std::hint::black_box;
use std::time::Instant;

fn work() -> u32 {
    let mut sum = 0u32;
    let mut a = 123u32;
    let mut b = 567u32;
    for i in 0..1_000_000u32 {
        let rounds = black_box((i % 31) + 1);
        let x = kernels::mix(&mut a, &mut b, rounds);
        let y = kernels::combined(&mut sum, &x, rounds);
        b ^= black_box(y);
    }
    black_box(a ^ b ^ sum)
}
fn main() {
    let warm = work();
    let start = Instant::now();
    let result = work();
    let ms = start.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(warm, result);
    println!("{result},{ms:.3}");
}
