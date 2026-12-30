use conversions::{AppCode, ParseCode};

fn reference(n: i32) -> i64 {
    i64::from(n) * 17 - 31
}

fn main() {
    let mut state = 17u64;
    for i in 0..65536u32 {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
        let x = match i % 13 {
            0 => i32::MIN,
            1 => i32::MAX,
            2 => 0,
            3 => -1,
            _ => state as i32,
        };
        let y = (state >> 32) as i32;
        let a = if i & 1 == 0 { Ok(x as u32) } else { Err(x) };
        let b = if i & 2 == 0 { Ok(y as u32) } else { Err(y) };
        let decode = |e: AppCode| e.0;
        assert_eq!(
            conversions::convert(a.map_err(ParseCode), b.map_err(ParseCode)).map_err(decode),
            a.and_then(|m| b.map(|n| u64::from(m) + u64::from(n)))
                .map_err(reference)
        );
        let mixed = a.map(|_| state);
        assert_eq!(
            conversions::convert_mixed(mixed.map_err(ParseCode)).map_err(decode),
            mixed.map_err(reference)
        );
        assert_eq!(
            conversions::map_code(a.map_err(ParseCode)).map_err(decode),
            a.map_err(reference)
        );
        assert_eq!(
            conversions::inline_code(a.map_err(|e| e as u32)).map_err(|e| e.0),
            a.map(u64::from)
                .map_err(|e| u64::from(e as u32) ^ (1 << 63))
        );
        assert_eq!(
            conversions::chained(ParseCode(x), state as i64).0,
            reference(x).wrapping_add(state as i64)
        );
        let salt = state.rotate_left(19) as i64;
        assert_eq!(
            conversions::add_code(AppCode(salt), ParseCode(x)).0,
            salt.wrapping_add(i64::from(x))
        );
        assert_eq!(
            conversions::both_codes(ParseCode(x), AppCode(state as i64), salt),
            (i64::from(x) ^ salt).wrapping_add((state as i64).wrapping_sub(salt))
        );
        if a != Err(0) {
            assert_eq!(
                conversions::checked_conversion(a.map_err(ParseCode)).map_err(|r| r.0),
                a.map(u64::from).map_err(|e| 100_000 / i64::from(e))
            );
        }
    }
    let panic = std::panic::catch_unwind(|| conversions::checked_conversion(Err(ParseCode(0))));
    let Err(message) = panic else {
        panic!("conversion did not unwind")
    };
    assert_eq!(
        message.downcast_ref::<&str>().copied(),
        Some("attempt to divide by zero")
    );
    println!("65536 conversion cases and one caught conversion panic passed");
}
