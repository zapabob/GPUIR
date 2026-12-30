#![no_std]

#[inline(never)]
pub fn optional_constant(index: u32) -> Option<u64> {
    match index {
        0 => Some(0),
        1 | 3 => Some(u64::MAX),
        5..=13 => Some(1 << 63),
        _ => None,
    }
}
#[inline(never)]
pub fn optional_sum(x: u64, y: u64, valid: bool) -> Option<u64> {
    if valid {
        Some(x.wrapping_add(y))
    } else {
        None
    }
}
#[inline(never)]
pub fn optional_signed(x: i64) -> Option<i64> {
    if x < 0 {
        Some(x)
    } else {
        None
    }
}
#[inline(never)]
pub fn optional_index(x: usize, limit: usize) -> Option<usize> {
    if x < limit {
        Some(x)
    } else {
        None
    }
}
#[inline(never)]
pub fn optional_offset(x: isize) -> Option<isize> {
    if x == 0 {
        None
    } else {
        Some(x.wrapping_sub(1))
    }
}

#[inline(never)]
pub fn read(data: &[u32], index: usize, alt: u32) -> u32 {
    if index < data.len() {
        data[index]
    } else {
        alt
    }
}
#[inline(never)]
pub fn replace(data: &mut [u64], index: usize, x: u64) -> u64 {
    if index < data.len() {
        let old = data[index];
        data[index] = x;
        old
    } else {
        x
    }
}
#[inline(never)]
pub fn tuple(p: (u32, u32), k: u32) -> u32 {
    (p.0 * k) ^ p.1
}

#[inline(never)]
pub fn update(x: &mut i64, scale: i64, bias: &i64, y: &mut i64) -> i64 {
    *x = *x * scale + *bias;
    *y = (*y >> 3) ^ *x;
    *x - *y
}

#[inline(never)]
pub fn real(a: f32, b: f32, c: f32, d: f32) -> f32 {
    (a * b + c) / d
}

#[inline(never)]
pub fn real64(a: f64, b: f64, n: u32, d: f64) -> f64 {
    if n == 0 {
        -a
    } else {
        (a - b) * d + 0.75
    }
}

#[inline(never)]
pub fn relation(a: f64, b: f64) -> u32 {
    if a == b {
        1
    } else if a < b {
        2
    } else if a > b {
        3
    } else {
        4
    }
}

#[inline(never)]
pub fn different(a: f32, b: f32) -> u32 {
    if a != b {
        1
    } else {
        0
    }
}

