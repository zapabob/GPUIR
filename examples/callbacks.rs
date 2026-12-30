#![no_std]
#[inline(never)]
pub fn fold(f: fn(u64, u64) -> u64, mut x: u64, mut count: u32, step: u64) -> u64 {
    while count != 0 {
        x = f(x, step);
        count -= 1;
    }
    x
}
#[inline(never)]
pub fn twice(f: fn(u32) -> u32, x: u32) -> u32 {
    f(f(x)) + x
}
#[inline(never)]
pub fn mix(f: fn(u64, u64, u64, u64) -> u64, x: u64, y: u64, z: u64) -> u64 {
    f(x, y, z, 0x123456789abcdef0) ^ x ^ y ^ z
}
#[inline(never)]
pub fn checked(f: fn(usize) -> usize, data: &[u32], index: usize) -> u32 {
    data[f(index)]
}

pub trait Transform {
    fn apply(&self, x: u64) -> u64;
    fn bias(&self) -> u64;
}
#[inline(never)]
pub fn dispatch(t: &dyn Transform, x: u64) -> u64 {
    t.apply(x) ^ t.bias()
}

#[inline(never)]
pub fn nested(x: u64, n: u32, divisor: u64) -> u64 {
    if n == 0 {
        return x / divisor;
    }
    nested(x + 17, n - 1, divisor) ^ x
}
#[inline(never)]
pub fn start(x: u64, n: u32) -> u64 {
    nested(x, n, 3) + 1
}
