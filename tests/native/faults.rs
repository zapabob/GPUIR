use faults::Fault;
use faults::{Flagged, Incoming, Status};
fn status(i: u32, x: u64) -> Status {
    match i % 3 {
        0 => Status::Empty,
        1 => Status::Invalid(fault((x, i))),
        _ => Status::Complete { start: x, end: !x },
    }
}
fn decode(s: Status) -> (u16, u64, u64) {
    match s {
        Status::Empty => (3, 0, 0),
        Status::Invalid(f) => (11, f.offset, u64::from(f.code)),
        Status::Complete { start, end } => (27, start, end),
    }
}
fn fault((offset, code): (u64, u32)) -> Fault {
    Fault { offset, code }
}
fn parts(e: Fault) -> (u64, u32) {
    (e.offset, e.code)
}
fn main() {
    for i in 0..65536u32 {
        let n = i.wrapping_mul(0x10001);
        let x = u64::from(i).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let y = !x;
        let a = if i & 1 == 0 { Ok(n) } else { Err((x, n)) };
        let b = if i & 2 == 0 { Ok(!n) } else { Err((y, !n)) };
        assert_eq!(
            faults::propagate(a.map_err(fault), !i).map_err(parts),
            a.map(|v| v.wrapping_add(!i))
        );
        let left = a.map(|_| x);
        let right = b.map(|_| y.rotate_left(i));
        assert_eq!(
            faults::then(left.map_err(fault), right.map_err(fault)).map_err(parts),
            left.and_then(|v| right.map(|w| v.wrapping_add(w)))
        );
        let first = i & 4 == 0;
        let selected = if first { a } else { b };
        assert_eq!(
            faults::local(a.map_err(fault), b.map_err(fault), first),
            match selected {
                Ok(v) => u64::from(v),
                Err((off, code)) => off ^ u64::from(code),
            }
        );
        assert_eq!(
            faults::widen(a.map_err(|(reason, line)| Incoming { line, reason })).map_err(parts),
            a.map(u64::from)
                .map_err(|(off, c)| (off.wrapping_add(4), c ^ 0x8000_0000))
        );
        assert_eq!(
            decode(faults::status(status(i, x), status(i + 1, y), first)),
            decode(if first {
                status(i, x)
            } else {
                status(i + 1, y)
            })
        );
        let flag = |(offset, code)| Flagged {
            offset,
            code,
            fatal: i & 8 != 0,
        };
        let opt = selected.err().map(|(off, c)| (off, c, i & 8 != 0));
        let left = a.map(|_| b.err());
        let right = b.map(|_| a.err());
        let pack =
            |v: Result<Option<(u64, u32)>, (u64, u32)>| v.map(|a| a.map(flag)).map_err(fault);
        assert_eq!(
            faults::nested(pack(left), pack(right), first)
                .map(|v| v.map(|e| (e.offset, e.code, e.fatal)))
                .map_err(parts),
            (if first { left } else { right }).map(|opt| opt.map(|(off, c)| (off, c, i & 8 != 0)))
        );
        assert_eq!(
            faults::split_status(a.map_err(fault)).map_err(decode),
            a.map_err(|(off, c)| (11, off, u64::from(c)))
        );
        assert_eq!(
            faults::flagged(a.err().map(flag), b.err().map(flag), first)
                .map(|e| (e.offset, e.code, e.fatal)),
            opt
        );
        assert_eq!(
            faults::local_flag(a.err().map(flag), b.err().map(flag), first),
            opt.map_or(u32::MAX, |(_, c, f)| c ^ u32::from(f))
        );
        assert_eq!(
            faults::choose(a.map_err(fault), b.map_err(fault), first).map_err(parts),
            if first { a } else { b }
        );
        assert_eq!(
            faults::offset(a.map_err(fault)),
            match a {
                Ok(m) => u64::from(m),
                Err((off, c)) => off.wrapping_add(u64::from(c)),
            }
        );
    }
    println!("65536 compound error cases passed");
}
