fn main() {
    let mut state = 7u64;
    for i in 0..65536u32 {
        state = state.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(1);
        let x = match i % 17 {
            0 => 0,
            1 => u64::MAX,
            2 => 1 << 63,
            3 => 1 << 31,
            _ => state,
        };
        let y = state.rotate_right(i);
        let expected = match i {
            0 => Some(0),
            1 | 3 => Some(u64::MAX),
            5..=13 => Some(1 << 63),
            _ => None,
        };
        assert_eq!(scalars::optional_constant(i), expected);
        let valid = i & 1 == 0;
        let a = if valid { Ok(x as u32) } else { Err(x as i32) };
        let b = if i & 2 == 0 {
            Ok(y as u32)
        } else {
            Err(y as i32)
        };
        let signed = |r: Result<u32, i32>| r.map(|n| n as i32).map_err(|e| e as u32);
        assert_eq!(
            scalars::try_widen(a, b),
            a.and_then(|m| b.map(|n| m as u64 + n as u64))
                .map_err(i64::from)
        );
        assert_eq!(
            scalars::try32(signed(a), signed(b)),
            signed(a).and_then(|m| signed(b).map(|n| m.wrapping_sub(n)))
        );
        assert_eq!(
            scalars::opt32(signed(a).ok(), signed(b).ok()),
            signed(a)
                .ok()
                .zip(signed(b).ok())
                .map(|(m, n)| m.wrapping_add(n))
        );
        let wide = a.map(|_| x);
        let narrow = a.map_err(|_| x as i64);
        let other = b.map_err(|_| y as i64);
        assert_eq!(
            scalars::mixed(wide.map_err(|e| e as u32), y),
            wide.map(|n| n.wrapping_add(y)).map_err(|e| e as u32)
        );
        assert_eq!(
            scalars::reversed(narrow, y as u32),
            narrow.map(|n| n.wrapping_sub(y as u32))
        );
        assert_eq!(scalars::widen_mixed(wide), wide.map_err(i64::from));
        assert_eq!(
            scalars::select_mixed(narrow, other, i & 4 == 0),
            if i & 4 == 0 { narrow } else { other }
        );
        assert_eq!(
            scalars::combined(wide, b),
            wide.and_then(|m| b.map(|n| m.wrapping_add(n as u64)))
        );
        let result = if valid { Ok(x) } else { Err(y as i64) };
        assert_eq!(
            scalars::stack_mixed(a, b, state, wide),
            a.and_then(|m| b
                .and_then(|n| wide.map(|w| w.wrapping_add(state).wrapping_add((m ^ n) as u64))))
        );
        assert_eq!(
            scalars::const_mixed(i),
            match i {
                0 => Ok(u64::MAX),
                1 => Err(i32::MIN),
                2 => Err(i32::MAX),
                _ => Ok(0),
            }
        );
        assert_eq!(
            scalars::const32(i),
            match i {
                0 => Some(i32::MIN),
                1 => Some(i32::MAX),
                _ => None,
            }
        );
        assert_eq!(
            scalars::word_result(x, y as i64, valid),
            result
                .map(|n| n.wrapping_add(1))
                .map_err(|e| e.wrapping_sub(1))
        );
        assert_eq!(
            scalars::result_constant(i),
            match i {
                0 => Ok(0),
                1 => Err(0),
                2 => Ok(usize::MAX),
                _ => Err(isize::MIN),
            }
        );
        assert_eq!(
            scalars::result_map(result, y),
            result.map(|n| n.wrapping_add(y))
        );
        assert_eq!(scalars::result_or(result, y), result.unwrap_or(y));
        assert_eq!(
            scalars::optional_or(result.ok(), y),
            result.ok().unwrap_or(y)
        );
        assert_eq!(scalars::result_to_option(result), result.ok());
        let second = if i & 2 == 0 { Ok(y) } else { Err(!x as i64) };
        let third = (i & 4 == 0).then_some(state);
        assert_eq!(
            scalars::result_try(result, second, state),
            result.and_then(|a| second.map(|b| a.wrapping_add(b).wrapping_add(state)))
        );
        assert_eq!(
            scalars::optional_try(result.ok(), second.ok(), third),
            result
                .ok()
                .zip(second.ok())
                .zip(third)
                .map(|((a, b), c)| a.wrapping_add(b).wrapping_add(c))
        );
        assert_eq!(
            scalars::optional_sum(x, y, valid),
            valid.then_some(x.wrapping_add(y))
        );
        let signed = x as i64;
        assert_eq!(
            scalars::optional_signed(signed),
            (signed < 0).then_some(signed)
        );
        assert_eq!(
            scalars::optional_index(x as usize, y as usize),
            (x < y).then_some(x as usize)
        );
        assert_eq!(
            scalars::optional_offset(x as isize),
            (x != 0).then_some((x as isize).wrapping_sub(1))
        );
        let (a, b) = (x as i32, y as i32);
        let (p, q) = (x as i64, y as i64);
        let input = [x as u32, y as u32, 0x7ffe0001];
        let index = if i % 9 == 0 {
            usize::MAX
        } else {
            (i % 5) as usize
        };
        assert_eq!(
            scalars::read(&input, index, i),
            input.get(index).copied().unwrap_or(i)
        );
        let mut result = [x, y];
        let mut reference = result;
        let old = reference
            .get_mut(index)
            .map(|s| std::mem::replace(s, state))
            .unwrap_or(state);
        assert_eq!(scalars::replace(&mut result, index, state), old);
        assert_eq!(result, reference);
        assert_eq!(
            scalars::tuple((input[0], input[1]), i),
            input[0].wrapping_mul(i) ^ input[1]
        );
        let (mut left, mut right) = (p, q);
        let expected = p.wrapping_mul(q).wrapping_add(i as i64);
        let last = (q >> 3) ^ expected;
        assert_eq!(
            scalars::update(&mut left, q, &(i as i64), &mut right),
            expected.wrapping_sub(last)
        );
        assert_eq!((left, right), (expected, last));
        assert_eq!(
            scalars::signed(a, b),
            if a < b {
                a.wrapping_mul(17).wrapping_sub(b)
            } else {
                !a.wrapping_add(b)
            }
        );
        let t = p.wrapping_shr(i) ^ q.wrapping_shl(i);
        assert_eq!(
            scalars::long(p, q, i),
            if t >= q {
                t.wrapping_sub(p)
            } else {
                t.wrapping_neg()
            }
        );
        let k = i % 16;
        assert_eq!(
            scalars::select(k, b as u32),
            match k {
                1 => (b as u32) << 1,
                3 => (b as u32) >> 3,
                11 => (b as u32) ^ 0xff007f,
                _ => b as u32 & k,
            }
        );
        assert_eq!(
            scalars::widen(a, b as u32, p, y),
            (a as i64).wrapping_add(p) as u64 ^ (b as u32 as u64).wrapping_mul(y)
        );
        let mut r = x;
        for _ in 0..i % 63 {
            r = r.wrapping_mul(13) ^ (r >> 11);
        }
        assert_eq!(scalars::fold(x, i % 63), r);
        assert_eq!(scalars::narrow(x, q), a.wrapping_sub(b));
        assert_eq!(scalars::minimum(p, q), p.min(q));
        let f = f32::from_bits(x as u32);
        let g = f32::from_bits(y as u32);
        let h = f64::from_bits(x);
        let j = f64::from_bits(y);
        let actual = scalars::real(f, g, -1.25, g);
        let expected = (f * g - 1.25) / g;
        assert!(actual.to_bits() == expected.to_bits() || (actual.is_nan() && expected.is_nan()));
        let actual = scalars::real64(h, j, i % 3, 2.75);
        let expected = if i % 3 == 0 {
            -h
        } else {
            (h - j) * 2.75 + 0.75
        };
        assert!(actual.to_bits() == expected.to_bits() || (actual.is_nan() && expected.is_nan()));
        assert_eq!(
            scalars::relation(h, j),
            if h == j {
                1
            } else if h < j {
                2
            } else if h > j {
                3
            } else {
                4
            }
        );
        assert_eq!(scalars::different(f, g), u32::from(f != g));
    }
    for a in [
        f64::NAN,
        0.0,
        -0.0,
        f64::INFINITY,
        f64::NEG_INFINITY,
        1.0,
        -1.0,
    ] {
        for b in [
            f64::NAN,
            0.0,
            -0.0,
            f64::INFINITY,
            f64::NEG_INFINITY,
            1.0,
            -1.0,
        ] {
            assert_eq!(
                scalars::relation(a, b),
                if a == b {
                    1
                } else if a < b {
                    2
                } else if a > b {
                    3
                } else {
                    4
                }
            );
            assert_eq!(scalars::different(a as f32, b as f32), u32::from(a != b));
        }
    }
    assert_eq!(scalars::read(&[], 0, 17), 17);
    assert_eq!(scalars::replace(&mut [], usize::MAX, 17), 17);
    println!("65536 scalar differential cases, empty slices and 49 floating-point pairs passed");
}
