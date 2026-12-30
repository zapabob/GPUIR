#![no_std]
#[repr(C, packed)]
pub struct Unaligned {
    pub flag: u8,
    pub number: u64,
}
#[inline(never)]
pub fn unaligned(r: Unaligned) -> u64 {
    r.number
}
