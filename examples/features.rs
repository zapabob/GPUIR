#![no_std]

#[inline(never)]
pub fn store_validated(out: &mut u32, x: u32) -> u32 {
    *out = require(x);
    *out
}

#[inline(never)]
pub fn maybe(a: u32, b: u32) -> Option<u32> {
    if a < b {
        Some(a)
    } else {
        None
    }
}

#[inline(never)]
pub fn difference(a: u32, b: u32) -> Result<u32, u32> {
    if a < b {
        Err(b)
    } else {
        Ok(a - b)
    }
}

#[inline(never)]
pub fn divide(a: u32, b: u32) -> u32 {
    a / b
}

#[inline(never)]
fn choose<T: Copy>(a: T, b: T, first: bool) -> T {
    if first {
        a
    } else {
        b
    }
}

#[inline(never)]
pub fn choose32(a: u32, b: u32) -> u32 {
    choose(a, b, a < b)
}

#[inline(never)]
pub fn choose_index(a: usize, b: usize) -> usize {
    choose(a, b, a > b)
}

include!("array_ops.rs");

#[inline(never)]
pub fn tuple(p: (u32, u32)) -> u32 {
    p.0 * 3 + p.1
}

#[inline(never)]
pub fn require(x: u32) -> u32 {
    assert!(x != 0);
    x
}
