#![no_std]
pub struct Guard<'a>(pub &'a mut u32);
impl Drop for Guard<'_> {
    #[inline(never)]
    fn drop(&mut self) {
        *self.0 += 1;
    }
}
#[inline(never)]
pub fn leaf(x: u32) -> u32 {
    let a = x.wrapping_add(1);
    let b = x.wrapping_add(2);
    let c = x.wrapping_add(3);
    let d = x.wrapping_add(4);
    let e = x.wrapping_add(5);
    let f = x.wrapping_add(6);
    let g = x.wrapping_add(7);
    let h = x.wrapping_add(8);
    let i = x.wrapping_add(9);
    let j = x.wrapping_add(10);
    let k = x.wrapping_add(11);
    x ^ a ^ b ^ c ^ d ^ e ^ f ^ g ^ h ^ i ^ j ^ k
}
#[inline(never)]
pub fn divide(x: u32) -> u32 {
    let a = x.wrapping_add(1);
    let b = x.wrapping_add(2);
    let c = x.wrapping_add(3);
    let d = x.wrapping_add(4);
    let e = x.wrapping_add(5);
    let f = x.wrapping_add(6);
    let g = x.wrapping_add(7);
    let h = x.wrapping_add(8);
    let i = x.wrapping_add(9);
    let j = x.wrapping_add(10);
    let k = x.wrapping_add(11);
    (1000 / x) ^ a ^ b ^ c ^ d ^ e ^ f ^ g ^ h ^ i ^ j ^ k
}
#[inline(never)]
pub fn callback(x: u32, cb: fn(u32) -> u32, dst: &mut u32) -> u32 {
    let _guard = Guard(dst);
    let a = x.wrapping_add(1);
    let b = x.wrapping_add(2);
    let c = x.wrapping_add(3);
    let d = x.wrapping_add(4);
    let e = x.wrapping_add(5);
    let f = x.wrapping_add(6);
    let g = x.wrapping_add(7);
    let h = x.wrapping_add(8);
    let i = x.wrapping_add(9);
    let j = x.wrapping_add(10);
    let k = x.wrapping_add(11);
    cb(x) ^ a ^ b ^ c ^ d ^ e ^ f ^ g ^ h ^ i ^ j ^ k
}
#[inline(never)]
pub fn signed(x: i128, y: i128) -> i128 {
    let a = x.wrapping_add(1);
    let b = x.wrapping_add(2);
    let c = x.wrapping_add(3);
    let d = x.wrapping_add(4);
    let e = x.wrapping_add(5);
    let f = x.wrapping_add(6);
    let g = x.wrapping_add(7);
    let h = x.wrapping_add(8);
    let i = x.wrapping_add(9);
    let j = x.wrapping_add(10);
    (x / y) ^ a ^ b ^ c ^ d ^ e ^ f ^ g ^ h ^ i ^ j
}
#[inline(never)]
pub fn mixed(x: u128, y: u64, z: u128, w: u128) -> u128 {
    let a = x.wrapping_add(1);
    let b = x.wrapping_add(2);
    let c = x.wrapping_add(3);
    let d = x.wrapping_add(4);
    let e = x.wrapping_add(5);
    let f = x.wrapping_add(6);
    let g = x.wrapping_add(7);
    let h = x.wrapping_add(8);
    let i = x.wrapping_add(9);
    let j = x.wrapping_add(10);
    (z.wrapping_add(w) ^ y as u128) ^ a ^ b ^ c ^ d ^ e ^ f ^ g ^ h ^ i ^ j
}
