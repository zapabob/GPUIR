#![no_std]
pub struct Guard<'a>(pub &'a mut u32);
impl Drop for Guard<'_> {
    #[inline(never)]
    fn drop(&mut self) {
        *self.0 += 1;
    }
}
#[inline(never)]
pub fn guarded(dst: &mut u32, f: fn(u32) -> u32, x: u32) -> u32 {
    let _guard = Guard(dst);
    f(x) + 1
}
#[inline(never)]
pub fn nested(a: &mut u32, b: &mut u32, f: fn(u32) -> u32, x: u32) -> u32 {
    let _first = Guard(a);
    let y = f(x);
    let z = {
        let _second = Guard(b);
        f(y)
    };
    f(z)
}
pub struct Accumulator<'a>(pub &'a mut u64);
impl Drop for Accumulator<'_> {
    #[inline(never)]
    fn drop(&mut self) {
        *self.0 = *self.0 * 3 + 7;
    }
}
#[inline(never)]
pub fn divide(out: &mut u64, a: u64, b: u64) -> u64 {
    let _g = Accumulator(out);
    a / b
}
#[inline(never)]
pub fn triple(a: &mut u32, b: &mut u64, c: &mut u32, f: fn() -> u32) -> u32 {
    let _a = Guard(a);
    let _b = Accumulator(b);
    let _c = Guard(c);
    f()
}
