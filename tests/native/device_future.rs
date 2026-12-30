//! Independent executor for the reference trace. A real Waker records each
//! notification and an atomic flag coalesces requests for the next poll.
use std::{
    io::{self, Write},
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
        Arc,
    },
    task::{Context, Poll, Wake, Waker},
};
struct Signal {
    wakes: AtomicU32,
    scheduled: AtomicBool,
}
impl Wake for Signal {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }
    fn wake_by_ref(self: &Arc<Self>) {
        self.wakes.fetch_add(1, Relaxed);
        self.scheduled.store(true, Relaxed);
    }
}
fn main() -> io::Result<()> {
    let mut out = io::BufWriter::new(io::stdout().lock());
    for i in 0..65539u32 {
        let x = i.wrapping_mul(0x9e3779b9);
        let y = (!i).wrapping_mul(0x10001);
        let cancel = (i / 4) % 8;
        let notify = 3 + (i / 32) % 2;
        for v in [x, y, cancel, notify] {
            out.write_all(&v.to_le_bytes())?;
        }
        for (manual, budgets) in [
            (true, [1; 5]),
            (false, [1; 5]),
            (false, [4; 5]),
            (false, [0, 4, 4, 4, 4]),
        ] {
            let signal = Arc::new(Signal {
                wakes: AtomicU32::new(0),
                scheduled: AtomicBool::new(true),
            });
            let waker = Waker::from(signal.clone());
            let mut cx = Context::from_waker(&waker);
            let mut task = std::pin::pin!(device_future::compute(x, y));
            let (mut status, mut result, mut polls) = (1, 0, 0);
            for (round, budget) in (0..5).zip(budgets) {
                if status == 1 {
                    if round == cancel {
                        status = 3;
                        signal.scheduled.store(false, Relaxed);
                    } else {
                        if manual || notify == round {
                            signal.scheduled.store(true, Relaxed);
                        }
                        for _ in 0..budget {
                            if !signal.scheduled.swap(false, Relaxed) {
                                break;
                            }
                            polls += 1;
                            let p = device_future::tick(task.as_mut(), &mut cx);
                            if polls <= (x & 3).min(2) {
                                assert_eq!(p, Poll::Pending);
                            } else {
                                let Poll::Ready(v) = p else {
                                    panic!("missing result")
                                };
                                status = 0;
                                result = v;
                                break;
                            }
                        }
                    }
                }
                let wakes = signal.wakes.load(Relaxed);
                assert_eq!(wakes, if polls > 0 && x & 3 != 0 { 2 } else { 0 });
                for v in [
                    status,
                    result,
                    wakes,
                    polls,
                    u32::from(signal.scheduled.load(Relaxed)),
                ] {
                    out.write_all(&v.to_le_bytes())?;
                }
            }
            assert_ne!(status, 1);
        }
    }
    out.flush()
}
