//! A user assertion must not be elided by the wide division recogniser.
#[inline(never)]
pub fn wide(value: u128, divisor: u128) -> u128 {
    assert!(divisor != 7);
    value / divisor
}
