#![no_std]
include!("array_ops.rs");

pub struct Counts<T> {
    pub odd: T,
    pub total: u64,
    pub even: T,
}
#[inline(never)]
pub fn record(c: &mut Counts<u32>, a: u32, b: u32) -> u64 {
    c.odd += a;
    c.even ^= b;
    c.total += c.odd as u64 + c.even as u64;
    c.total
}
#[inline(never)]
pub fn divide(a: u32, b: u32) -> u32 {
    a / b
}
#[inline(never)]
pub fn modulo(a: u64, b: u64) -> u64 {
    a % b
}
