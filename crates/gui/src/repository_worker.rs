//! Runs repository work (git commands, file I/O) off the UI thread.
//!
//! Thread ownership: the [`RepositoryWorker`] handle lives on the UI thread;
//! the `repository-worker` thread runs queued jobs one at a time, in order.
//! [`RepositoryWorker::spawn_pool`] starts several threads sharing one
//! queue instead (jobs start in order but may finish in any order).
//! [`RepositoryWorker::run`] returns a future that resolves on the UI thread
//! (when polled by `slint::spawn_local`) once the job is done, so callers
//! update UI state without locks or cross-thread UI access.

use std::cell::RefCell;
use std::future::Future;
use std::pin::Pin;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll, Waker};
use std::thread::{self, JoinHandle};

type Job = Box<dyn FnOnce() + Send>;

/// Executes jobs on a dedicated thread, or immediately on the calling
/// thread (tests).
pub(crate) struct RepositoryWorker {
    sender: RefCell<Option<Sender<Job>>>,
    threads: RefCell<Vec<JoinHandle<()>>>,
    inline: bool,
}

impl RepositoryWorker {
    /// Starts the worker thread.
    ///
    /// # Errors
    ///
    /// Returns an error if the thread cannot be spawned.
    pub(crate) fn spawn() -> std::io::Result<Self> {
        Self::spawn_pool("repository-worker", 1)
    }

    /// Starts `size` (at least one) threads named `name` that take jobs
    /// from one shared queue.
    ///
    /// # Errors
    ///
    /// Returns an error if a thread cannot be spawned.
    pub(crate) fn spawn_pool(name: &str, size: usize) -> std::io::Result<Self> {
        let (sender, receiver) = mpsc::channel::<Job>();
        let receiver = Arc::new(Mutex::new(receiver));
        let worker = Self {
            sender: RefCell::new(Some(sender)),
            threads: RefCell::new(Vec::new()),
            inline: false,
        };
        for _ in 0..size.max(1) {
            let receiver = Arc::clone(&receiver);
            let thread = thread::Builder::new()
                .name(name.to_owned())
                .spawn(move || {
                    loop {
                        // The lock is held only while waiting for the next
                        // job, never while running one.
                        let next = receiver
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .recv();
                        let Ok(job) = next else { break };
                        // A failing job must not stop the worker; its future
                        // resolves to `None`.
                        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(job)).is_err() {
                            tracing::error!("background job panicked");
                        }
                    }
                })?;
            worker.threads.borrow_mut().push(thread);
        }
        Ok(worker)
    }

    /// A worker that runs each job immediately on the calling thread, so its
    /// futures are ready at once. For tests.
    #[cfg(test)]
    pub(crate) fn inline() -> Self {
        Self {
            sender: RefCell::new(None),
            threads: RefCell::new(Vec::new()),
            inline: true,
        }
    }

    /// Queues `job`; the returned future resolves to its result, or to
    /// `None` if the job could not run (the worker stopped, or it panicked).
    pub(crate) fn run<T, F>(&self, job: F) -> JobResult<T>
    where
        T: Send + 'static,
        F: FnOnce() -> T + Send + 'static,
    {
        let slot = Arc::new(Mutex::new(Slot::default()));
        let completer = Completer {
            slot: Arc::clone(&slot),
        };
        let job: Job = Box::new(move || completer.complete(job()));
        if self.inline {
            job();
        } else {
            let sent = self
                .sender
                .borrow()
                .as_ref()
                .is_some_and(|sender| sender.send(job).is_ok());
            if !sent {
                // The job (and its completer) was dropped: resolves to None.
                tracing::warn!("repository worker stopped; job not run");
            }
        }
        JobResult { slot }
    }

    /// Stops accepting jobs, finishes queued ones, and waits for the
    /// threads to exit. Later calls do nothing.
    pub(crate) fn finish(&self) {
        drop(self.sender.borrow_mut().take());
        let threads = std::mem::take(&mut *self.threads.borrow_mut());
        for thread in threads {
            if thread.join().is_err() {
                tracing::error!("worker thread panicked");
            }
        }
    }
}

impl RepositoryWorker {
    /// Stops accepting jobs without waiting: queued jobs still run, but the
    /// threads are left to finish on their own (for work that may wait on
    /// the network at shutdown). Later calls do nothing.
    pub(crate) fn detach(&self) {
        drop(self.sender.borrow_mut().take());
        // Dropping the handles detaches the threads.
        self.threads.borrow_mut().clear();
    }
}

impl Drop for RepositoryWorker {
    fn drop(&mut self) {
        self.finish();
    }
}

