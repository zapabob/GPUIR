//! Variable 128-bit division is outside the direct GPU subset.
#[inline(never)]
pub fn wide(value: u128, divisor: u128) -> u128 {
    value / divisor
}
