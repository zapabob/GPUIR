#![no_std]
pub type Entry = (&'static str, u64, u64);
#[inline(never)]
pub fn lookup(n: u32) -> Option<Entry> {
    match n {
        0 => Some(("", 1, 2)),
        1 => Some(("はくあ🐾", 3, 4)),
        2 => Some(("a\0b", 5, 6)),
        3 => Some((
            "a literal that spans several eight-byte chunks",
            u64::MAX,
            1 << 63,
        )),
        _ => None,
    }
}
#[inline(never)]
pub fn record(n: u32) -> Entry {
    match n {
        0 => ("hello", 3, 5),
        _ => ("world", 7, 9),
    }
}