/// Shared between a job and its future.
struct Slot<T> {
    value: Option<T>,
    /// The job finished or was dropped; no value will come after this.
    done: bool,
    waker: Option<Waker>,
}

impl<T> Default for Slot<T> {
    fn default() -> Self {
        Self {
            value: None,
            done: false,
            waker: None,
        }
    }
}

/// Delivers a job's result; marks the job done even if dropped unfinished
/// (e.g. on panic or when the worker stopped).
struct Completer<T> {
    slot: Arc<Mutex<Slot<T>>>,
}

impl<T> Completer<T> {
    fn complete(self, value: T) {
        self.slot
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .value = Some(value);
        // `Drop` marks it done and wakes the future.
    }
}

impl<T> Drop for Completer<T> {
    fn drop(&mut self) {
        let waker = {
            let mut slot = self.slot.lock().unwrap_or_else(PoisonError::into_inner);
            slot.done = true;
            slot.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

/// Future of a job's result; see [`RepositoryWorker::run`].
pub(crate) struct JobResult<T> {
    slot: Arc<Mutex<Slot<T>>>,
}

impl<T> Future for JobResult<T> {
    type Output = Option<T>;

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        let mut slot = self.slot.lock().unwrap_or_else(PoisonError::into_inner);
        if slot.done {
            Poll::Ready(slot.value.take())
        } else {
            slot.waker = Some(context.waker().clone());
            Poll::Pending
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::mpsc;

    use super::*;

    /// Polls `future` to completion on this thread, parking between polls.
    pub(crate) fn block_on<F: Future>(future: F) -> F::Output {
        struct ThreadWaker(thread::Thread);
        impl std::task::Wake for ThreadWaker {
            fn wake(self: Arc<Self>) {
                self.0.unpark();
            }
        }
        let waker = Waker::from(Arc::new(ThreadWaker(thread::current())));
        let mut context = Context::from_waker(&waker);
        let mut future = std::pin::pin!(future);
        loop {
            if let Poll::Ready(output) = future.as_mut().poll(&mut context) {
                return output;
            }
            thread::park();
        }
    }

    #[test]
    fn jobs_run_on_the_worker_thread_in_order() {
        let worker = RepositoryWorker::spawn().unwrap();
        let first = worker.run(|| thread::current().name().map(str::to_owned));
        let second = worker.run(|| 2);
        assert_eq!(block_on(first), Some(Some("repository-worker".to_owned())));
        assert_eq!(block_on(second), Some(2));
        worker.finish();
    }

    #[test]
    fn result_waits_for_a_slow_job() {
        let worker = RepositoryWorker::spawn().unwrap();
        let (release, gate) = mpsc::channel::<()>();
        let result = worker.run(move || {
            gate.recv().unwrap();
            "done"
        });
        release.send(()).unwrap();
        assert_eq!(block_on(result), Some("done"));
    }

    #[test]
    fn jobs_after_finish_resolve_to_none() {
        let worker = RepositoryWorker::spawn().unwrap();
        worker.finish();
        assert_eq!(block_on(worker.run(|| 1)), None);
        worker.finish();
    }

    #[test]
    fn panicking_job_resolves_to_none_and_worker_keeps_running() {
        let worker = RepositoryWorker::spawn().unwrap();
        let result = worker.run(|| -> u8 { panic!("job failed") });
        assert_eq!(block_on(result), None);
        assert_eq!(block_on(worker.run(|| 3)), Some(3));
        worker.finish();
    }

    #[test]
    fn pool_threads_run_jobs_in_parallel() {
        let pool = RepositoryWorker::spawn_pool("avatar-worker", 2);
        let pool = pool.unwrap();
        let (release, gate) = mpsc::channel::<()>();
        // The first job blocks one thread until the second job (on the
        // other thread) releases it.
        let blocked = pool.run(move || gate.recv().is_ok());
        let releaser = pool.run(move || {
            release.send(()).unwrap();
            thread::current().name().map(str::to_owned)
        });
        assert_eq!(block_on(releaser), Some(Some("avatar-worker".to_owned())));
        assert_eq!(block_on(blocked), Some(true));
        pool.finish();
    }

    #[test]
    fn detached_workers_take_no_more_jobs() {
        let worker = RepositoryWorker::spawn_pool("detach-test", 2).unwrap();
        worker.detach();
        assert_eq!(block_on(worker.run(|| 1)), None);
        worker.finish();
    }

    #[test]
    fn inline_worker_resolves_immediately() {
        let worker = RepositoryWorker::inline();
        let mut result = std::pin::pin!(worker.run(|| 5));
        let mut context = Context::from_waker(Waker::noop());
        assert_eq!(result.as_mut().poll(&mut context), Poll::Ready(Some(5)));
    }
}
