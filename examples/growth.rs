#![no_std]
extern crate alloc;
use alloc::vec::Vec;

#[inline(never)]
pub fn byte(v: &mut Vec<u8>, x: u8) {
    v.push(x)
}
#[inline(never)]
pub fn short(v: &mut Vec<i16>, x: i16) {
    v.push(x)
}
#[inline(never)]
pub fn word(v: &mut Vec<u32>, x: u32) {
    v.push(x)
}
#[inline(never)]
pub fn wide(v: &mut Vec<u64>, x: u64) {
    v.push(x)
}
