#![no_std]
extern crate alloc;
use alloc::string::String;

// The other owner must be destroyed. A descriptor move alone would leak it.
#[inline(never)]
pub fn choose(
    a: alloc::vec::Vec<String>,
    b: alloc::vec::Vec<String>,
    first: bool,
) -> alloc::vec::Vec<String> {
    if first {
        a
    } else {
        b
    }
}
