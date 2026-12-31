#![no_std]
extern crate alloc;
use alloc::vec::Vec;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Record {
    pub tag: u8,
    pub payload: u64,
    pub tail: [u16; 3],
}
#[repr(align(2048))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Block(pub u64);

#[inline(never)]
pub fn triples(v: &mut Vec<[u32; 3]>, x: [u32; 3]) {
    v.push(x)
}
#[inline(never)]
pub fn point(v: &mut Vec<(u64, u32)>, x: (u64, u32)) {
    v.push(x)
}
#[inline(never)]
pub fn record(v: &mut Vec<Record>, x: Record) {
    v.push(x)
}
#[inline(never)]
pub fn block(v: &mut Vec<Block>, x: Block) {
    v.push(x)
}
#[inline(never)]
pub fn single(v: &mut Vec<f32>, x: f32) {
    v.push(x)
}
#[inline(never)]
pub fn double(v: &mut Vec<f64>, x: f64) {
    v.push(x)
}
#[inline(never)]
pub fn packed(v: &mut Vec<[u16; 4]>, x: [u16; 4]) {
    v.push(x)
}

#[inline(never)]
pub fn pair(v: &mut Vec<u64>, x: u64, y: u64) {
    v.push(x);
    v.push(y)
}

#[inline(never)]
pub fn countdown(v: &mut Vec<u64>, mut n: u64) -> usize {
    while n != 0 {
        v.push(n);
        n -= 1;
    }
    v.len()
}

#[inline(never)]
pub fn branch(a: &mut Vec<u64>, b: &mut Vec<u64>, x: u64, right: bool) {
    if right {
        b.push(x)
    } else {
        a.push(x)
    }
    a.push(77)
}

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
