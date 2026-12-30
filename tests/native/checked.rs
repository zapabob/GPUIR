fn main() {
    use std::panic::catch_unwind;
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let mut panics = 0;
    let inputs = [0, 1, 2, 65535, 65536, 1 << 31, u32::MAX];
    for a in inputs {
        for b in inputs {
            for (actual, expected) in [
                (catch_unwind(|| checked::add(a, b)), a.checked_add(b)),
                (catch_unwind(|| checked::subtract(a, b)), a.checked_sub(b)),
                (catch_unwind(|| checked::multiply(a, b)), a.checked_mul(b)),
            ] {
                panics += usize::from(actual.is_err());
                assert_eq!(actual.ok(), expected, "a={a} b={b}");
            }
        }
    }
    std::panic::set_hook(hook);
    assert!(panics > 0);
    println!("147 arithmetic cases passed including {panics} caught overflows");
}
