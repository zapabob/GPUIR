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
