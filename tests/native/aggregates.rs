use aggregates::{Mixed, Record};
fn fields(r: Record<u64>) -> (u8, u64, u32, u16) {
    (r.code, r.value, r.count, r.mark)
}
fn main() {
    for i in 0..65536u32 {
        let x = (i as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let n = i.wrapping_mul(0x10001);
        let a = Record {
            code: i as u8,
            value: x,
            count: n,
            mark: i as u16,
        };
        let b = aggregates::make(!x, !n);
        assert_eq!(fields(b), (7, !x, !n, 0x1234));
        let bits = Record {
            value: i & 1 != 0,
            count: n,
            code: i as u8,
            mark: i as u16,
        };
        let present = i & 2 == 0;
        let packed = aggregates::flagged(bits, present);
        assert_eq!(
            packed.map(|r| (r.code, r.value, r.count, r.mark)),
            present.then_some((bits.code, bits.value, n, bits.mark))
        );
        assert_eq!(
            aggregates::inspect(present.then_some(bits)),
            if !present {
                0
            } else if bits.value {
                n
            } else {
                1
            }
        );
        let before = fields(a);
        let key = (i % 13) as u8;
        assert_eq!(
            aggregates::narrowed(a, key),
            match key {
                0 => a.code as u64,
                7 => a.mark as u64,
                _ => x as u16 as u64,
            }
        );
        use aggregates::Event;
        let mode = i % 3;
        match aggregates::event(a, mode) {
            Event::Empty => assert_eq!(mode, 0),
            Event::Sample(v) => assert_eq!((mode, fields(v)), (1, before)),
            Event::Pair { first, second } => assert_eq!((mode, first, second), (2, x, n as u64)),
        }
        assert_eq!(aggregates::read(Event::Empty), 0);
        assert_eq!(aggregates::read(Event::Sample(a)), x.wrapping_add(n as u64));
        assert_eq!(
            aggregates::read(Event::Pair {
                first: x,
                second: n as u64
            }),
            x ^ n as u64
        );
        let yes = i & 1 != 0;
        assert_eq!(aggregates::maybe(a, yes).map(fields), yes.then_some(before));
        assert_eq!(
            aggregates::unwrap_or(yes.then_some(a), !x),
            if yes { x } else { !x }
        );
        let error = if yes { 0 } else { i + 1 };
        assert_eq!(
            aggregates::choice(a, error).map(fields),
            if yes { Ok(before) } else { Err(error) }
        );
        assert_eq!(
            aggregates::result(if yes { Ok(a) } else { Err(error) }),
            if yes { x } else { error as u64 }
        );
        let updated = aggregates::advance(a, 47);
        let count = n.wrapping_add(47);
        assert_eq!(
            fields(updated),
            (i as u8, x.wrapping_add(count as u64), count, i as u16)
        );
        assert_eq!(fields(a), before);
        assert_eq!(
            fields(aggregates::swap(a, b, i & 1 == 0)),
            if i & 1 == 0 { before } else { fields(b) }
        );
        assert_eq!(aggregates::unpack(a), (x, n));
        assert_eq!(fields(aggregates::pack((x, n))), (5, x, n, 22));
        assert_eq!(
            aggregates::wide_pair(a),
            (x.wrapping_add(1), x ^ 0x8123456789abcdef)
        );
        let t = aggregates::nested(a, !n);
        assert_eq!((t.0, fields(t.1), t.2), (!n, before, x));
        assert_eq!(
            aggregates::extract((n, a, !x)),
            x.wrapping_add(!x).wrapping_add(n as u64)
        );
        let v = aggregates::triple(x, !x, n as u64);
        assert_eq!(v, [x, !x, n as u64]);
        assert_eq!(aggregates::sum(v), u64::MAX.wrapping_add(n as u64));
        let m = aggregates::adjust(
            Mixed {
                a: i as f64,
                b: x,
                c: -(i as f32),
            },
            -0.75,
        );
        assert_eq!(
            (m.a, m.b, m.c),
            (-0.75 * i as f64, x.wrapping_add(3), 1.25 - i as f32)
        );
    }
    println!("65536 by-value aggregate cases passed");
}
