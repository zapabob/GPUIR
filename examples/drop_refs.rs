#![no_std]
extern crate alloc;
use alloc::vec::Vec;

pub struct Two<'a>(pub &'a mut u32, pub &'a mut u32);
impl Drop for Two<'_> {
    #[inline(never)]
    fn drop(&mut self) {
        *self.0 += 1;
        *self.1 += 2;
    }
}
pub fn discard(v: Vec<Two<'_>>) {
    drop(v)
}

#[repr(C)]
pub struct Mixed<'a> {
    pub left: &'a mut u32,
    pub rounds: u32,
    pub total: &'a mut u64,
    pub right: &'a mut u32,
}
impl Drop for Mixed<'_> {
    #[inline(never)]
    fn drop(&mut self) {
        let mut n = self.rounds;
        while n != 0 {
            *self.left += *self.right;
            *self.right ^= *self.left;
            if *self.left & 1 == 0 {
                *self.total += *self.left as u64;
            } else {
                *self.total = *self.total * 3 + *self.right as u64;
            }
            n -= 1;
        }
    }
}
pub fn nested(v: Vec<Vec<Mixed<'_>>>) {
    drop(v)
}
pub fn guarded(v: &mut Vec<()>, _live: Vec<Mixed<'_>>) {
    v.push(());
}
