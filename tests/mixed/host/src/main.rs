//! The host uses allocation, trait objects and closures outside the GPU subset.
use gpuir_compute::{apply, difference, maybe, replace, Pair};
fn main() {
    let transform: Box<dyn Fn(u32) -> u32> = Box::new(|x| x * x);
    let mut values: Vec<_> = (0..32).map(transform).collect();
    let mut p = Pair { left: 0, right: 0 };
    let result = apply(&mut p, &values);
    assert_eq!(p.left, values.iter().sum());
    assert_eq!(p.right, values.iter().fold(0, |a, b| a ^ b));
    assert_eq!(result, p.left ^ p.right);
    assert_eq!(replace(&mut values, 7, 81), 49);
    assert_eq!(values[7], 81);
    assert_eq!(difference(2, 9), Err(9));
    assert_eq!(maybe(2, 9), Some(2));
    println!("mixed Rust host and GPU-compiled rlib passed");
}
