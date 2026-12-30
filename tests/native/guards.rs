#[cfg(panic = "unwind")]
use std::panic::{catch_unwind, AssertUnwindSafe};
fn main() {
    for i in 0..65536u32 {
        let (mut a, mut b) = (i, i);
        assert_eq!(guards::nested(&mut a, &mut b, |x| x + 1, i), i + 3);
        assert_eq!((a, b), (i + 1, i + 1));
        let mut total = i as u64;
        assert_eq!(
            guards::divide(&mut total, 77, 1 + i as u64),
            77 / (1 + i as u64)
        );
        assert_eq!(total, 3 * i as u64 + 7);
        let mut count = i.wrapping_mul(0x10001);
        let before = count;
        assert_eq!(guards::guarded(&mut count, |x| x ^ 123, i), (i ^ 123) + 1);
        assert_eq!(count, before.wrapping_add(1));
    }
    let (mut a, mut b, mut c) = (9, 2, 50);
    assert_eq!(guards::triple(&mut a, &mut b, &mut c, || 101), 101);
    assert_eq!((a, b, c), (10, 13, 51));
    #[cfg(panic = "unwind")]
    unwind_cases();
    #[cfg(panic = "abort")]
    println!("65536 guard cases under abort passed");
}
#[cfg(panic = "unwind")]
fn unwind_cases() {
    let (mut a, mut b, mut c) = (9, 2, 50);
    assert!(catch_unwind(AssertUnwindSafe(|| guards::triple(
        &mut a,
        &mut b,
        &mut c,
        || panic!("triple")
    )))
    .is_err());
    assert_eq!((a, b, c), (10, 13, 51));
    let mut count = 7;
    let failure = catch_unwind(AssertUnwindSafe(|| {
        guards::guarded(&mut count, |_| panic!("guard test"), 0)
    }));
    assert_eq!(
        failure.unwrap_err().downcast_ref::<&str>(),
        Some(&"guard test")
    );
    assert_eq!(count, 8);
    fn fail_at_zero(x: u32) -> u32 {
        if x == 0 {
            panic!("nested failure");
        }
        x - 1
    }
    for at in 0..3 {
        let (mut a, mut b) = (5, 9);
        let result = catch_unwind(AssertUnwindSafe(|| {
            guards::nested(&mut a, &mut b, fail_at_zero, at)
        }));
        assert_eq!(
            result.unwrap_err().downcast_ref::<&str>(),
            Some(&"nested failure")
        );
        assert_eq!((a, b), (6, if at == 0 { 9 } else { 10 }));
    }
    let mut total = u64::MAX;
    assert!(catch_unwind(AssertUnwindSafe(|| guards::divide(&mut total, 5, 0))).is_err());
    assert_eq!(total, 4);
    println!("65536 guard cases and six unwind paths passed");
}
