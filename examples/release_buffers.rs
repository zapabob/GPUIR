#![no_std]
extern crate alloc;
#[inline(never)]
pub fn choose_strings(a: Vec<String>, b: Vec<String>, first: bool) -> Vec<String> {
    if first {
        a
    } else {
        b
    }
}
#[inline(never)]
pub fn nested(v: Vec<Vec<u64>>) {
    drop(v)
}
#[inline(never)]
pub fn deep(v: Vec<Vec<String>>) {
    drop(v)
}
#[inline(never)]
pub fn consume(v: Vec<u64>, result: u64) -> u64 {
    let _owner = v;
    result
}
use alloc::{string::String, vec::Vec};
#[inline(never)]
pub fn choose(a: String, b: String, first: bool) -> String {
    if first {
        a
    } else {
        b
    }
}
#[inline(never)]
pub fn discard(v: Vec<u64>) {
    drop(v)
}
#[inline(never)]
pub fn discard_text(s: String) {
    drop(s)
}
#[inline(never)]
pub fn discard_units(v: Vec<()>) {
    drop(v)
}
#[repr(align(256))]
pub struct Aligned(pub u64);
#[inline(never)]
pub fn discard_aligned(v: Vec<Aligned>) {
    drop(v)
}
#[inline(never)]
pub fn discard_triples(v: Vec<[u32; 3]>) {
    drop(v)
}
