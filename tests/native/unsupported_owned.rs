#![no_std]
extern crate alloc;
use alloc::string::String;

// The other owner must be destroyed. A descriptor move alone would leak it.
#[inline(never)]
pub fn choose(a: String, b: String, first: bool) -> String {
    if first {
        a
    } else {
        b
    }
}
