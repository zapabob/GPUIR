mod push_audit;
use push_audit::{check, watch};
use push_branch::*;
fn main() {
    std::panic::set_hook(Box::new(|_| {}));
    for len in [0, 1, 2, usize::MAX - 2, usize::MAX - 1, usize::MAX] {
        for two in [false, true] {
            let mut v = Vec::<()>::new();
            // Unit has no storage and its sole value is always initialised.
            unsafe { v.set_len(len) }
            let a = "tracked".to_owned();
            let b = vec![4u64; 7];
            let mut order = [b.as_ptr() as usize, a.as_ptr() as usize];
            let dropped_early = if two {
                len == usize::MAX - 1
            } else {
                len & 1 == 1
            };
            if dropped_early {
                order.reverse();
            }
            watch(&order);
            let f = if two { branch } else { early };
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&mut v, a, b)));
            let count = if two { 2 } else { 1 };
            assert_eq!(r.is_err(), len > usize::MAX - count);
            assert_eq!(v.len(), len.saturating_add(count));
            check(2);
        }
    }
    for i in 0..65536usize {
        let len = i % 4;
        let mut v = vec![String::new(); len];
        let a = i.to_string();
        let b = (!i).to_string();
        let first = a.as_ptr();
        let second = b.as_ptr();
        watch(&[first as usize, second as usize]);
        push_twice(&mut v, a, b);
        check(usize::from(len <= 1));
        assert_eq!(v.len(), len + 1 + usize::from(len > 1));
        if len > 1 {
            assert_eq!(v[len].as_ptr(), first);
            assert_eq!(v[len], i.to_string());
        }
        assert_eq!(v.last().unwrap().as_ptr(), second);
        assert_eq!(*v.last().unwrap(), (!i).to_string());
        drop(v);
        check(2);
        let mut w = vec![String::new(); len];
        let a = i.to_string();
        let b = (!i).to_string();
        let mut order = [a.as_ptr() as usize, b.as_ptr() as usize];
        if len == 0 {
            order.reverse();
        }
        watch(&order);
        choice(&mut w, a, b);
        check(1);
        assert_eq!(w.len(), len + 1);
        assert_eq!(w[len], if len == 0 { i } else { !i }.to_string());
        drop(w);
        check(2);
    }
    println!("65536 conditional transfers and 12 joined cleanup paths passed");
}
