//! Typed branch and rustc integration tests.
use gpuir::{lower_mir, lower_program, Error, Language, Op, Policy, Program};
use std::process::Command;

const C: &str = include_str!("../examples/choose.c");
const RS: &str = include_str!("../examples/choose.rs");

fn mir(path: &str) -> String {
    let output = Command::new("rustc")
        .args([
            "--crate-type",
            "lib",
            "-C",
            "overflow-checks=no",
            "--emit",
            "mir",
            "-o",
            "-",
            path,
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn three_frontends_agree() {
    let c = lower_program(C, Language::C).unwrap();
    let rust = lower_program(RS, Language::Rust(Policy::Wrap)).unwrap();
    let imported = lower_mir(&mir("examples/choose.rs")).unwrap();
    assert_eq!(c, rust);
    assert_eq!(rust, imported);
    assert_eq!(c.eval(2, 8), Ok(6));
    assert_eq!(c.eval(8, 2), Ok(14));
    assert_eq!(c.eval(2, 2), Ok(8));
    assert_eq!(c.cuda(), imported.cuda());
    let unit = Program::batch(&[c, rust, imported]).unwrap();
    assert_eq!(unit.matches("int gpuir_").count(), 3);
    assert_eq!(Program::batch(&[]), Err(Error::Limit));
}

#[test]
fn straight_line_mir() {
    let imported = lower_mir(&mir("examples/formula.rs")).unwrap();
    assert_eq!(
        imported,
        lower_program(include_str!("../examples/formula.c"), Language::C).unwrap()
    );
}

#[test]
fn lazy_checked_arms_and_equality() {
    let checked = lower_program(RS, Language::Rust(Policy::Check)).unwrap();
    assert_eq!(checked.eval(0, u32::MAX), Ok(u32::MAX));
    assert_eq!(checked.eval(u32::MAX, 1), Err(Error::Overflow(2)));
    let eq = lower_program(&C.replace("<", "=="), Language::C).unwrap();
    assert_eq!(eq.eval(2, 2), Ok(0));
    assert_eq!(eq.eval(1, 2), Ok(7));
}

#[test]
fn rejects_mistyped_blocks() {
    let mut p = lower_program(C, Language::C).unwrap();
    if let Program::Branch { test, .. } = &mut p {
        test.ops[0] = Op::Sub;
    }
    assert_eq!(p.c(), Err(Error::Type));
    if let Program::Branch { test, yes, .. } = &mut p {
        test.ops[0] = Op::Lt;
        yes.ops[0] = Op::Eq;
    }
    assert_eq!(p.eval(42, 1), Err(Error::Type));
    if let Program::Branch { yes, .. } = &mut p {
        yes.ops.push(Op::Add);
        yes.lhs.push(2);
        yes.rhs.push(1);
        yes.result = 3;
    }
    assert_eq!(p.verify(), Err(Error::Type));
}

#[test]
fn refuses_unknown_mir() {
    let src = mir("examples/choose.rs");
    for bad in [
        src.replace("Mul(", "Div("),
        src.replace("otherwise: bb1", "otherwise: bb0"),
        src.replace("goto -> bb3", "goto -> bb1"),
        src.replace("copy _2", "copy _99"),
        src.replace(": bool;", ": u32;"),
        format!("{src}{src}"),
    ] {
        assert_ne!(bad, src);
        assert!(lower_mir(&bad).is_err());
    }
}
