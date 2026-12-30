#![no_std]

#[inline(never)]
pub fn combined(total: &mut u32, step: &u32, count: u32) -> u32 {
    accumulate(total, step, count);
    triangular(total, count)
}

#[inline(never)]
pub fn triangular(total: &mut u32, count: u32) -> u32 {
    for i in 0..count {
        *total += i;
    }
    *total
}

#[unsafe(no_mangle)]
#[inline(never)]
pub extern "C" fn accumulate(total: &mut u32, step: &u32, count: u32) -> u32 {
    let mut i = 0;
    while i < count {
        *total += *step;
        i += 1;
    }
    *total
}

#[unsafe(no_mangle)]
pub extern "C" fn mix(left: &mut u32, right: &mut u32, mut rounds: u32) -> u32 {
    while rounds != 0 {
        if *left < *right {
            *left += *right;
        } else {
            *right = *right * 3 + *left;
        }
        rounds -= 1;
    }
    *left ^ *right
}

#[unsafe(no_mangle)]
pub extern "C" fn local_ref(a: u32, b: u32) -> u32 {
    let mut value = a;
    let ptr = &mut value;
    *ptr += b;
    value
}
