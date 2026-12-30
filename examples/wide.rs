#![no_std]
// With the return place this occupies every bit of the CUDA liveness mask.
#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub fn last_word(
    _a1: u128,
    _a2: u128,
    _a3: u128,
    _a4: u128,
    _a5: u128,
    _a6: u128,
    _a7: u128,
    _a8: u128,
    _a9: u128,
    _a10: u128,
    _a11: u128,
    _a12: u128,
    _a13: u128,
    _a14: u128,
    _a15: u128,
    _a16: u128,
    _a17: u128,
    _a18: u128,
    _a19: u128,
    _a20: u128,
    _a21: u128,
    _a22: u128,
    _a23: u128,
    _a24: u128,
    _a25: u128,
    _a26: u128,
    _a27: u128,
    _a28: u128,
    _a29: u128,
    _a30: u128,
    _a31: u128,
    _a32: u128,
    _a33: u128,
    _a34: u128,
    _a35: u128,
    _a36: u128,
    _a37: u128,
    _a38: u128,
    _a39: u128,
    _a40: u128,
    _a41: u128,
    _a42: u128,
    _a43: u128,
    _a44: u128,
    _a45: u128,
    _a46: u128,
    _a47: u128,
    _a48: u128,
    _a49: u128,
    _a50: u128,
    _a51: u128,
    _a52: u128,
    _a53: u128,
    _a54: u128,
    _a55: u128,
    _a56: u128,
    _a57: u128,
    _a58: u128,
    _a59: u128,
    _a60: u128,
    _a61: u128,
    _a62: u128,
    last: u128,
) -> u128 {
    last
}
#[inline(never)]
pub fn triple(a: u128, b: u128, c: u128) -> u128 {
    a.wrapping_mul(b).wrapping_add(c)
}
#[inline(never)]
pub fn split_pair(a: u128, b: u64, c: u128, d: i16) -> u128 {
    a.wrapping_sub(c) ^ ((b as u128) << 64) ^ d as u128
}
#[inline(never)]
pub fn stack_mix(a: i8, b: i32, c: u16, d: i128, e: i64, f: u128, g: u8) -> i128 {
    let small = (a as i128).wrapping_mul(b as i128).wrapping_add(c as i128);
    d.wrapping_mul(small).wrapping_add(e as i128) ^ (f as i128) ^ (g as i128)
}
#[inline(never)]
pub fn update(a: u128, b: u128, mut x: u128, mut n: u32) -> u128 {
    while n != 0 {
        x = x.wrapping_mul(a).wrapping_add(b);
        n = n.wrapping_sub(1);
    }
    x
}
#[inline(never)]
pub fn divide_sum(a: u128, b: u128, c: u128) -> u128 {
    let value = a.wrapping_add(b);
    value / c
}
#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub fn many(
    a: u128,
    b: u128,
    c: u128,
    d: u128,
    e: u128,
    f: u128,
    g: u128,
    h: u128,
    i: u128,
    j: u128,
    k: u128,
    l: u128,
) -> u128 {
    a.wrapping_mul(b)
        ^ c.wrapping_sub(d)
        ^ e.wrapping_mul(f)
        ^ g.wrapping_add(h)
        ^ i.wrapping_sub(j)
        ^ k.wrapping_mul(l)
}
#[inline(never)]
pub fn prefix(a: i32, b: u128) -> u128 {
    (a as u128).wrapping_add(b)
}
#[inline(never)]
pub fn suffix(a: u128, b: i16) -> i64 {
    (a as i64).wrapping_add(b as i64)
}
#[inline(never)]
pub fn expand(a: i64, b: u32) -> i128 {
    (a as i128).wrapping_mul(b as i128)
}
#[inline(never)]
pub fn fold(a: u128, b: u128) -> u32 {
    (a >> 64) as u32 ^ b as u32
}
#[inline(never)]
pub fn narrow(a: u128, b: u8) -> i128 {
    let x = (a as i8).wrapping_add(b as i8);
    let y = x.wrapping_mul(-3);
    if y < -7 {
        y as i128
    } else {
        (y as u8) as i128
    }
}
#[inline(never)]
pub fn shifted(a: i128, b: u32) -> i128 {
    (a as i32).wrapping_shr(b) as i128
}
#[inline(never)]
pub fn convert(a: i8, b: u16) -> u128 {
    (a as u128) ^ ((b as u128) << 100)
}
#[inline(never)]
pub fn promoted(a: u64, b: isize) -> i128 {
    (a as i128).wrapping_sub(b as i128)
}
#[inline(never)]
pub fn signed_case(a: i128, b: u128) -> u128 {
    match a as i16 {
        -1 => b,
        -32768 => !b,
        _ => b.wrapping_add(a as u128),
    }
}
#[inline(never)]
pub fn flag(a: i128, b: u128) -> bool {
    (a as u128) <= b
}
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
