#![no_std]
extern crate alloc;
use alloc::sync::Arc;

// The other owner must be destroyed. A descriptor move alone would leak it.
#[inline(never)]
pub fn choose(
    a: alloc::vec::Vec<Arc<u64>>,
    b: alloc::vec::Vec<Arc<u64>>,
    first: bool,
) -> alloc::vec::Vec<Arc<u64>> {
    if first {
        a
    } else {
        b
    }
}
