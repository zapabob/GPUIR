use std::sync::Arc;

fn string_id(s: &String) -> (*const u8, usize, usize) {
    (s.as_ptr(), s.len(), s.capacity())
}
fn vector_id<T>(v: &Vec<T>) -> (*const T, usize, usize) {
    (v.as_ptr(), v.len(), v.capacity())
}

fn main() {
    let mut aligned = owned::empty_aligned();
    assert_eq!(vector_id(&aligned), vector_id(&Vec::new()));
    aligned.push(owned::Aligned(42));
    assert_eq!(aligned[0].0, 42);
    let mut empty = owned::empty_units();
    assert_eq!(vector_id(&empty), vector_id(&Vec::new()));
    empty.push(());
    assert_eq!(empty.len(), 1);
    let mut text = owned::empty_text();
    assert_eq!(string_id(&text), string_id(&String::new()));
    let mut numbers = Vec::new();
    assert!(owned::take_vec(&mut numbers).is_empty());
    assert!(owned::take_text(&mut text).is_empty());
    assert!(owned::optional(None).is_none());
    assert_eq!(owned::relay(String::new()), "");
    assert!(owned::buffer(Vec::new()).is_empty());
    let mut units = vec![(); (1usize << 32) + 3];
    let original = vector_id(&units);
    units = owned::units(units);
    assert_eq!(original, vector_id(&units));

    for i in 0..65536u32 {
        numbers.push(u64::from(i));
        let id = vector_id(&numbers);
        let old = owned::take_vec(&mut numbers);
        assert_eq!(vector_id(&old), id);
        assert_eq!(old, [u64::from(i)]);
        assert_eq!(vector_id(&numbers), vector_id(&Vec::new()));
        text.push_str("はくあ");
        let id = string_id(&text);
        let old = owned::take_text(&mut text);
        assert_eq!(string_id(&old), id);
        assert_eq!(old, "はくあ");
        assert_eq!(string_id(&text), string_id(&String::new()));
        let mut a = String::with_capacity((i % 79) as usize);
        if i % 4 != 0 {
            a.push_str("はくあ🐾\0");
        }
        let b = i.to_string();
        let (a_id, b_id) = (string_id(&a), string_id(&b));
        assert_eq!(owned::text_len(&a), a_id.1);
        let mut b = b;
        let a = owned::replace_text(&mut b, a);
        assert_eq!((string_id(&a), string_id(&b)), (b_id, a_id));
        let (a, b) = (b, a);
        let (mut x, mut y) = owned::order(a, b, i & 1 != 0);
        if i & 1 != 0 {
            std::mem::swap(&mut x, &mut y);
        }
        assert_eq!((string_id(&x), string_id(&y)), (a_id, b_id));
        let x = owned::relay(x);
        let (x, len) = owned::with_len(x);
        assert_eq!(len, a_id.1);
        let x = owned::optional(owned::some(x)).unwrap();
        assert_eq!(string_id(&x), a_id);
        let bytes = owned::wrap(owned::into_bytes(x)).unwrap();
        assert_eq!(vector_id(&bytes), a_id);
        let (mut bytes, y) = owned::unpack((y, bytes));
        assert_eq!(vector_id(&bytes), a_id);
        assert_eq!(string_id(&y), b_id);
        assert_eq!(bytes, if i % 4 == 0 { "" } else { "はくあ🐾\0" }.as_bytes());
        bytes.push(42);
        assert_eq!(bytes.pop(), Some(42));
        let strings = vec![y];
        let id = vector_id(&strings);
        let strings = owned::nested(strings);
        assert_eq!(vector_id(&strings), id);
        assert_eq!(string_id(&strings[0]), b_id);
        assert_eq!(strings[0], i.to_string());
        let err = owned::forward(owned::failure(strings.into_iter().next().unwrap())).unwrap_err();
        assert_eq!(string_id(&err), b_id);
        let mut numbers = Vec::with_capacity(17);
        numbers.extend([i as u64, u64::MAX]);
        let id = vector_id(&numbers);
        let numbers = owned::buffer(numbers);
        assert_eq!(vector_id(&numbers), id);
        assert_eq!(numbers, [i as u64, u64::MAX]);
        assert_eq!(owned::count(&numbers), 2);
        let mut old = vec![1, 2, 3];
        let before = vector_id(&old);
        let replaced = owned::exchange(&mut old, numbers);
        assert_eq!(vector_id(&replaced), before);
        assert_eq!(replaced, [1, 2, 3]);
        let ok = owned::forward(owned::outcome(old)).unwrap();
        assert_eq!(vector_id(&ok), id);
        assert_eq!(ok, [i as u64, u64::MAX]);

        let witness = Arc::new(i);
        let owners = vec![Arc::clone(&witness), Arc::clone(&witness)];
        let id = vector_id(&owners);
        let moved = owned::tracked(owners);
        assert_eq!(vector_id(&moved), id);
        assert_eq!(Arc::strong_count(&witness), 3);
        assert!(moved.iter().all(|p| Arc::ptr_eq(p, &witness)));
        drop(moved);
        assert_eq!(Arc::strong_count(&witness), 1);
    }
    println!("65536 owned buffer transfers and caller drops passed");
}
