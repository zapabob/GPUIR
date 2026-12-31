#![no_std]
extern crate alloc;
use alloc::vec::Vec;
#[inline(never)]
pub fn mix(x: u64, y: u64) -> u64 {
    if x & 1 == 0 {
        x + y
    } else {
        x * 3 + 7
    }
}
#[inline(never)]
pub fn update(dst: &mut u64, step: u64) {
    *dst = mix(*dst, step)
}
pub struct Pair<'a>(pub &'a mut u64, pub &'a mut u64);
impl Drop for Pair<'_> {
    #[inline(never)]
    fn drop(&mut self) {
        update(self.0, *self.1);
        update(self.1, *self.0);
    }
}
pub struct One<'a>(pub &'a mut u64);
impl Drop for One<'_> {
    #[inline(never)]
    fn drop(&mut self) {
        *self.0 = mix(*self.0, 13);
    }
}
pub fn consume(v: Vec<Pair<'_>>) {
    drop(v)
}
pub fn guarded(dst: &mut Vec<()>, _v: Vec<Pair<'_>>) {
    dst.push(())
}
pub fn apply(out: &mut u64, f: fn()) {
    let _g = One(out);
    f()
}
