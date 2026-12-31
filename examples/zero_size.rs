#![no_std]
extern crate alloc;
use alloc::vec::Vec;

#[repr(align(128))]
pub struct Marker;

#[inline(never)]
pub fn units(n: usize) -> Vec<()> {
    Vec::with_capacity(n)
}
#[inline(never)]
pub fn markers(n: usize) -> Vec<Marker> {
    Vec::with_capacity(n)
}
#[inline(never)]
pub fn append(v: &mut Vec<()>) {
    v.push(())
}
#[inline(never)]
pub fn aligned(v: &mut Vec<Marker>, x: Marker) {
    v.push(x)
}
#[inline(never)]
pub fn many(v: &mut Vec<()>, mut n: usize) -> usize {
    while n != 0 {
        v.push(());
        n -= 1;
    }
    v.len()
}
