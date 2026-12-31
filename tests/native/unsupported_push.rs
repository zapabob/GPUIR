#![no_std]
extern crate alloc;
use alloc::{sync::Arc, vec::Vec};

// The outer descriptor fits, but unwinding must also drop each Arc.
#[inline(never)]
pub fn push_shared(dst: &mut Vec<Vec<Arc<u64>>>, value: Vec<Arc<u64>>) {
    dst.push(value);
}
