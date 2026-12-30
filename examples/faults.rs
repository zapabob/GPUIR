#![no_std]
#[repr(C)]
pub struct Fault {
    pub offset: u64,
    pub code: u32,
}
#[inline(never)]
pub fn propagate(a: Result<u32, Fault>, b: u32) -> Result<u32, Fault> {
    Ok(a?.wrapping_add(b))
}
#[inline(never)]
pub fn then(a: Result<u64, Fault>, b: Result<u64, Fault>) -> Result<u64, Fault> {
    Ok(a?.wrapping_add(b?))
}
#[inline(never)]
pub fn choose(a: Result<u32, Fault>, b: Result<u32, Fault>, first: bool) -> Result<u32, Fault> {
    if first {
        a
    } else {
        b
    }
}
#[inline(never)]
pub fn offset(a: Result<u32, Fault>) -> u64 {
    match a {
        Ok(n) => u64::from(n),
        Err(f) => f.offset.wrapping_add(u64::from(f.code)),
    }
}

#[repr(C)]
pub struct Incoming {
    pub line: u32,
    pub reason: u64,
}
impl From<Incoming> for Fault {
    #[inline(always)]
    fn from(e: Incoming) -> Self {
        Self {
            offset: e.reason.wrapping_add(4),
            code: e.line ^ 0x8000_0000,
        }
    }
}
#[inline(never)]
pub fn widen(a: Result<u32, Incoming>) -> Result<u64, Fault> {
    Ok(u64::from(a?))
}
#[repr(u16)]
pub enum Status {
    Empty = 3,
    Invalid(Fault) = 11,
    Complete { start: u64, end: u64 } = 27,
}
#[inline(never)]
pub fn status(a: Status, b: Status, first: bool) -> Status {
    if first {
        a
    } else {
        b
    }
}
#[repr(C)]
pub struct Flagged {
    pub offset: u64,
    pub code: u32,
    pub fatal: bool,
}
#[inline(never)]
pub fn flagged(a: Option<Flagged>, b: Option<Flagged>, first: bool) -> Option<Flagged> {
    if first {
        a
    } else {
        b
    }
}
#[inline(never)]
pub fn local(a: Result<u32, Fault>, b: Result<u32, Fault>, first: bool) -> u64 {
    let x = if first { a } else { b };
    match x {
        Ok(n) => u64::from(n),
        Err(f) => f.offset ^ u64::from(f.code),
    }
}
#[inline(never)]
pub fn local_flag(a: Option<Flagged>, b: Option<Flagged>, first: bool) -> u32 {
    let value = if first { a } else { b };
    match value {
        None => u32::MAX,
        Some(f) => f.code ^ (f.fatal as u32),
    }
}
#[inline(never)]
pub fn nested(
    a: Result<Option<Flagged>, Fault>,
    b: Result<Option<Flagged>, Fault>,
    first: bool,
) -> Result<Option<Flagged>, Fault> {
    if first {
        a
    } else {
        b
    }
}
#[inline(never)]
pub fn split_status(input: Result<u32, Fault>) -> Result<u32, Status> {
    match input {
        Ok(n) => Ok(n),
        Err(e) => Err(Status::Invalid(e)),
    }
}
