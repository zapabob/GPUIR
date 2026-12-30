#![no_std]
// Poll<u128> is outside the supported result layouts.
#[inline(never)]
pub async fn wide(x: u128) -> u128 {
    x
}
