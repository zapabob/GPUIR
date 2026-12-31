#![no_std]
extern crate alloc;
use alloc::vec::Vec;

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
