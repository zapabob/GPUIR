use integer_checks::*;
use std::panic::catch_unwind;
fn main() {
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let values = [
        i64::MIN,
        i64::MIN + 1,
        -4294967296,
        -1,
        0,
        1,
        4294967296,
        i64::MAX - 1,
        i64::MAX,
    ];
    let mut cases = 0;
    for a in values {
        assert_eq!(catch_unwind(|| opposite(a)).ok(), a.checked_neg());
        cases += 1;
        for b in values {
            assert_eq!(catch_unwind(|| plus(a, b)).ok(), a.checked_add(b));
            assert_eq!(catch_unwind(|| minus(a, b)).ok(), a.checked_sub(b));
            assert_eq!(catch_unwind(|| product(a, b)).ok(), a.checked_mul(b));
            assert_eq!(catch_unwind(|| quotient(a, b)).ok(), a.checked_div(b));
            assert_eq!(catch_unwind(|| remainder(a, b)).ok(), a.checked_rem(b));
            cases += 5;
        }
        for n in [0, 1, 31, 32, 63, 64, 65, u32::MAX] {
            assert_eq!(
                catch_unwind(|| left(a as u64, n)).ok(),
                (a as u64).checked_shl(n)
            );
            assert_eq!(catch_unwind(|| right(a, n)).ok(), a.checked_shr(n));
            cases += 2;
        }
    }
    std::panic::set_hook(hook);
    assert_eq!(cases, 558);
    println!("{cases} signed arithmetic and shift cases passed");
}
