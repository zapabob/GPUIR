#![no_std]
#[inline(never)]
pub fn plus(a: i64, b: i64) -> i64 {
    a + b
}
#[inline(never)]
pub fn minus(a: i64, b: i64) -> i64 {
    a - b
}
#[inline(never)]
pub fn product(a: i64, b: i64) -> i64 {
    a * b
}
#[inline(never)]
pub fn quotient(a: i64, b: i64) -> i64 {
    a / b
}
#[inline(never)]
pub fn remainder(a: i64, b: i64) -> i64 {
    a % b
}
#[inline(never)]
pub fn opposite(a: i64) -> i64 {
    -a
}
#[inline(never)]
pub fn left(a: u64, n: u32) -> u64 {
    a << n
}
#[inline(never)]
pub fn right(a: i64, n: u32) -> i64 {
    a >> n
}
