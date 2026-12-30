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
    for n in (0..65536u32).chain([u32::MAX]) {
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
