#![no_std]
extern crate alloc;
use alloc::{string::String, vec::Vec};

// The second call must never release the first value, already in dst.
// A shared MIR cleanup block alone does not prove identical live owners.
#[inline(never)]
pub fn push_twice(dst: &mut Vec<String>, first: String, second: String) {
    dst.push(first);
    dst.push(second);
}
