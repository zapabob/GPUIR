#![no_std]
#[inline(never)]
pub fn add(a: u128, b: u128) -> u128 {
    a + b
}
#[inline(never)]
pub fn sub(a: u128, b: u128) -> u128 {
    a - b
}
#[inline(never)]
pub fn and(a: u128, b: u128) -> u128 {
    a & b
}
#[inline(never)]
pub fn or(a: u128, b: u128) -> u128 {
    a | b
}
#[inline(never)]
pub fn xor(a: u128, b: u128) -> u128 {
    a ^ b
}
#[inline(never)]
pub fn mask(a: u128) -> u128 {
    a ^ 0xfedcba98765432100123456789abcdef
}
#[inline(never)]
pub fn signed(a: i128, b: i128) -> i128 {
    a + b
}
#[inline(never)]
pub fn product(a: u128, b: u128) -> u128 {
    a.wrapping_mul(b)
}
#[inline(never)]
pub fn signed_product(a: i128, b: i128) -> i128 {
    a.wrapping_mul(b)
}
#[inline(never)]
pub fn scale(a: u128) -> u128 {
    a.wrapping_mul(0x123456789abcdef0fedcba9876543211)
}
#[inline(never)]
pub fn left(a: u128, b: u32) -> u128 {
    a.wrapping_shl(b)
}
#[inline(never)]
pub fn right(a: u128, b: u32) -> u128 {
    a.wrapping_shr(b)
}
#[inline(never)]
pub fn arithmetic(a: i128, b: u32) -> i128 {
    a.wrapping_shr(b)
}
#[inline(never)]
pub fn high(a: u128) -> u128 {
    a >> 64
}
#[inline(never)]
pub fn quotient(value: u128, divisor: u128) -> u128 {
    value / divisor
}
#[inline(never)]
pub fn residue(value: u128, divisor: u128) -> u128 {
    value % divisor
}
#[inline(never)]
pub fn signed_quotient(value: i128, divisor: i128) -> i128 {
    value / divisor
}
#[inline(never)]
pub fn signed_residue(value: i128, divisor: i128) -> i128 {
    value % divisor
}
