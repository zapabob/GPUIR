#![no_std]
extern crate alloc;
use alloc::{string::String, vec::Vec};
pub fn many(v: &mut Vec<()>, _a: String, _b: Vec<u64>, _c: Vec<String>) {
    v.push(());
    v.push(())
}
pub fn pair(v: &mut Vec<String>, x: String, _b: Vec<u64>) {
    v.push(x)
}
pub fn last(v: &mut Vec<String>, _a: String, _b: Vec<u64>, x: String) {
    v.push(x)
}
