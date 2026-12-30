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

#[repr(C)]
pub struct Pair {
    pub left: u32,
    pub right: u32,
}

#[inline(never)]
pub fn apply(pair: &mut Pair, input: &[u32]) -> u32 {
    let mut i = 0;
    while i < input.len() {
        pair.left += input[i];
        pair.right ^= input[i];
        i += 1;
    }
    pair.left ^ pair.right
}

#[inline(never)]
pub fn replace(data: &mut [u32], index: usize, value: u32) -> u32 {
    let old = data[index];
    data[index] = value;
    old
}

#[inline(never)]
pub fn tuple(p: (u32, u32)) -> u32 {
    p.0 * 3 + p.1
}

#[inline(never)]
pub fn require(x: u32) -> u32 {
    assert!(x != 0);
    x
}
