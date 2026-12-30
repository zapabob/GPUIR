#![no_std]
#[derive(Clone, Copy)]
pub struct Record<T> {
    pub code: u8,
    pub value: T,
    pub count: u32,
    pub mark: u16,
}
#[inline(never)]
pub fn make(value: u64, count: u32) -> Record<u64> {
    Record {
        code: 7,
        value,
        count,
        mark: 0x1234,
    }
}
#[inline(never)]
pub fn advance(mut r: Record<u64>, step: u32) -> Record<u64> {
    r.count += step;
    r.value += r.count as u64;
    r
}
#[inline(never)]
pub fn swap(r: Record<u64>, s: Record<u64>, first: bool) -> Record<u64> {
    if first {
        r
    } else {
        s
    }
}
#[inline(never)]
pub fn unpack(r: Record<u64>) -> (u64, u32) {
    (r.value, r.count)
}
#[inline(never)]
pub fn pack(p: (u64, u32)) -> Record<u64> {
    Record {
        code: 5,
        value: p.0,
        count: p.1,
        mark: 22,
    }
}
#[inline(never)]
pub fn nested(r: Record<u64>, x: u32) -> (u32, Record<u64>, u64) {
    (x, r, r.value)
}
#[inline(never)]
pub fn extract(t: (u32, Record<u64>, u64)) -> u64 {
    t.1.value + t.2 + t.0 as u64
}
#[inline(never)]
pub fn triple(x: u64, y: u64, z: u64) -> [u64; 3] {
    [x, y, z]
}
#[inline(never)]
pub fn sum(v: [u64; 3]) -> u64 {
    v[0] + v[1] + v[2]
}
#[inline(never)]
pub fn wide_pair(r: Record<u64>) -> (u64, u64) {
    (r.value + 1, r.value ^ 0x8123456789abcdef)
}
#[repr(C)]
pub struct Mixed {
    pub a: f64,
    pub b: u64,
    pub c: f32,
}
#[inline(never)]
pub fn adjust(m: Mixed, k: f64) -> Mixed {
    Mixed {
        a: m.a * k,
        b: m.b + 3,
        c: m.c + 1.25,
    }
}
#[repr(u8)]
pub enum Event {
    Empty = 3,
    Sample(Record<u64>) = 11,
    Pair { first: u64, second: u64 } = 27,
}
#[inline(never)]
pub fn event(r: Record<u64>, mode: u32) -> Event {
    match mode {
        0 => Event::Empty,
        1 => Event::Sample(r),
        _ => Event::Pair {
            first: r.value,
            second: r.count as u64,
        },
    }
}
#[inline(never)]
pub fn read(e: Event) -> u64 {
    match e {
        Event::Empty => 0,
        Event::Sample(r) => r.value + r.count as u64,
        Event::Pair { first, second } => first ^ second,
    }
}
#[inline(never)]
pub fn maybe(r: Record<u64>, present: bool) -> Option<Record<u64>> {
    if present {
        Some(r)
    } else {
        None
    }
}
#[inline(never)]
pub fn choice(r: Record<u64>, x: u32) -> Result<Record<u64>, u32> {
    if x == 0 {
        Ok(r)
    } else {
        Err(x)
    }
}

#[inline(never)]
pub fn unwrap_or(r: Option<Record<u64>>, fallback: u64) -> u64 {
    match r {
        Some(v) => v.value,
        None => fallback,
    }
}
#[inline(never)]
pub fn result(r: Result<Record<u64>, u32>) -> u64 {
    match r {
        Ok(v) => v.value,
        Err(e) => e as u64,
    }
}
#[inline(never)]
pub fn flagged(record: Record<bool>, present: bool) -> Option<Record<bool>> {
    if present {
        Some(record)
    } else {
        None
    }
}
#[inline(never)]
pub fn inspect(r: Option<Record<bool>>) -> u32 {
    match r {
        Some(v) => {
            if v.value {
                v.count
            } else {
                1
            }
        }
        None => 0,
    }
}
#[inline(never)]
pub fn narrowed(r: Record<u64>, selector: u8) -> u64 {
    match selector {
        0 => r.code as u64,
        7 => r.mark as u64,
        _ => r.value as u16 as u64,
    }
}
