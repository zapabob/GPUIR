#![no_std]

// Deliberately use Rust's own field order rather than assuming declaration order.
pub struct Record<T> {
    pub tag: u8,
    pub count: u64,
    pub sample: T,
    pub total: u32,
}

#[inline(never)]
pub fn update(r: &mut Record<u16>, bytes: &[u8], words: &[u16], i: usize) -> u64 {
    let tag = bytes[i];
    let sample = words[i];
    r.tag = tag;
    r.sample = sample;
    r.total += match tag {
        0 => 11,
        1 => sample as u32,
        2 => r.total,
        _ => tag as u32,
    };
    r.count += r.total as u64;
    r.count
}

#[inline(never)]
pub fn wide(value: u64) -> u64 {
    value ^ 0x1234_5678_aaaa_bbbb
}

#[inline(never)]
pub fn swap64(values: &mut [u64], pos: usize, replacement: u64) -> u64 {
    let previous = values[pos];
    values[pos] = replacement;
    previous
}
