use std::future::Future;
use std::task::{Context, Poll, Waker};

pub fn resolve<F: Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    match future
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    {
        Poll::Ready(result) => result,
        Poll::Pending => panic!("contract fixture cannot perform I/O"),
    }
}
