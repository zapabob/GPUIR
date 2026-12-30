//! Reference trace from the Rust Future, including cancellation and terminal states.
use std::{
    io::{self, Write},
    task::{Context, Poll, Waker},
};
fn main() -> io::Result<()> {
    let mut out = io::BufWriter::new(io::stdout().lock());
    let mut cx = Context::from_waker(Waker::noop());
    for i in 0..65539u32 {
        let x = i.wrapping_mul(0x9e3779b9);
        let y = (!i).wrapping_mul(0x10001);
        let cancel = if (i / 4) % 8 < 3 { (i / 4) % 8 } else { 4 };
        let mut task = std::pin::pin!(device_future::compute(x, y));
        let (mut status, mut result) = (1, 0);
        for v in [x, y, cancel] {
            out.write_all(&v.to_le_bytes())?;
        }
        for step in 0..4 {
            if status == 1 {
                if step == cancel {
                    status = 3;
                } else {
                    let p = device_future::tick(task.as_mut(), &mut cx);
                    if step < (x & 3).min(2) {
                        assert_eq!(p, Poll::Pending);
                    } else {
                        let Poll::Ready(value) = p else {
                            panic!("missing result")
                        };
                        status = 0;
                        result = value;
                    }
                }
            }
            for v in [status, result] {
                out.write_all(&v.to_le_bytes())?;
            }
        }
    }
    out.flush()
}
