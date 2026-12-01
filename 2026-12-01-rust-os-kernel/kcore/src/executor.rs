//! A cooperative executor for `async` tasks.
//!
//! A task is a pinned, boxed future. Polling it runs it until it would block,
//! at which point it hands its `Waker` to whatever it is waiting on (the
//! keyboard queue, the timer) and returns `Pending`. When that event happens,
//! often inside an interrupt handler, the waker sets the task's `woken` flag.
//! The executor polls only tasks whose flag is set.
//!
//! Waking is a single atomic store: it never allocates, never locks, and so
//! is safe to call from an interrupt handler. The price is that finding ready
//! tasks means scanning all of them, which is fine for a handful of tasks.
//!
//! The executor itself never sleeps. [`Executor::run_ready`] polls what is
//! ready and returns; the kernel decides what to do when nothing is (halt the
//! CPU until the next interrupt).

use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::task::Wake;
use alloc::vec::Vec;
use core::future::Future;
use core::pin::Pin;
use core::sync::atomic::{AtomicBool, Ordering};
use core::task::{Context, Poll, Waker};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct TaskId(pub u64);

struct TaskWaker {
    woken: AtomicBool,
}

impl Wake for TaskWaker {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.woken.store(true, Ordering::Release);
    }
}

struct Task {
    id: TaskId,
    future: Pin<Box<dyn Future<Output = ()>>>,
    state: Arc<TaskWaker>,
    waker: Waker,
}

#[derive(Default)]
pub struct Executor {
    tasks: Vec<Task>,
    next_id: u64,
    polls: u64,
}

impl Executor {
    pub const fn new() -> Self {
        Executor {
            tasks: Vec::new(),
            next_id: 0,
            polls: 0,
        }
    }

    /// Adds a task. New tasks start out woken so they get their first poll.
    pub fn spawn(&mut self, future: impl Future<Output = ()> + 'static) -> TaskId {
        let id = TaskId(self.next_id);
        self.next_id += 1;
        let state = Arc::new(TaskWaker { woken: AtomicBool::new(true) });
        let waker = Waker::from(Arc::clone(&state));
        self.tasks.push(Task {
            id,
            future: Box::pin(future),
            state,
            waker,
        });
        id
    }

    /// Polls every woken task once. Finished tasks are dropped. Returns the
    /// number of polls made.
    pub fn run_ready(&mut self) -> usize {
        let mut polled = 0;
        self.tasks.retain_mut(|task| {
            // Clear the flag *before* polling: a wake that arrives during the
            // poll must not be lost.
            if !task.state.woken.swap(false, Ordering::AcqRel) {
                return true;
            }
            polled += 1;
            let mut cx = Context::from_waker(&task.waker);
            task.future.as_mut().poll(&mut cx).is_pending()
        });
        self.polls += polled as u64;
        polled
    }

    pub fn has_ready(&self) -> bool {
        self.tasks.iter().any(|t| t.state.woken.load(Ordering::Acquire))
    }

    pub fn is_empty(&self) -> bool {
        self.tasks.is_empty()
    }

    pub fn len(&self) -> usize {
        self.tasks.len()
    }

    pub fn total_polls(&self) -> u64 {
        self.polls
    }

    pub fn task_ids(&self) -> impl Iterator<Item = TaskId> + '_ {
        self.tasks.iter().map(|t| t.id)
    }
}

/// A future that returns `Pending` once (waking itself straight away) and
/// then completes, giving other ready tasks a turn.
pub fn yield_now() -> impl Future<Output = ()> {
    let mut yielded = false;
    core::future::poll_fn(move |cx| {
        if yielded {
            Poll::Ready(())
        } else {
            yielded = true;
            cx.waker().wake_by_ref();
            Poll::Pending
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::Mutex;

    #[test]
    fn tasks_run_to_completion_and_interleave_at_yields() {
        let log = Rc::new(RefCell::new(Vec::new()));
        let mut ex = Executor::new();
        for name in ["a", "b"] {
            let log = Rc::clone(&log);
            ex.spawn(async move {
                for i in 0..3 {
                    log.borrow_mut().push(format!("{name}{i}"));
                    yield_now().await;
                }
            });
        }
        while !ex.is_empty() {
            assert!(ex.has_ready(), "yielding tasks are always ready");
            ex.run_ready();
        }
        assert_eq!(*log.borrow(), ["a0", "b0", "a1", "b1", "a2", "b2"]);
    }

    /// A one-shot channel whose sender can be in another thread, standing in
    /// for an interrupt handler.
    #[derive(Default)]
    struct Slot {
        value: Option<u32>,
        waker: Option<Waker>,
    }

    #[test]
    fn a_blocked_task_is_not_polled_until_woken() {
        let slot = Arc::new(Mutex::new(Slot::default()));
        let got = Rc::new(RefCell::new(None));
        let mut ex = Executor::new();
        {
            let slot = Arc::clone(&slot);
            let got = Rc::clone(&got);
            ex.spawn(async move {
                let v = core::future::poll_fn(|cx| {
                    let mut s = slot.lock().unwrap();
                    match s.value.take() {
                        Some(v) => Poll::Ready(v),
                        None => {
                            s.waker = Some(cx.waker().clone());
                            Poll::Pending
                        }
                    }
                })
                .await;
                *got.borrow_mut() = Some(v);
            });
        }
        assert_eq!(ex.run_ready(), 1);
        assert!(!ex.has_ready());
        assert_eq!(ex.run_ready(), 0, "nothing woke it, so it is not polled");
        assert_eq!(ex.total_polls(), 1);

        let sender = Arc::clone(&slot);
        std::thread::spawn(move || {
            let mut s = sender.lock().unwrap();
            s.value = Some(42);
            s.waker.take().unwrap().wake();
        })
        .join()
        .unwrap();

        assert!(ex.has_ready());
        ex.run_ready();
        assert!(ex.is_empty());
        assert_eq!(*got.borrow(), Some(42));
    }

    #[test]
    fn a_wake_during_the_poll_is_not_lost() {
        let mut ex = Executor::new();
        let polls = Rc::new(RefCell::new(0));
        {
            let polls = Rc::clone(&polls);
            ex.spawn(core::future::poll_fn(move |cx| {
                *polls.borrow_mut() += 1;
                if *polls.borrow() == 1 {
                    cx.waker().wake_by_ref(); // e.g. an interrupt mid-poll
                    Poll::Pending
                } else {
                    Poll::Ready(())
                }
            }));
        }
        ex.run_ready();
        assert!(ex.has_ready());
        ex.run_ready();
        assert!(ex.is_empty());
        assert_eq!(*polls.borrow(), 2);
    }

    #[test]
    fn ids_are_unique_and_finished_tasks_disappear() {
        let mut ex = Executor::new();
        let a = ex.spawn(async {});
        let b = ex.spawn(async { yield_now().await });
        assert_ne!(a, b);
        assert_eq!(ex.len(), 2);
        ex.run_ready();
        assert_eq!(ex.task_ids().collect::<Vec<_>>(), vec![b]);
    }
}
