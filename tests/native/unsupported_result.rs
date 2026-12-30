#![no_std]

// A wide error cannot share the word-sized success payload slot.
#[inline(never)]
pub fn mixed(x: u64, error: bool) -> Result<u64, u128> {
    if error {
        Err((x as u128) << 64)
    } else {
        Ok(x)
    }
}
