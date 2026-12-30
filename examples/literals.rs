#![no_std]
pub type Entry = (&'static str, u64, u64);
const KNOWN: Option<&str> = Some("はくあ");
#[inline(never)]
pub fn static_option(yes: bool) -> Option<&'static str> {
    if yes {
        KNOWN
    } else {
        None
    }
}
#[inline(never)]
pub fn empty(s: &str) -> bool {
    s.is_empty()
}
#[inline(never)]
pub fn bytes(s: &str) -> &[u8] {
    s.as_bytes()
}
#[inline(never)]
pub fn or_slice<'a>(a: Option<&'a [u32]>, b: &'a [u32]) -> &'a [u32] {
    match a {
        Some(s) => s,
        None => b,
    }
}
#[inline(never)]
pub fn take_mut(s: &mut [u16], keep: bool) -> Option<&mut [u16]> {
    if keep {
        Some(s)
    } else {
        None
    }
}
#[inline(never)]
pub fn unit_len(s: Option<&[()]>) -> usize {
    match s {
        Some(v) => v.len(),
        None => usize::MAX,
    }
}
#[inline(never)]
pub fn label(n: u32) -> &'static str {
    match n {
        0 => "",
        1 => "はくあ🐾",
        2 => "a\0b",
        _ => "other",
    }
}
#[inline(never)]
pub fn maybe_label(n: u32) -> Option<&'static str> {
    match n {
        0 => Some(""),
        1 => Some("はくあ🐾"),
        2 => Some("a\0b"),
        _ => None,
    }
}
#[inline(never)]
pub fn borrowed(s: &str, present: bool) -> Option<&str> {
    if present {
        Some(s)
    } else {
        None
    }
}
#[inline(never)]
pub fn fallback(s: Option<&str>) -> &str {
    match s {
        Some(v) => v,
        None => "missing",
    }
}
#[inline(never)]
pub fn longer<'a>(a: &'a str, b: &'a str) -> &'a str {
    if a.len() >= b.len() {
        a
    } else {
        b
    }
}
#[inline(never)]
pub fn optional_len(s: Option<&str>) -> usize {
    match s {
        Some(v) => v.len(),
        None => usize::MAX,
    }
}
#[inline(never)]
pub fn relay(s: Option<&str>) -> Option<&str> {
    s
}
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
