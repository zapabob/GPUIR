//! One executable with a GPU-compiled numerical kernel and an LLVM host.
use std::{
    cell::Cell,
    future::Future,
    panic::{catch_unwind, AssertUnwindSafe},
    task::{Context, Poll, Waker},
};

#[inline(never)]
pub fn gpu_mix(values: &[u32], index: usize, seed: u32) -> u32 {
    values[index] * 17 + seed
}

pub trait Transform {
    extern "C" fn transform(&self, x: u32) -> u32;
}

struct Add(u32);
struct Multiply(u32);
impl Transform for Add {
    extern "C" fn transform(&self, x: u32) -> u32 {
        x + self.0
    }
}
impl Transform for Multiply {
    extern "C" fn transform(&self, x: u32) -> u32 {
        x * self.0
    }
}

#[inline(never)]
pub fn gpu_dynamic(op: &dyn Transform, x: u32) -> u32 {
    op.transform(x) + 1
}

trait Index {
    fn index(&self) -> usize;
}
struct Slot(usize);
impl Index for Slot {
    fn index(&self) -> usize {
        self.0
    }
}

struct Guard<'a>(&'a Cell<u32>);
impl Drop for Guard<'_> {
    fn drop(&mut self) {
        self.0.set(self.0.get() + 1)
    }
}

async fn compute(slot: &dyn Index, values: &[u32], seed: u32, drops: &Cell<u32>) -> u32 {
    let _guard = Guard(drops);
    let mut suspended = false;
    std::future::poll_fn(|cx| {
        if suspended {
            return Poll::Ready(());
        }
        suspended = true;
        cx.waker().wake_by_ref();
        Poll::Pending
    })
    .await;
    gpu_mix(values, slot.index(), seed)
}

fn run(f: impl Future<Output = u32>) -> u32 {
    let mut f = std::pin::pin!(f);
    assert!(f
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
        .is_pending());
    match f.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("unexpected pending future"),
    }
}

fn main() {
    let drops = Cell::new(0);
    let values: Vec<_> = (0..257u32).map(|x| x * x).collect();
    for i in 0..65536 {
        let op: &dyn Transform = if i % 2 == 0 { &Add(9) } else { &Multiply(3) };
        assert_eq!(
            gpu_dynamic(op, i as u32),
            if i % 2 == 0 {
                i as u32 + 10
            } else {
                i as u32 * 3 + 1
            }
        );
        let pos = i % values.len();
        let slot: Box<dyn Index> = Box::new(Slot(pos));
        assert_eq!(
            run(compute(&*slot, &values, i as u32, &drops)),
            values[pos] * 17 + i as u32
        );
    }
    assert_eq!(drops.get(), 65536);
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let failure = catch_unwind(AssertUnwindSafe(|| {
        run(compute(&Slot(257), &values, 0, &drops))
    }));
    std::panic::set_hook(hook);
    assert!(failure.is_err());
    assert_eq!(drops.get(), 65537);
    let mut cancelled = Box::pin(compute(&Slot(0), &values, 0, &drops));
    assert!(cancelled
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
        .is_pending());
    drop(cancelled);
    assert_eq!(drops.get(), 65538);
    println!("65536 virtual and async calls, cancellation and panic cleanup passed");
}
