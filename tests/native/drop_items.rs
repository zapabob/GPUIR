mod push_audit;
use drop_items::*;
use push_audit::{check, watch};

fn main() {
    consume(Vec::new());
    let empty = Vec::with_capacity(17);
    watch(&[empty.as_ptr() as usize]);
    consume(empty);
    check(1);
    let mut counters: Vec<_> = (0..65536u32).collect();
    let mut items = Vec::with_capacity(counters.len() + 23);
    items.extend(counters.iter_mut().map(Count));
    watch(&[items.as_ptr() as usize]);
    consume(items);
    check(1);
    for (i, &value) in counters.iter().enumerate() {
        assert_eq!(value, i as u32 + 1);
    }

    let mut numbers: Vec<_> = (0..65536u64).collect();
    let mut batches = Vec::new();
    for chunk in numbers.chunks_mut(257) {
        let row: Vec<_> = chunk.iter_mut().map(Mix).collect();
        let ptr = row.as_ptr();
        push(&mut batches, row);
        assert_eq!(batches.last().unwrap().as_ptr(), ptr);
    }
    push(&mut batches, Vec::new());
    // Empty buffers own no allocation. Watch only the first two and the outer vector.
    watch(&[
        batches[0].as_ptr() as usize,
        batches[1].as_ptr() as usize,
        batches.as_ptr() as usize,
    ]);
    nested(batches);
    check(3);
    for (i, &value) in numbers.iter().enumerate() {
        assert_eq!(value, i as u64 * 3 + 7);
    }

    std::panic::set_hook(Box::new(|_| {}));
    for len in [0, usize::MAX - 1, usize::MAX] {
        let mut dst = Vec::<()>::new();
        // Unit has no storage and its only representation is valid.
        unsafe { dst.set_len(len) };
        let mut values = [0u32; 37];
        let guards: Vec<_> = values.iter_mut().map(Count).collect();
        watch(&[guards.as_ptr() as usize]);
        let r =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| guarded(&mut dst, guards)));
        assert_eq!(r.is_err(), len == usize::MAX);
        assert_eq!(dst.len(), len.saturating_add(1));
        assert_eq!(values, [1; 37]);
        check(1);
    }
    println!("65536 counter drops, 65536 nested drops and three guarded paths passed");
}
