#![no_std]
// An owned Waker has clone/drop semantics that a device flag cannot reproduce.
use core::{
    future::Future,
    pin::Pin,
    task::{Context, Poll},
};

pub struct Owned(pub bool);

impl Future for Owned {
    type Output = ();
    #[inline(never)]
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        if self.0 {
            return Poll::Ready(());
        }
        self.0 = true;
        cx.waker().clone().wake();
        Poll::Pending
    }
}
