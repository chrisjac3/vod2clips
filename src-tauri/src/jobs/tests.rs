use std::time::Duration;

use tokio::sync::{mpsc, oneshot};

use super::*;
use crate::db::VodStatus;

/// A started job: the test decides its outcome; `stop` shows whether a stop was requested.
struct Started {
    job: Job,
    stop: watch::Receiver<bool>,
    finish: oneshot::Sender<Outcome>,
}

struct FakeRunner(mpsc::UnboundedSender<Started>);

impl Runner for FakeRunner {
    fn run(&self, job: Job, stop: watch::Receiver<bool>) -> BoxFuture<Outcome> {
        let (finish, outcome) = oneshot::channel();
        self.0
            .send(Started { job, stop, finish })
            .expect("test is listening");
        Box::pin(async move { outcome.await.unwrap_or(Outcome::Cancelled) })
    }
}

#[derive(Clone, Default)]
struct Recorder {
    changes: Arc<Mutex<Vec<(String, VodStatus)>>>,
    snapshots: Arc<Mutex<Vec<Snapshot>>>,
}

impl Store for Recorder {
    fn changed(&self, changes: &[Change]) {
        self.changes
            .lock()
            .unwrap()
            .extend(changes.iter().map(|c| (c.vod_id.clone(), c.status)));
    }
    fn published(&self, snapshot: &Snapshot) {
        self.snapshots.lock().unwrap().push(snapshot.clone());
    }
}

impl Recorder {
    fn take(&self) -> Vec<(String, VodStatus)> {
        std::mem::take(&mut *self.changes.lock().unwrap())
    }
}

fn setup() -> (Arc<Jobs>, mpsc::UnboundedReceiver<Started>, Recorder) {
    let (tx, rx) = mpsc::unbounded_channel();
    let store = Recorder::default();
    (Jobs::new(FakeRunner(tx), store.clone()), rx, store)
}

fn jobs(ids: &[&str]) -> Vec<Job> {
    ids.iter().map(|id| Job::new(*id)).collect()
}

fn s(id: &str, status: VodStatus) -> (String, VodStatus) {
    (id.to_owned(), status)
}

async fn next(rx: &mut mpsc::UnboundedReceiver<Started>) -> Started {
    tokio::time::timeout(Duration::from_secs(5), rx.recv())
        .await
        .expect("a job starts")
        .expect("runner alive")
}

/// Wait until the worker has processed what it was given.
async fn settle(jobs: &Jobs, state: &QueueState) {
    for _ in 0..500 {
        if jobs.snapshot().state == *state && !jobs.lock().working {
            return;
        }
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    panic!("queue did not settle: {:?}", jobs.snapshot());
}

#[tokio::test]
async fn processes_queued_vods_one_after_the_other() {
    let (q, mut rx, store) = setup();
    q.enqueue(jobs(&["1", "2"]));
    let first = next(&mut rx).await;
    assert_eq!(first.job.vod_id, "1");
    assert!(rx.try_recv().is_err(), "only one job at a time");
    first.finish.send(Outcome::Done { out_dir: None }).unwrap();
    next(&mut rx)
        .await
        .finish
        .send(Outcome::Failed {
            message: "boom".into(),
        })
        .unwrap();
    settle(&q, &QueueState::Idle).await;
    assert_eq!(
        store.take(),
        [
            s("1", VodStatus::Queued),
            s("2", VodStatus::Queued),
            s("1", VodStatus::Running),
            s("1", VodStatus::Done),
            s("2", VodStatus::Running),
            s("2", VodStatus::Error),
        ]
    );
    assert_eq!(
        store.snapshots.lock().unwrap().last().unwrap(),
        &Snapshot {
            state: QueueState::Idle,
            running: None,
            pending: Vec::new()
        }
    );

    // A new VOD later starts a new worker.
    q.enqueue(jobs(&["3"]));
    assert_eq!(next(&mut rx).await.job.vod_id, "3");
}

#[tokio::test]
async fn stop_signals_the_running_job_and_releases_the_rest() {
    let (q, mut rx, store) = setup();
    q.enqueue(jobs(&["1", "2"]));
    let mut first = next(&mut rx).await;
    store.take();
    q.stop();
    first.stop.changed().await.unwrap();
    assert!(*first.stop.borrow());
    assert_eq!(store.take(), [s("2", VodStatus::Open)]);
    assert_eq!(q.snapshot().running, Some(Job::new("1")), "until it ended");
    assert_eq!(
        q.snapshot().state,
        QueueState::Stopping {
            vod_id: "1".into(),
            select_only: false
        }
    );

    first.finish.send(Outcome::Cancelled).unwrap();
    settle(&q, &QueueState::Idle).await;
    assert_eq!(store.take(), [s("1", VodStatus::Open)]);
    assert!(rx.try_recv().is_err(), "nothing else started");
}

#[tokio::test]
async fn claude_unavailable_pauses_until_resumed() {
    let (q, mut rx, store) = setup();
    q.enqueue(jobs(&["1", "2"]));
    next(&mut rx)
        .await
        .finish
        .send(Outcome::ClaudeUnavailable {
            message: "limit".into(),
        })
        .unwrap();
    let paused = QueueState::Paused {
        reason: "limit".into(),
    };
    settle(&q, &paused).await;
    q.enqueue(jobs(&["2"]));
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert!(rx.try_recv().is_err(), "nothing starts while paused");

    store.take();
    q.resume();
    let second = next(&mut rx).await;
    assert_eq!(second.job.vod_id, "2");
    assert_eq!(store.take(), [s("2", VodStatus::Running)]);
}

#[tokio::test]
async fn enqueueing_a_running_vod_again_changes_nothing() {
    let (q, mut rx, store) = setup();
    q.enqueue(jobs(&["1"]));
    let first = next(&mut rx).await;
    store.take();
    q.enqueue(jobs(&["1"]));
    assert_eq!(store.take(), []);
    first.finish.send(Outcome::Done { out_dir: None }).unwrap();
    settle(&q, &QueueState::Idle).await;
    assert!(rx.try_recv().is_err());
}
