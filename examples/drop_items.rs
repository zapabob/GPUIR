#![no_std]
extern crate alloc;
use alloc::vec::Vec;
pub struct Count<'a>(pub &'a mut u32);
impl Drop for Count<'_> {
    #[inline(never)]
    fn drop(&mut self) {
        *self.0 += 1;
    }
}
pub struct Mix<'a>(pub &'a mut u64);
impl Drop for Mix<'_> {
    #[inline(never)]
    fn drop(&mut self) {
        *self.0 = *self.0 * 3 + 7;
    }
}
pub fn consume(v: Vec<Count<'_>>) {
    drop(v)
}
pub fn nested(v: Vec<Vec<Mix<'_>>>) {
    drop(v)
}
pub fn guarded(dst: &mut Vec<()>, _v: Vec<Count<'_>>) {
    dst.push(())
}
pub fn push<'a>(dst: &mut Vec<Vec<Mix<'a>>>, v: Vec<Mix<'a>>) {
    dst.push(v)
}
