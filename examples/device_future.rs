#![no_std]
#![feature(type_alias_impl_trait)]
use core::{
    future::Future,
    pin::Pin,
    task::{Context, Poll},
};

// Two notifications request one further poll of this same task.
struct YieldOnce(bool);
impl Future for YieldOnce {
    type Output = ();
    #[inline(never)]
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        if self.0 {
            return Poll::Ready(());
        }
        self.0 = true;
        cx.waker().wake_by_ref();
        cx.waker().wake_by_ref();
        Poll::Pending
    }
}

// The driver supplies the second event through a per-lane mask.

struct Barrier(bool);
impl Future for Barrier {
    type Output = ();
    #[inline(never)]
    fn poll(mut self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<()> {
        if self.0 {
            Poll::Ready(())
        } else {
            self.0 = true;
            Poll::Pending
        }
    }
}

pub type Computation = impl Future<Output = u32>;
#[define_opaque(Computation)]
#[inline(never)]
pub fn compute(x: u32, y: u32) -> Computation {
    async move {
        let a = (x * 17) ^ y;
        if x & 3 == 0 {
            return a;
        }
        YieldOnce(false).await;
        let b = a * 23 + x;
        if x & 3 == 1 {
            return b;
        }
        Barrier(false).await;
        (b ^ (y * 9)) + a
    }
}
#[inline(never)]
pub fn tick(task: Pin<&mut Computation>, cx: &mut Context<'_>) -> Poll<u32> {
    task.poll(cx)
}
