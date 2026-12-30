fn main() {
    let expected = [
        ("", 1, 2),
        ("はくあ🐾", 3, 4),
        ("a\0b", 5, 6),
        (
            "a literal that spans several eight-byte chunks",
            u64::MAX,
            1 << 63,
        ),
    ];
    let mut saved = Vec::new();
    // Zero-sized elements allow exercising lengths beyond 32 bits without
    // allocating a large buffer.
    let large = [(); (1usize << 32) + 17];
    assert_eq!(literals::unit_len(Some(&large)), large.len());
    let inputs = [
        String::new(),
        String::from("はくあ🐾"),
        String::from("a\0b"),
        String::from("other"),
        "大".repeat(22000),
    ];
    for n in (0..65536u32).chain([u32::MAX]) {
        let index = n as usize;
        let label = inputs.get(index).filter(|_| n < 3).map(String::as_str);
        assert_eq!(literals::label(n), label.unwrap_or("other"));
        assert_eq!(literals::maybe_label(n), label);
        let a = inputs[index % inputs.len()].as_str();
        let b = inputs[(index / 5) % inputs.len()].as_str();
        let present = n & 1 == 0;
        assert_eq!(
            literals::static_option(present),
            present.then_some("はくあ")
        );
        assert_eq!(literals::empty(a), a.is_empty());
        assert!(std::ptr::eq(literals::bytes(a), a.as_bytes()));
        let data = [n, 2, 3, 4];
        let left = &data[..index % 3];
        let right = &data[2..];
        assert!(std::ptr::eq(
            literals::or_slice(present.then_some(left), right),
            if present { left } else { right }
        ));
        let mut words = [2u16, 3, 4];
        let address = words.as_ptr();
        let slice = literals::take_mut(&mut words[1..], present);
        assert_eq!(slice.is_some(), present);
        if let Some(v) = slice {
            assert_eq!(v.as_ptr(), address.wrapping_add(1));
            assert_eq!(v.len(), 2);
            v[1] = 77;
        }
        assert_eq!(words, [2, 3, if present { 77 } else { 4 }]);
        let units = [(); 8];
        let count = index % 9;
        assert_eq!(
            literals::unit_len(present.then_some(&units[..count])),
            if present { count } else { usize::MAX }
        );
        let chosen = if a.len() >= b.len() { a } else { b };
        let result = literals::longer(a, b);
        assert!(std::ptr::eq(result, chosen));
        let value = literals::borrowed(a, present);
        assert_eq!(value, present.then_some(a));
        assert_eq!(
            literals::optional_len(value),
            if present { a.len() } else { usize::MAX }
        );
        assert_eq!(literals::relay(value), value);
        let fallback = literals::fallback(value);
        if let Some(v) = value {
            assert!(std::ptr::eq(a, v));
            assert!(std::ptr::eq(a, fallback));
            assert!(std::ptr::eq(a, literals::relay(value).unwrap()));
        } else {
            assert_eq!(fallback, "missing");
        }
        let result = literals::lookup(n);
        assert_eq!(result, expected.get(n as usize).copied());
        if let Some(v) = result {
            saved.push(v);
        }
        assert_eq!(
            literals::record(n),
            if n == 0 {
                ("hello", 3, 5)
            } else {
                ("world", 7, 9)
            }
        );
    }
    assert_eq!(saved, expected);
    println!("65537 static string and optional tuple cases passed");
}
