#![no_std]
#[inline(never)]
pub fn polynomial(value: &mut u32, step: &u32, n: u32) -> u32 {
    let mut i = 0;
    while i < n {
        *value += i * 7 + *step * 11 + 13;
        i += 1;
    }
    *value
}
#[inline(never)]
pub fn scaled(x: &mut u32, y: &mut u32, mut n: u32) -> u32 {
    while n != 0 {
        if *x <= *y {
            *x += *y * 4;
        } else {
            *y = *y * 7 + *x;
        }
        n -= 1;
    }
    *x | *y
}
#[inline(never)]
pub fn affine(x: u32, y: u32) -> u32 {
    x * 123 - y * 73 + 19
}
#[inline(never)]
pub fn variant(x: u32, y: u32) -> Result<u32, u32> {
    if x >= y {
        Ok(x + y)
    } else {
        Err(x)
    }
}
#[inline(never)]
pub fn non_linear(x: &mut u32, n: u32) -> u32 {
    for i in 0..n {
        *x = *x * 3 + i;
    }
    *x
}
