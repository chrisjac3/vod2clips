//! Runs the [`Queue`] (#23): a worker task takes one job after the other and hands it to a
//! [`Runner`] (the core in the app, a fake in tests). Status changes go to a [`Store`] (the state
//! database and the UI).

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard};

use serde::Serialize;
use tokio::sync::watch;

use crate::queue::{Change, Job, Outcome, Queue, QueueState};

pub type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send>>;

pub trait Runner: Send + Sync + 'static {
    /// Process one VOD until it ends; stop gracefully once `stop` turns `true`.
    fn run(&self, job: Job, stop: watch::Receiver<bool>) -> BoxFuture<Outcome>;
}

pub trait Store: Send + Sync + 'static {
    /// VOD status changes, in order.
    fn changed(&self, changes: &[Change]);
    /// The queue after a change.
    fn published(&self, snapshot: &Snapshot);
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Snapshot {
    pub state: QueueState,
    /// The job being processed, also while it stops.
    pub running: Option<Job>,
    pub pending: Vec<Job>,
}

#[derive(Default)]
struct Inner {
    queue: Queue,
    /// A worker task is running.
    working: bool,
    /// Stops the running job.
    stop: Option<watch::Sender<bool>>,
}

pub struct Jobs {
    inner: Mutex<Inner>,
    runner: Box<dyn Runner>,
    store: Box<dyn Store>,
}

impl Jobs {
    pub fn new(runner: impl Runner, store: impl Store) -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::default(),
            runner: Box::new(runner),
            store: Box::new(store),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        // The state stays consistent even if a holder panicked: every update is a single step.
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    #[must_use]
    pub fn snapshot(&self) -> Snapshot {
        snapshot(&self.lock())
    }

    /// Queue VODs (in this order) and start working if idle. Must be called inside a tokio
    /// runtime.
    pub fn enqueue(self: &Arc<Self>, jobs: impl IntoIterator<Item = Job>) {
        let (changes, snap) = {
            let mut inner = self.lock();
            let changes: Vec<_> = jobs
                .into_iter()
                .filter_map(|job| inner.queue.enqueue(job))
                .collect();
            (changes, snapshot(&inner))
        };
        self.publish(&changes, &snap);
        self.kick();
    }

    /// Stop: nothing new starts, the running core is asked to stop.
    pub fn stop(&self) {
        let (changes, snap) = {
            let mut inner = self.lock();
            let changes = inner.queue.stop();
            if let Some(stop) = &inner.stop {
                let _ = stop.send(true);
            }
            (changes, snapshot(&inner))
        };
        self.publish(&changes, &snap);
    }

    /// Continue after a pause (Claude was unavailable).
    pub fn resume(self: &Arc<Self>) {
        let snap = {
            let mut inner = self.lock();
            inner.queue.resume();
            snapshot(&inner)
        };
        self.publish(&[], &snap);
        self.kick();
    }

    fn kick(self: &Arc<Self>) {
        let mut inner = self.lock();
        if inner.working
            || *inner.queue.state() != QueueState::Idle
            || inner.queue.pending().is_empty()
        {
            return;
        }
        inner.working = true;
        tokio::spawn(Arc::clone(self).work());
    }

    async fn work(self: Arc<Self>) {
        loop {
            let (job, stop, change, snap) = {
                let mut inner = self.lock();
                let Some((job, change)) = inner.queue.start_next() else {
                    inner.working = false;
                    return;
                };
                let (tx, rx) = watch::channel(false);
                inner.stop = Some(tx);
                (job, rx, change, snapshot(&inner))
            };
            self.publish(&[change], &snap);
            tracing::info!(vod = %job.vod_id, reselect = job.reselect, "queue: processing");
            let outcome = self.runner.run(job, stop).await;
            tracing::info!(?outcome, "queue: VOD finished");
            let (changes, snap) = {
                let mut inner = self.lock();
                inner.stop = None;
                let changes = inner.queue.finish(outcome);
                (changes, snapshot(&inner))
            };
            self.publish(&changes, &snap);
        }
    }

    fn publish(&self, changes: &[Change], snap: &Snapshot) {
        if !changes.is_empty() {
            self.store.changed(changes);
        }
        self.store.published(snap);
    }
}

fn snapshot(inner: &Inner) -> Snapshot {
    Snapshot {
        state: inner.queue.state().clone(),
        running: inner.queue.current().cloned(),
        pending: inner.queue.pending().iter().cloned().collect(),
    }
}

#[cfg(test)]
mod tests;
