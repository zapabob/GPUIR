use drop_refs::*;
use std::panic::{catch_unwind, AssertUnwindSafe};

#[derive(Clone, Copy, Debug, PartialEq)]
struct Row(u32, u32, u64);
impl Row {
    fn item(&mut self, rounds: u32) -> Mixed<'_> {
        Mixed {
            left: &mut self.0,
            rounds,
            right: &mut self.1,
            total: &mut self.2,
        }
    }
    fn expected(mut self, rounds: u32) -> Self {
        for _ in 0..rounds {
            self.0 = self.0.wrapping_add(self.1);
            self.1 ^= self.0;
            self.2 = if self.0 & 1 == 0 {
                self.2.wrapping_add(self.0.into())
            } else {
                self.2.wrapping_mul(3).wrapping_add(self.1.into())
            };
        }
        self
    }
}
fn main() {
    let mut pairs: Vec<_> = (0..65536u32).map(|i| (i, !i)).collect();
    discard(pairs.iter_mut().map(|(x, y)| Two(x, y)).collect());
    for (i, &pair) in pairs.iter().enumerate() {
        let n = i as u32;
        assert_eq!(pair, (n + 1, (!n).wrapping_add(2)));
    }
    let mut rows: Vec<_> = (0..65536u32)
        .map(|i| Row(i, i.wrapping_mul(1234567), u64::MAX - (i as u64)))
        .collect();
    let before = rows.clone();
    let batches = rows
        .chunks_mut(256)
        .map(|chunk| {
            chunk
                .iter_mut()
                .enumerate()
                .map(|(i, row)| row.item((i % 16) as u32))
                .collect()
        })
        .collect();
    nested(batches);
    for (i, r) in before.into_iter().enumerate() {
        assert_eq!(rows[i], r.expected((i % 16) as u32));
    }
    std::panic::set_hook(Box::new(|_| {}));
    for len in [0, usize::MAX] {
        let mut dst = Vec::<()>::new();
        // Unit has no storage and a single valid representation.
        unsafe { dst.set_len(len) }
        let mut values = [Row(5, 7, u64::MAX), Row(9, 4, 1 << 40)];
        let expected = values.map(|r| r.expected(13));
        let live = values.iter_mut().map(|r| r.item(13)).collect();
        let r = catch_unwind(AssertUnwindSafe(|| guarded(&mut dst, live)));
        assert_eq!(r.is_err(), len == usize::MAX);
        assert_eq!(values, expected);
    }
    println!("65536 two-reference drops, 65536 mixed-width drops and two cleanup paths passed");
}
