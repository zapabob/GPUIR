#![no_std]
extern crate alloc;
use alloc::{string::String, vec::Vec};
pub fn push_twice(dst: &mut Vec<String>, first: String, second: String) {
    if dst.len() > 1 {
        dst.push(first)
    }
    dst.push(second)
}
pub fn branch(dst: &mut Vec<()>, a: String, _b: Vec<u64>) {
    if dst.len() == usize::MAX - 1 {
        drop(a)
    }
    dst.push(());
    dst.push(())
}
pub fn early(dst: &mut Vec<()>, a: String, _b: Vec<u64>) {
    if dst.len() & 1 == 1 {
        drop(a)
    }
    dst.push(())
}
pub fn choice(dst: &mut Vec<String>, a: String, b: String) {
    if dst.len() == 0 {
        dst.push(a)
    } else {
        dst.push(b)
    }
}
