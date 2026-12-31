#![no_std]
extern crate alloc;
use alloc::{string::String, vec::Vec};

// The second call has two possible sets of live owners at run time.
#[inline(never)]
pub fn push_twice(dst: &mut Vec<String>, first: String, second: String) {
    if dst.len() > 1 {
        dst.push(first);
    }
    dst.push(second);
}
