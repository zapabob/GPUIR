use std::{
    mem::ManuallyDrop,
    panic::{catch_unwind, AssertUnwindSafe},
    pin::Pin,
    task::{Context, Poll, Waker},
};
use std::{
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    task::Wake,
};
struct Signal(AtomicUsize, usize);
impl Wake for Signal {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }
    fn wake_by_ref(self: &Arc<Self>) {
        if self.0.fetch_add(1, Ordering::Relaxed) + 1 == self.1 {
            panic!("notification failed");
        }
    }
}
fn run(x: u32, polls: u32) {
    let mut count = 8;
    let mut task = ManuallyDrop::new(futures::new(x, &mut count));
    let signal = Arc::new(Signal(AtomicUsize::new(0), 0));
    let waker = Waker::from(signal.clone());
    let mut cx = Context::from_waker(&waker);
    // The task stays in the same stack slot through its final in-place drop.
    unsafe {
        let ptr = &raw mut *task;
        for _ in 0..polls.min(2) {
            assert_eq!(
                futures::tick(Pin::new_unchecked(&mut *ptr), &mut cx),
                Poll::Pending
            );
        }
        if polls > 2 {
            assert_eq!(
                futures::tick(Pin::new_unchecked(&mut *ptr), &mut cx),
                Poll::Ready(x.wrapping_mul(5).wrapping_add(1))
            );
        }
        if polls > 3 {
            assert!(catch_unwind(AssertUnwindSafe(|| futures::tick(
                Pin::new_unchecked(&mut *ptr),
                &mut cx
            )))
            .is_err());
        }
        futures::cancel(ptr);
    }
    assert_eq!(signal.0.load(Ordering::Relaxed), polls.min(2) as usize);
    assert_eq!(count, if polls == 0 { 8 } else { 9 });
}
fn failed_wake(at: usize) {
    let mut count = 0;
    let mut task = ManuallyDrop::new(futures::new(33, &mut count));
    let signal = Arc::new(Signal(AtomicUsize::new(0), at));
    let waker = Waker::from(signal.clone());
    let mut cx = Context::from_waker(&waker);
    // Keep the task pinned and use its drop glue exactly once, even after panic.
    unsafe {
        let ptr = &raw mut *task;
        if at == 2 {
            assert_eq!(
                futures::tick(Pin::new_unchecked(&mut *ptr), &mut cx),
                Poll::Pending
            );
        }
        let failure = catch_unwind(AssertUnwindSafe(|| {
            futures::tick(Pin::new_unchecked(&mut *ptr), &mut cx)
        }));
        assert_eq!(
            failure.unwrap_err().downcast_ref::<&str>(),
            Some(&"notification failed")
        );
        assert!(catch_unwind(AssertUnwindSafe(|| futures::tick(
            Pin::new_unchecked(&mut *ptr),
            &mut cx
        )))
        .is_err());
        futures::cancel(ptr);
    }
    assert_eq!(signal.0.load(Ordering::Relaxed), at);
    assert_eq!(count, 1);
}
fn main() {
    for i in 0..65536u32 {
        let x = i.wrapping_mul(0x10001);
        let mut quick = std::pin::pin!(futures::immediate(x));
        assert_eq!(
            std::future::Future::poll(quick.as_mut(), &mut Context::from_waker(Waker::noop())),
            Poll::Ready(x.wrapping_mul(7).wrapping_add(2))
        );
        run(x, 0);
        run(x, 1);
        run(x, 2);
        run(x, 3);
    }
    run(33, 4);
    failed_wake(1);
    failed_wake(2);
    println!(
        "65536 async inputs, two suspensions, wake counts, cancellation and panic cleanup passed"
    );
}
