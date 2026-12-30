//! A Rust ABI virtual call can unwind, so it cannot cross a C frame.
pub trait Callback {
    fn eval(&self, x: u32) -> u32;
}

#[inline(never)]
pub fn gpu_invalid(obj: &dyn Callback, x: u32) -> u32 {
    obj.eval(x)
}
