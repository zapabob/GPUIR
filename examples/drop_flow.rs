#![no_std]
extern crate alloc;
use alloc::vec::Vec;
#[repr(C)]
pub struct Step<'a> {
    pub count: u32,
    pub value: &'a mut u64,
    pub factor: u64,
}
impl Drop for Step<'_> {
    #[inline(never)]
    fn drop(&mut self) {
        let mut n = self.count;
        let mut x = *self.value;
        while n > 0 {
            if x & 1 == 0 {
                x = x + self.factor;
            } else {
                x = x * 3 + 1;
            }
            n -= 1;
        }
        *self.value = x;
    }
}
pub struct Toggle<'a>(pub &'a mut u32);
impl Drop for Toggle<'_> {
    #[inline(never)]
    fn drop(&mut self) {
        match *self.0 {
            0 => *self.0 = 42,
            1 => *self.0 = 7,
            _ => *self.0 ^= 0x55555555,
        }
    }
}
pub fn run(v: Vec<Step<'_>>) {
    drop(v)
}
pub fn guarded(dst: &mut Vec<()>, _v: Vec<Step<'_>>) {
    dst.push(())
}
pub fn apply(out: &mut u32, f: fn()) {
    let _g = Toggle(out);
    f()
}
