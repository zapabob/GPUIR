#![no_std]
extern crate alloc;
use alloc::{string::String, vec::Vec};
pub fn push_twice(dst: &mut Vec<String>, first: String, second: String) {
    dst.push(first);
    dst.push(second)
}
pub fn triple(dst: &mut Vec<Vec<u64>>, a: Vec<u64>, b: Vec<u64>, c: Vec<u64>) {
    dst.push(c);
    dst.push(a);
    dst.push(b)
}
pub fn stagger(dst: &mut Vec<()>, a: String, b: Vec<u64>, c: Vec<String>) {
    dst.push(());
    drop(a);
    dst.push(());
    drop(c);
    dst.push(());
    drop(b)
}
