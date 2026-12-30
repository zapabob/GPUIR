#![no_std]
#[inline(never)]
pub fn guarded(a: u128, b: u128) -> u128 {
    if b == 0 {
        a
    } else {
        a / b
    }
}
#[inline(never)]
pub fn choose(a: i128, b: i128) -> i128 {
    let m = if a < b { a.wrapping_mul(b) } else { a ^ b };
    m.wrapping_add(a)
}
#[inline(never)]
pub fn distances(a: u128, b: u128) -> u128 {
    if a >= b {
        a.wrapping_sub(b)
    } else {
        b.wrapping_sub(a)
    }
}
#[inline(never)]
pub fn series(mut x: u128, n: u128) -> u128 {
    let mut i = 0u128;
    let mut total = 0u128;
    while i < n {
        if x & 1 == 0 {
            total = total.wrapping_add(x)
        } else {
            total ^= x;
        }
        x = x.wrapping_mul(3).wrapping_add(i);
        i = i.wrapping_add(1);
    }
    total
}
#[inline(never)]
pub fn classify(x: u128, y: u128) -> u128 {
    match x {
        0 => y,
        0x10000000000000000 => !y,
        u128::MAX => y.wrapping_add(1),
        _ => x ^ y,
    }
}
#[inline(never)]
pub fn add(a: u128, b: u128) -> u128 {
    a + b
}
#[inline(never)]
pub fn sub(a: u128, b: u128) -> u128 {
    a - b
}
#[inline(never)]
pub fn and(a: u128, b: u128) -> u128 {
    a & b
}
#[inline(never)]
pub fn or(a: u128, b: u128) -> u128 {
    a | b
}
#[inline(never)]
pub fn xor(a: u128, b: u128) -> u128 {
    a ^ b
}
#[inline(never)]
pub fn mask(a: u128) -> u128 {
    a ^ 0xfedcba98765432100123456789abcdef
}
#[inline(never)]
pub fn signed(a: i128, b: i128) -> i128 {
    a + b
}
#[inline(never)]
pub fn product(a: u128, b: u128) -> u128 {
    a.wrapping_mul(b)
}
#[inline(never)]
pub fn signed_product(a: i128, b: i128) -> i128 {
    a.wrapping_mul(b)
}
#[inline(never)]
pub fn scale(a: u128) -> u128 {
    a.wrapping_mul(0x123456789abcdef0fedcba9876543211)
}
#[inline(never)]
pub fn left(a: u128, b: u32) -> u128 {
    a.wrapping_shl(b)
}
#[inline(never)]
pub fn right(a: u128, b: u32) -> u128 {
    a.wrapping_shr(b)
}
#[inline(never)]
pub fn arithmetic(a: i128, b: u32) -> i128 {
    a.wrapping_shr(b)
}
#[inline(never)]
pub fn high(a: u128) -> u128 {
    a >> 64
}
#[inline(never)]
pub fn quotient(value: u128, divisor: u128) -> u128 {
    value / divisor
}
#[inline(never)]
pub fn residue(value: u128, divisor: u128) -> u128 {
    value % divisor
}
#[inline(never)]
pub fn signed_quotient(value: i128, divisor: i128) -> i128 {
    value / divisor
}
#[inline(never)]
pub fn signed_residue(value: i128, divisor: i128) -> i128 {
    value % divisor
}
#[inline(never)]
pub fn combined(a: u128, b: u128) -> u128 {
    let d = b ^ 1;
    let q = a.wrapping_mul(b) / d;
    (q ^ b).wrapping_add(a % d)
}
#[inline(never)]
pub fn signed_combined(a: i128, b: i128) -> i128 {
    let q = a / b;
    q.wrapping_mul(a % b).wrapping_add(a)
}
#[inline(never)]
pub fn successive(a: i128, b: i128) -> i128 {
    let d = b.wrapping_add(1);
    let r = a % d;
    let q = a / b;
    r.wrapping_sub(q)
}
#[inline(never)]
pub fn shared(a: u128, b: u128) -> u128 {
    let x = a ^ b;
    let y = a.wrapping_mul(x);
    y.wrapping_add(b >> 17) ^ x
}
#[inline(never)]
pub fn negative(a: i128, b: i128) -> i128 {
    (!a).wrapping_sub(b).wrapping_mul(a >> 63)
}
#[inline(never)]
pub fn offset(a: u128, b: u128) -> u128 {
    0x123456789abcdef0fedcba9876543211u128.wrapping_sub(b | (a << 65))
}
#[inline(never)]
pub fn invert_sum(a: i128, b: i128) -> i128 {
    a.wrapping_add(b).wrapping_neg()
}
#[inline(never)]
pub fn branches(a: u128, b: u128) -> u128 {
    let x = a.wrapping_add(b);
    let y = a.wrapping_sub(b);
    let z = x.wrapping_mul(y);
    let w = (x >> 73) | (y << 55);
    (z ^ w).wrapping_mul(a & !b).wrapping_add(x ^ y)
}
