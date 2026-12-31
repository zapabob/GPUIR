mod push_audit;
use push_audit::{check, watch};
use push_chain::*;

fn main() {
    std::panic::set_hook(Box::new(|_| {}));
    for len in [0, usize::MAX - 2, usize::MAX - 1, usize::MAX] {
        let mut v = Vec::<()>::new();
        // Unit has no storage and a single valid value.
        unsafe { v.set_len(len) };
        let a = String::from("one");
        let b = vec![2u64; 7];
        let c = vec![String::from("three"), String::from("four")];
        let mut order = [
            c[0].as_ptr() as usize,
            c[1].as_ptr() as usize,
            c.as_ptr() as usize,
            b.as_ptr() as usize,
            a.as_ptr() as usize,
        ];
        // The first explicit drop precedes any subsequent capacity panic.
        if len != usize::MAX {
            order.rotate_right(1);
        }
        watch(&order);
        let caught =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| stagger(&mut v, a, b, c)));
        assert_eq!(caught.is_err(), len > usize::MAX - 3);
        assert_eq!(v.len(), len.saturating_add(3));
        check(5);
    }
    let mut strings = Vec::new();
    let mut words = Vec::new();
    for i in 0..65536u64 {
        let x = i.to_string();
        let y = (!i).to_string();
        let ptrs = [x.as_ptr(), y.as_ptr()];
        push_twice(&mut strings, x, y);
        let n = strings.len();
        assert_eq!([strings[n - 2].as_ptr(), strings[n - 1].as_ptr()], ptrs);
        triple(&mut words, vec![i], vec![i + 1], vec![i + 2]);
    }
    assert_eq!((strings.len(), words.len()), (131072, 196608));
    for i in 0..65536usize {
        assert_eq!(strings[i * 2], i.to_string());
        assert_eq!(strings[i * 2 + 1], (!i).to_string());
        for (j, d) in [2, 0, 1].into_iter().enumerate() {
            assert_eq!(words[3 * i + j], [(i + d) as u64]);
        }
    }
    println!("65536 double and triple moves and three distinct unwind sites passed");
}
