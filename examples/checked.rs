#![no_std]
#[inline(never)]
pub fn add(a: u32, b: u32) -> u32 {
    a + b
}
#[inline(never)]
pub fn subtract(a: u32, b: u32) -> u32 {
    a - b
}
#[inline(never)]
pub fn multiply(a: u32, b: u32) -> u32 {
    a * b
}
