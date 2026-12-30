#![no_std]
extern crate alloc;
use alloc::vec::Vec;

#[repr(align(256))]
pub struct Aligned(pub u64);

#[inline(never)]
pub fn bytes(n: usize) -> Vec<u8> {
    Vec::with_capacity(n)
}
#[inline(never)]
pub fn words(n: usize) -> Vec<u64> {
    Vec::with_capacity(n)
}
#[inline(never)]
pub fn triples(n: usize) -> Vec<[u32; 3]> {
    Vec::with_capacity(n)
}
#[inline(never)]
pub fn aligned(n: usize) -> Vec<Aligned> {
    Vec::with_capacity(n)
}
#[inline(never)]
pub fn fixed() -> Vec<u64> {
    Vec::with_capacity(4)
}
