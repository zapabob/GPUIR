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
    linked(&mut out, true)?;
    linked(&mut out, false)?;
    out.flush()
}

// This serial executor deliberately scans every task and uses ordinary
// arrays for the current and next round. It has no CUDA queue logic.
fn linked(out: &mut impl Write, external: bool) -> io::Result<()> {
    const N: usize = 65539;
    const WAKE: u32 = 1;
    const CANCEL: u32 = 2;
    let mut tasks = Vec::with_capacity(N);
    let mut edges = Vec::with_capacity(N);
    for i in 0..N as u32 {
        let x = i.wrapping_mul(0x9e3779b9);
        let y = (!i).wrapping_mul(0x10001);
        tasks.push(Box::pin(device_future::compute(x, y)));
        // Thousands of immediate completions target task 2. Its own wake
        // competes with the cancellation from task 0. Other groups form
        // chains, with terminal callbacks returning to an already ready task.
        let edge = match i % 4 {
            0 if i == 0 => (2, CANCEL),
            0 => (2, WAKE),
            1 if i % 16 == 5 => (i + 1, CANCEL),
            1 | 2 => (i + 1, WAKE),
            _ => (0, WAKE),
        };
        edges.push(edge);
        if external {
            out.write_all(&edge.0.to_le_bytes())?;
            out.write_all(&edge.1.to_le_bytes())?;
        }
    }
    let mut state = vec![[1u32, 0, 0, 0, 1]; N];
    let mut events = vec![WAKE; N];
    let signal = Arc::new(Signal {
        wakes: AtomicU32::new(0),
        scheduled: AtomicBool::new(false),
    });
    let waker = Waker::from(signal.clone());
    let mut cx = Context::from_waker(&waker);
    for round in 0..6 {
        let mut next = vec![0u32; N];
        for i in 0..N {
            let [status, value, wakes, polls, scheduled] = &mut state[i];
            if *status != 1 || events[i] == 0 {
                continue;
            }
            *scheduled = 0;
            if events[i] & CANCEL != 0 {
                *status = 3;
            } else {
                *polls += 1;
                if let Poll::Ready(v) = device_future::tick(tasks[i].as_mut(), &mut cx) {
                    *status = 0;
                    *value = v;
                }
                *wakes += signal.wakes.swap(0, Relaxed);
                if signal.scheduled.swap(false, Relaxed) && *status == 1 {
                    *scheduled = 1;
                    next[i] |= WAKE;
                }
            }
            if *status != 1 {
                let (id, bits) = edges[i];
                if let Some(dest) = next.get_mut(id as usize) {
                    *dest |= bits;
                }
            }
        }
        if external && round == 1 {
            // External notifications arrive in the same wave as completions.
            for i in 0..N {
                let id = i / 8 * 8 + if i % 2 == 0 { 6 } else { 7 };
                if let Some(dest) = next.get_mut(id) {
                    *dest |= WAKE;
                }
            }
            assert_eq!(next[6], WAKE | CANCEL);
            assert_eq!(next[7], WAKE);
        }
        if round == 0 {
            assert_eq!(next[2], WAKE | CANCEL);
        }
        for (task, mask) in state.iter().zip(&next) {
            for v in task.iter().chain([mask]) {
                out.write_all(&v.to_le_bytes())?;
            }
        }
        events = next;
    }
    assert!(events.iter().all(|e| *e == 0));
    assert!(state.iter().all(|t| t[0] != 1));
    Ok(())
}
