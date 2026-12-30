#![no_std]
pub struct MayPanic<'a>(pub &'a mut u32);
impl Drop for MayPanic<'_> {
    #[inline(never)]
    fn drop(&mut self) {
        if *self.0 == 0 {
            panic!("drop failed");
        }
    }
}
#[inline(never)]
pub fn run(dst: &mut u32, f: fn(u32) -> u32) -> u32 {
    let _guard = MayPanic(dst);
    f(1)
}
