#![no_std]
extern crate alloc;
use alloc::vec::Vec;

pub struct MayPanic<'a>(pub &'a mut u32);
impl Drop for MayPanic<'_> {
    #[inline(never)]
    fn drop(&mut self) {
        if *self.0 == 0 {
            panic!("element drop failed");
        }
    }
}

// A panic would require cleaning up the remaining elements and allocation.
pub fn discard(values: Vec<MayPanic<'_>>) {
    drop(values);
}