#[inline(never)]
pub fn signed(a: i32, b: i32) -> i32 {
    if a < b {
        a * 17 - b
    } else {
        !(a + b)
    }
}
#[inline(never)]
pub fn long(a: i64, b: i64, n: u32) -> i64 {
    let t = (a >> n) ^ (b << n);
    if t >= b {
        t - a
    } else {
        -t
    }
}
#[inline(never)]
pub fn select(x: u32, n: u32) -> u32 {
    match x {
        1 => n << x,
        3 => n >> x,
        11 => n ^ 0xff007f,
        _ => n & x,
    }
}
#[inline(never)]
pub fn widen(a: i32, b: u32, c: i64, d: u64) -> u64 {
    ((a as i64 + c) as u64) ^ ((b as u64) * d)
}
#[inline(never)]
pub fn fold(mut a: u64, mut n: u32) -> u64 {
    while n != 0 {
        a = (a * 13) ^ (a >> 11);
        n -= 1;
    }
    a
}
#[inline(never)]
pub fn narrow(x: u64, y: i64) -> i32 {
    (x as i32) - (y as i32)
}
#[inline(never)]
pub fn choose<T: Copy + PartialOrd>(x: T, y: T) -> T {
    if x < y {
        x
    } else {
        y
    }
}
#[inline(never)]
pub fn minimum(x: i64, y: i64) -> i64 {
    choose(x, y)
}
#[inline(never)]
pub fn word_result(x: u64, y: i64, valid: bool) -> Result<u64, i64> {
    if valid {
        Ok(x.wrapping_add(1))
    } else {
        Err(y.wrapping_sub(1))
    }
}
#[inline(never)]
pub fn result_constant(x: u32) -> Result<usize, isize> {
    match x {
        0 => Ok(0),
        1 => Err(0),
        2 => Ok(usize::MAX),
        _ => Err(isize::MIN),
    }
}
#[inline(never)]
pub fn result_map(x: Result<u64, i64>, delta: u64) -> Result<u64, i64> {
    match x {
        Ok(n) => Ok(n.wrapping_add(delta)),
        Err(e) => Err(e),
    }
}
#[inline(never)]
pub fn result_or(x: Result<u64, i64>, fallback: u64) -> u64 {
    match x {
        Ok(n) => n,
        Err(_) => fallback,
    }
}
#[inline(never)]
pub fn optional_or(x: Option<u64>, fallback: u64) -> u64 {
    match x {
        Some(n) => n,
        None => fallback,
    }
}
#[inline(never)]
pub fn result_to_option(x: Result<u64, i64>) -> Option<u64> {
    x.ok()
}
#[inline(never)]
pub fn result_try(x: Result<u64, i64>, y: Result<u64, i64>, z: u64) -> Result<u64, i64> {
    Ok(x?.wrapping_add(y?).wrapping_add(z))
}
#[inline(never)]
pub fn optional_try(x: Option<u64>, y: Option<u64>, z: Option<u64>) -> Option<u64> {
    Some(x?.wrapping_add(y?).wrapping_add(z?))
}
#[inline(never)]
pub fn try_widen(x: Result<u32, i32>, y: Result<u32, i32>) -> Result<u64, i64> {
    Ok(u64::from(x?).wrapping_add(u64::from(y?)))
}
#[inline(never)]
pub fn try32(x: Result<i32, u32>, y: Result<i32, u32>) -> Result<i32, u32> {
    Ok(x?.wrapping_sub(y?))
}
#[inline(never)]
pub fn opt32(x: Option<i32>, y: Option<i32>) -> Option<i32> {
    Some(x?.wrapping_add(y?))
}
#[inline(never)]
pub fn mixed(x: Result<u64, u32>, y: u64) -> Result<u64, u32> {
    Ok(x?.wrapping_add(y))
}
#[inline(never)]
pub fn reversed(x: Result<u32, i64>, y: u32) -> Result<u32, i64> {
    Ok(x?.wrapping_sub(y))
}
#[inline(never)]
pub fn widen_mixed(x: Result<u64, i32>) -> Result<u64, i64> {
    Ok(x?)
}
#[inline(never)]
pub fn select_mixed(x: Result<u32, i64>, y: Result<u32, i64>, choose_x: bool) -> Result<u32, i64> {
    if choose_x {
        x
    } else {
        y
    }
}
#[inline(never)]
pub fn combined(x: Result<u64, i32>, y: Result<u32, i32>) -> Result<u64, i32> {
    Ok(x?.wrapping_add(u64::from(y?)))
}
#[inline(never)]
pub fn stack_mixed(
    a: Result<u32, i32>,
    b: Result<u32, i32>,
    state: u64,
    w: Result<u64, i32>,
) -> Result<u64, i32> {
    let bits = a? ^ b?;
    Ok(w?.wrapping_add(state).wrapping_add(u64::from(bits)))
}
#[inline(never)]
pub fn const_mixed(i: u32) -> Result<u64, i32> {
    match i {
        0 => Ok(u64::MAX),
        1 => Err(i32::MIN),
        2 => Err(i32::MAX),
        _ => Ok(0),
    }
}
#[inline(never)]
pub fn const32(i: u32) -> Option<i32> {
    match i {
        0 => Some(i32::MIN),
        1 => Some(i32::MAX),
        _ => None,
    }
}
