//! This crate deliberately requires a type outside the GPU subset.
#[inline(never)]
pub fn wide(value: u128) -> u128 {
    value ^ 0x1234
}
