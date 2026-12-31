//! One answer from a tick or from the server to work that goes on beside it.

use std::future::Future;
use std::pin::Pin;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use soulkit_server::target::by_target;

/// How long a thread waits before it looks whether there is still an answer to come.
const PATIENCE: Duration = Duration::from_millis(500);

/// Whoever waits, if it is no thread.
type Waiting = Arc<Mutex<Option<Waker>>>;

/// Gives the answer. Dropped without one, it tells that none will come.
#[derive(Debug)]
pub struct Teller<T> {
    /// Gone once there is nothing more to tell.
    sender: Option<Sender<T>>,
    waiting: Waiting,
}

/// Waits for the answer.
#[derive(Debug)]
pub struct Answer<T> {
    receiver: Receiver<T>,
    waiting: Waiting,
}

/// Both ends of a question.
pub fn question<T>() -> (Teller<T>, Answer<T>) {
    let (sender, receiver) = channel();
    let waiting = Waiting::default();
    let teller = Teller {
        sender: Some(sender),
        waiting: Arc::clone(&waiting),
    };
    (teller, Answer { receiver, waiting })
}

impl<T> Teller<T> {
    /// Gives the answer. `false` if nobody waits for it any more.
    pub fn tell(mut self, answer: T) -> bool {
        let sender = self.sender.take();
        sender.is_some_and(|sender| sender.send(answer).is_ok())
    }
}

impl<T> Drop for Teller<T> {
    fn drop(&mut self) {
        // First, so that whoever wakes finds out that there is no answer.
        self.sender = None;
        let mut waiting = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
        let waker = waiting.take();
        drop(waiting);
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

impl<T> Answer<T> {
    /// The answer, `None` if none will come. On native the thread waits here, so nobody may wait for
    /// it, and gives up once `is_over`. The WASM build has no thread for that: there the work goes on
    /// when the answer is there.
    pub async fn get(self, is_over: impl Fn() -> bool) -> Option<T> {
        if by_target(false, true) {
            return self.await;
        }
        loop {
            match self.receiver.recv_timeout(PATIENCE) {
                Ok(answer) => return Some(answer),
                Err(RecvTimeoutError::Timeout) if !is_over() => {}
                Err(_) => return None,
            }
        }
    }
}

impl<T> Future for Answer<T> {
    type Output = Option<T>;

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Option<T>> {
        // The teller takes the waker after its answer, so none is missed.
        let mut waiting = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
        match self.receiver.try_recv() {
            Ok(answer) => Poll::Ready(Some(answer)),
            Err(TryRecvError::Disconnected) => Poll::Ready(None),
            Err(TryRecvError::Empty) => {
                *waiting = Some(context.waker().clone());
                Poll::Pending
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::pin::pin;
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
    use std::task::Wake;

    use super::*;

    struct Count(AtomicUsize);

    impl Wake for Count {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Relaxed);
        }
    }

    #[test]
    fn whoever_waits_is_woken_with_the_answer_and_without_one() {
        for told in [Some(7), None] {
            let count = Arc::new(Count(AtomicUsize::new(0)));
            let waker = Waker::from(Arc::clone(&count));
            let mut context = Context::from_waker(&waker);
            let (teller, answer) = question();
            let mut answer = pin!(answer);
            assert_eq!(answer.as_mut().poll(&mut context), Poll::Pending);
            match told {
                Some(told) => assert!(teller.tell(told)),
                None => drop(teller),
            }
            assert_eq!(count.0.load(Relaxed), 1);
            assert_eq!(answer.poll(&mut context), Poll::Ready(told));
        }
        let (teller, answer) = question();
        drop(answer);
        assert!(!teller.tell(7));
    }
}
