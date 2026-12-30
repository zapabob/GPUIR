fn mixed(a: u128, b: u128) {
    let c = a.rotate_left(57) ^ b.rotate_right(29);
    assert_eq!(wide::triple(a, b, c), a.wrapping_mul(b).wrapping_add(c));
    assert_eq!(
        wide::split_pair(a, b as u64, c, a as i16),
        a.wrapping_sub(c) ^ (b << 64) ^ a as i16 as u128
    );
    let small = (a as i8 as i128) * (b as i32 as i128) + c as u16 as i128;
    let d = c as i128;
    let e = b as i64;
    let g = (c >> 56) as u8;
    assert_eq!(
        wide::stack_mix(a as i8, b as i32, c as u16, d, e, a, g),
        d.wrapping_mul(small).wrapping_add(e as i128) ^ a as i128 ^ g as i128
    );
    let n = b as u32 & 15;
    let mut x = c;
    for _ in 0..n {
        x = x.wrapping_mul(a).wrapping_add(b);
    }
    assert_eq!(wide::update(a, b, c, n), x);
    assert_eq!(wide::divide_sum(a, b, c | 1), a.wrapping_add(b) / (c | 1));
    assert_eq!(
        wide::many(a, b, c, !a, !b, !c, b, a, !a, c, !b, a),
        a.wrapping_mul(b)
            ^ c.wrapping_sub(!a)
            ^ (!b).wrapping_mul(!c)
            ^ b.wrapping_add(a)
            ^ (!a).wrapping_sub(c)
            ^ (!b).wrapping_mul(a)
    );
    assert_eq!(
        wide::prefix(a as i32, b),
        (a as i32 as u128).wrapping_add(b)
    );
    assert_eq!(
        wide::suffix(a, b as i16),
        (a as i64).wrapping_add(b as i16 as i64)
    );
    assert_eq!(
        wide::expand(a as i64, b as u32),
        (a as i64 as i128) * (b as u32 as i128)
    );
    assert_eq!(wide::fold(a, b), ((a >> 64) ^ b) as u32);
    let v = (a as i8).wrapping_add(b as i8).wrapping_mul(-3);
    assert_eq!(
        wide::narrow(a, b as u8),
        if v < -7 { v as i128 } else { v as u8 as i128 }
    );
    assert_eq!(
        wide::shifted(a as i128, b as u32),
        (a as i32).wrapping_shr(b as u32) as i128
    );
    assert_eq!(
        wide::convert(a as i8, b as u16),
        a as i8 as u128 ^ ((b & 65535) << 100)
    );
    assert_eq!(
        wide::promoted(a as u64, b as isize),
        a as u64 as i128 - b as isize as i128
    );
    assert_eq!(
        wide::signed_case(a as i128, b),
        match a as i16 {
            -1 => b,
            i16::MIN => !b,
            _ => b.wrapping_add(a),
        }
    );
    assert_eq!(wide::flag(a as i128, b), a <= b);
}
fn check(a: u128, b: u128) {
    mixed(a, b);
    use std::panic::catch_unwind;
    assert_eq!(catch_unwind(|| wide::quotient(a, b)).ok(), a.checked_div(b));
    assert_eq!(catch_unwind(|| wide::residue(a, b)).ok(), a.checked_rem(b));
    let (x, y) = (a as i128, b as i128);
    assert_eq!(wide::guarded(a, b), a.checked_div(b).unwrap_or(a));
    let chosen = if x < y { x.wrapping_mul(y) } else { x ^ y };
    assert_eq!(wide::choose(x, y), chosen.wrapping_add(x));
    assert_eq!(wide::distances(a, b), a.abs_diff(b));
    assert_eq!(
        wide::classify(a, b),
        match a {
            0 => b,
            0x10000000000000000 => !b,
            u128::MAX => b.wrapping_add(1),
            _ => a ^ b,
        }
    );
    let mut term = a;
    let mut total = 0u128;
    let n = b & 31;
    for i in 0..n {
        total = if term & 1 == 0 {
            total.wrapping_add(term)
        } else {
            total ^ term
        };
        term = term.wrapping_mul(3).wrapping_add(i);
    }
    assert_eq!(wide::series(a, n), total);
    let d = b ^ 1;
    assert_eq!(
        catch_unwind(|| wide::combined(a, b)).ok(),
        a.wrapping_mul(b)
            .checked_div(d)
            .map(|q| (q ^ b).wrapping_add(a % d))
    );
    assert_eq!(
        catch_unwind(|| wide::signed_combined(x, y)).ok(),
        x.checked_div(y)
            .map(|q| q.wrapping_mul(x % y).wrapping_add(x))
    );
    assert_eq!(
        catch_unwind(|| wide::successive(x, y)).ok(),
        x.checked_rem(y.wrapping_add(1))
            .and_then(|r| x.checked_div(y).map(|q| r.wrapping_sub(q)))
    );
    let shared = a ^ b;
    assert_eq!(
        wide::shared(a, b),
        a.wrapping_mul(shared).wrapping_add(b >> 17) ^ shared
    );
    assert_eq!(
        wide::negative(x, y),
        (!x).wrapping_sub(y).wrapping_mul(x >> 63)
    );
    assert_eq!(
        wide::offset(a, b),
        0x123456789abcdef0fedcba9876543211u128.wrapping_sub(b | (a << 65))
    );
    assert_eq!(wide::invert_sum(x, y), x.wrapping_add(y).wrapping_neg());
    let sum = a.wrapping_add(b);
    let diff = a.wrapping_sub(b);
    let mixed = sum.wrapping_mul(diff) ^ ((sum >> 73) | (diff << 55));
    assert_eq!(
        wide::branches(a, b),
        mixed.wrapping_mul(a & !b).wrapping_add(sum ^ diff)
    );
    assert_eq!(
        catch_unwind(|| wide::signed_quotient(x, y)).ok(),
        x.checked_div(y)
    );
    assert_eq!(
        catch_unwind(|| wide::signed_residue(x, y)).ok(),
        x.checked_rem(y)
    );
    assert_eq!(wide::product(a, b), a.wrapping_mul(b));
    assert_eq!(
        wide::signed_product(a as i128, b as i128),
        (a as i128).wrapping_mul(b as i128)
    );
    assert_eq!(
        wide::scale(a),
        a.wrapping_mul(0x123456789abcdef0fedcba9876543211)
    );
    assert_eq!(wide::high(a), a >> 64);
    check_shift(a, b as u32);
    assert_eq!(wide::add(a, b), a.wrapping_add(b));
    assert_eq!(wide::sub(a, b), a.wrapping_sub(b));
    assert_eq!(wide::and(a, b), a & b);
    assert_eq!(wide::or(a, b), a | b);
    assert_eq!(wide::xor(a, b), a ^ b);
    assert_eq!(wide::mask(a), a ^ 0xfedcba98765432100123456789abcdef);
    assert_eq!(
        wide::signed(a as i128, b as i128),
        (a as i128).wrapping_add(b as i128)
    );
}
fn check_shift(a: u128, count: u32) {
    assert_eq!(wide::left(a, count), a.wrapping_shl(count));
    assert_eq!(wide::right(a, count), a.wrapping_shr(count));
    assert_eq!(
        wide::arithmetic(a as i128, count),
        (a as i128).wrapping_shr(count)
    );
}
fn main() {
    let marker = 0x8fedcba987654321123456789abcdef0u128;
    assert_eq!(
        wide::last_word(
            1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24,
            25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46,
            47, 48, 49, 50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 60, 61, 62, marker
        ),
        marker
    );
    for width in [8, 16, 32, 64] {
        let sign = 1u128 << (width - 1);
        for a in [sign - 1, sign, sign + 1, sign * 2 - 1, sign * 2] {
            for b in [0, 1, 31, 32, 63, 64, 127, 128, sign, u128::MAX] {
                mixed(a, b);
                mixed(b, a);
            }
        }
    }
    use std::sync::Mutex;
    static PANICS: Mutex<Vec<(String, String, u32)>> = Mutex::new(Vec::new());
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|info| {
        if let Some(loc) = info.location() {
            PANICS.lock().unwrap().push((
                info.payload_as_str().unwrap_or_default().to_owned(),
                loc.file().to_owned(),
                loc.line(),
            ));
        }
    }));
    let edges = [
        0,
        1,
        u64::MAX as u128,
        1 << 64,
        i128::MAX as u128,
        1 << 127,
        u128::MAX,
    ];
    for a in edges {
        for count in 0..=256 {
            check_shift(a, count);
        }
        check_shift(a, u32::MAX);
        for b in edges {
            check(a, b);
        }
    }
    let mut x = 1u128;
    for _ in 0..65536 {
        let a = x;
        x = x
            .wrapping_mul(0x123456789abcdef0fedcba9876543211)
            .wrapping_add(12345);
        check(a, x);
        // Full-width random divisors rarely give a quotient larger than a word.
        check(a, (x as u32 | 1) as u128);
    }
    assert!(std::panic::catch_unwind(|| wide::successive(i128::MIN, -2)).is_err());
    assert!(std::panic::catch_unwind(|| wide::divide_sum(13, 8, 0)).is_err());
    std::panic::set_hook(hook);
    let panics = PANICS.lock().unwrap();
    assert_eq!(panics.len(), 61);
    for (detail, file, line) in panics.iter() {
        assert!(file.replace('\\', "/").ends_with("examples/wide.rs"));
        let source = include_str!("../../examples/wide.rs")
            .lines()
            .nth(*line as usize - 1)
            .unwrap()
            .trim();
        assert!(matches!(
            source,
            "value / c"
                | "value / divisor"
                | "value % divisor"
                | "let q = a.wrapping_mul(b) / d;"
                | "let q = a / b;"
                | "let r = a % d;"
        ));
        assert!(
            detail.contains(if source.contains('/') {
                "divide"
            } else {
                "remainder"
            }),
            "{detail}"
        );
    }
    assert_eq!(
        panics
            .iter()
            .filter(|(msg, _, _)| msg.contains("overflow"))
            .count(),
        4
    );
    println!("65536 full-width and 65536 small-divisor pairs, 49 boundary pairs and 61 located panics passed");
}
