#![no_std]
extern crate alloc;
use alloc::vec::Vec;

#[inline(never)]
pub fn divide(x: u32) -> u32 {
    100 / x
}
#[inline(never)]
pub fn helper(x: u32) -> u32 {
    divide(x) + 1
}
pub struct Guard<'a>(pub &'a mut u32);
impl Drop for Guard<'_> {
    #[inline(never)]
    fn drop(&mut self) {
        // The only possible panic is two direct calls below the destructor.
        *self.0 = helper(*self.0);
    }
}
pub fn discard(v: Vec<Guard<'_>>) {
    drop(v)
}
