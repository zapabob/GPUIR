#![no_std]
extern crate alloc;
use alloc::{string::String, sync::Arc, vec::Vec};

// One branch retains a reference-counted owner across both pushes.
// Dynamic flags must not bypass recursive destructor checks.
#[inline(never)]
pub fn push_twice(dst: &mut Vec<String>, first: String, second: String, shared: Vec<Arc<u64>>) {
    if dst.len() > 1 {
        drop(shared);
        dst.push(first);
    }
    dst.push(second);
}
