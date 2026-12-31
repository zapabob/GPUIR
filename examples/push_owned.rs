#![no_std]
extern crate alloc;
use alloc::{string::String, vec::Vec};
pub fn guarded(v: &mut Vec<()>, _live: String) {
    v.push(())
}
pub fn guard2(v: &mut Vec<()>, _live: Vec<String>) {
    v.push(())
}
pub fn text(v: &mut Vec<String>, x: String) {
    v.push(x)
}
pub fn nested(v: &mut Vec<Vec<u64>>, x: Vec<u64>) {
    v.push(x)
}
