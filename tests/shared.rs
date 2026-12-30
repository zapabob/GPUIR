//! Differential and malformed-input tests.
use gpuir::{lower, Error, Language, Op, Policy};

const C: &str = include_str!("../examples/formula.c");
const RS: &str = include_str!("../examples/formula.rs");

#[test]
fn shared_ir() {
    let c = lower(C, Language::C).unwrap();
    let rust = lower(RS, Language::Rust(Policy::Wrap)).unwrap();
    assert_eq!(c, rust);
    assert_eq!(c.ops, [Op::Const, Op::Mul, Op::Add, Op::Sub]);
    let checked = lower(RS, Language::Rust(Policy::Check)).unwrap();
    for a in [0, 1, 42, u32::MAX] {
        for b in [0, 1, 9, u32::MAX / 3, u32::MAX] {
            let expected = a.wrapping_add(b.wrapping_mul(3)).wrapping_sub(b);
            assert_eq!(c.eval(a, b), Ok(expected));
            let reference = b
                .checked_mul(3)
                .and_then(|v| a.checked_add(v))
                .and_then(|v| v.checked_sub(b));
            assert_eq!(checked.eval(a, b).ok(), reference);
        }
    }
    assert_eq!(checked.eval(0, u32::MAX), Err(Error::Overflow(1)));
    assert_eq!(checked.eval(u32::MAX, 1), Err(Error::Overflow(2)));
}

#[test]
fn subtraction_and_associativity() {
    let src = RS.replace("(a + b * 3) - b", "a - b - 1");
    let f = lower(&src, Language::Rust(Policy::Check)).unwrap();
    assert_eq!(f.eval(8, 2), Ok(5));
    assert_eq!(f.eval(1, 2), Err(Error::Overflow(0)));
}

#[test]
fn rejects_invalid_columns() {
    let mut f = lower(C, Language::C).unwrap();
    f.result = 6;
    assert_eq!(f.verify(), Err(Error::Reference(4)));
    f.lhs[1] = 3;
    assert_eq!(f.cuda(), Err(Error::Reference(1)));
    f.rhs.pop();
    assert_eq!(f.eval(1, 2), Err(Error::Shape));
}

#[test]
fn rejects_unsupported_inputs() {
    for bad in ["", "a / b", "c", "a + 010", "1 + 2", "a + 🐛", "a; } junk"] {
        assert!(lower(&C.replace("(a + b * 3) - b", bad), Language::C).is_err());
    }
    let deep = C.replace("return ", &format!("return {}", "(".repeat(65)));
    assert_eq!(lower(&deep, Language::C), Err(Error::Limit));
    let long = C.replace("return ", &format!("return {}", "a+".repeat(1025)));
    assert_eq!(lower(&long, Language::C), Err(Error::Limit));
}
