#![no_std]
#![feature(type_alias_impl_trait)]
use core::{
    future::Future,
    pin::Pin,
    task::{Context, Poll},
};
struct Once(bool);
impl Future for Once {
    type Output = ();
    #[inline(always)]
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        if self.0 {
            Poll::Ready(())
        } else {
            self.0 = true;
            cx.waker().wake_by_ref();
            Poll::Pending
        }
    }
}
pub struct Guard<'a>(pub &'a mut u32);
impl Drop for Guard<'_> {
    #[inline(never)]
    fn drop(&mut self) {
        *self.0 += 1;
    }
}
pub type Task<'a> = impl Future<Output = u32> + 'a;
#[define_opaque(Task)]
#[inline(never)]
pub fn new<'a>(x: u32, d: &'a mut u32) -> Task<'a> {
    async move {
        let _g = Guard(d);
        Once(false).await;
        let y = x * 5;
        Once(false).await;
        y + 1
    }
}
/// # Safety
/// Pass a live, pinned task. Do not use or drop it again after cancellation.
#[inline(never)]
pub unsafe fn cancel(t: *mut Task<'_>) {
    unsafe { core::ptr::drop_in_place(t) }
}
#[inline(never)]
pub fn tick(task: Pin<&mut Task<'_>>, cx: &mut Context<'_>) -> Poll<u32> {
    task.poll(cx)
}

#[inline(never)]
pub async fn immediate(x: u32) -> u32 {
    x * 7 + 2
}
