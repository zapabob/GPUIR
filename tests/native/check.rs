//! Win64 ABI harness compiled separately by native.cmd.
include!("../../examples/choose.rs");
include!("../../examples/formula.rs");

unsafe extern "C" {
    fn gpuir_0(a: u32, b: u32, out: *mut u32) -> i32;
    fn gpuir_1(a: u32, b: u32, out: *mut u32) -> i32;
    fn gpuir_2(a: u32, b: u32, out: *mut u32) -> i32;
    fn gpuir_3(a: u32, b: u32, out: *mut u32) -> i32;
}

fn main() {
    let mut seed = 17u32;
    for i in 0..65536u32 {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let (a, b) = match i % 5 {
            0 => (i, i),
            1 => (0, u32::MAX),
            2 => (u32::MAX, i),
            _ => (seed, seed.rotate_right(11)),
        };
        let checked = if a < b { Some(b - a) } else {
            b.checked_mul(3).and_then(|n| a.checked_add(n))
        };
        let mut values = [42u32; 4];
        // All four linked functions take two u32s and a valid, writable u32 slot.
        let status = unsafe {
            [gpuir_0(a, b, &mut values[0]), gpuir_1(a, b, &mut values[1]),
             gpuir_2(a, b, &mut values[2]), gpuir_3(a, b, &mut values[3])]
        };
        assert_eq!(status, [1, 1, i32::from(checked.is_some()), 1], "{a} {b}");
        assert_eq!(values, [choose(a,b), choose(a,b), checked.unwrap_or(42), formula(a,b)], "{a} {b}");
    }
    println!("65536 inputs x 4 linked GPUIR functions passed");
}
