//! Runs the Python core as a sidecar (ADR 0002, ADR 0007): contained in a process group, events
//! decoded from stdout and coalesced for the UI, stderr into the log, graceful stop with a deadline.

use std::ffi::OsString;
use std::io;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{mpsc, oneshot, watch};

use crate::platform::{Platform, ProcessGroup};
use crate::protocol::{Envelope, Event, LineDecoder};

/// UI batches per second at most (ADR 0002: ~10 UI events/s in total).
pub const UI_INTERVAL: Duration = Duration::from_millis(100);
/// Time the core gets to stop after `cancel` before its process tree is terminated.
pub const STOP_GRACE: Duration = Duration::from_secs(5);
/// After the core exited, how long [`RunningJob::wait`] waits for its last events. Bounded, as a
/// leftover grandchild could keep stdout open.
const DRAIN: Duration = Duration::from_secs(2);

/// What to run: program, arguments, working directory and extra environment (fixed values from the
/// runtime, never UI input).
#[derive(Debug, Clone, Default)]
pub struct CoreCommand {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub cwd: Option<PathBuf>,
    /// Added to the app's environment, e.g. [`crate::runtime::Layout::core_env`].
    pub env: Vec<(OsString, OsString)>,
}

/// Receives batches of events, at most one batch per [`UI_INTERVAL`].
pub type Sink = Box<dyn FnMut(Vec<Envelope>) + Send>;

/// The core has exited; `code` is `None` when it was killed.
#[derive(Debug, Clone, Copy)]
struct Exited {
    code: Option<i32>,
}

/// A running core. Dropping it terminates the whole process tree.
pub struct RunningJob {
    stdin: Option<ChildStdin>,
    group: Box<dyn ProcessGroup>,
    exit: watch::Receiver<Option<Exited>>,
    kill: Option<oneshot::Sender<()>>,
    /// Ends after the sink got the last batch.
    events: Option<tokio::task::JoinHandle<()>>,
}

/// Start the core. Must be called inside a tokio runtime.
///
/// # Errors
/// If the program cannot be started or not be put into a process group.
///
/// # Panics
/// Never in practice: stdout and stderr are always piped before spawning.
pub fn start(
    cmd: &CoreCommand,
    platform: &Arc<dyn Platform>,
    sink: Sink,
) -> io::Result<RunningJob> {
    let mut command = Command::new(&cmd.program);
    command
        .args(&cmd.args)
        .envs(cmd.env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if let Some(cwd) = &cmd.cwd {
        command.current_dir(cwd);
    }
    platform.prepare(&mut command);
    let mut child = command.spawn()?;
    let group = match platform.contain(&child) {
        Ok(group) => group,
        Err(e) => {
            let _ = child.start_kill();
            return Err(e);
        }
    };

    let stdout = child.stdout.take().expect("piped stdout");
    let stderr = child.stderr.take().expect("piped stderr");
    let stdin = child.stdin.take();
    let (tx, rx) = mpsc::channel(1024);
    tokio::spawn(read_events(stdout, tx));
    let events = tokio::spawn(coalesce(rx, sink, UI_INTERVAL));
    tokio::spawn(forward_lines(stderr, |line| {
        tracing::info!(target: "core", "{line}");
    }));

    let (exit_tx, exit) = watch::channel(None);
    let (kill, kill_rx) = oneshot::channel();
    let guard = platform.keep_awake();
    tokio::spawn(supervise(child, kill_rx, exit_tx, guard));
    Ok(RunningJob {
        stdin,
        group,
        exit,
        kill: Some(kill),
        events: Some(events),
    })
}

/// Owns the child until it exits; the keep-awake guard lives exactly as long.
async fn supervise(
    mut child: Child,
    kill: oneshot::Receiver<()>,
    exit: watch::Sender<Option<Exited>>,
    guard: crate::platform::Guard,
) {
    let status = tokio::select! {
        status = child.wait() => status,
        _ = kill => {
            let _ = child.start_kill();
            child.wait().await
        }
    };
    drop(guard);
    let code = status.ok().and_then(|s| s.code());
    tracing::info!(?code, "core exited");
    let _ = exit.send(Some(Exited { code }));
}

impl RunningJob {
    /// Wait until the core has exited and the sink has its last events; returns the exit code
    /// (`None` if killed by a signal).
    pub async fn wait(&mut self) -> Option<i32> {
        let code = self.exited().await;
        self.drain().await;
        code
    }

    async fn exited(&mut self) -> Option<i32> {
        match self.exit.wait_for(Option::is_some).await {
            Ok(exited) => exited.and_then(|e| e.code),
            Err(_) => None,
        }
    }

    async fn drain(&mut self) {
        if let Some(events) = self.events.take()
            && tokio::time::timeout(DRAIN, events).await.is_err()
        {
            tracing::warn!("core output still open {DRAIN:?} after exit");
        }
    }

    /// Ask the core to stop (`cancel` on stdin); terminate the process tree after `grace`.
    /// Leftover grandchildren are terminated in any case.
    pub async fn stop(&mut self, grace: Duration) -> Option<i32> {
        if let Some(mut stdin) = self.stdin.take() {
            let _ = stdin.write_all(b"cancel\n").await;
            let _ = stdin.flush().await;
        }
        let code = if let Ok(code) = tokio::time::timeout(grace, self.exited()).await {
            code
        } else {
            tracing::warn!("core did not stop within {grace:?}, terminating");
            self.terminate();
            self.exited().await
        };
        // Grandchildren first: they may hold the output open.
        let _ = self.group.terminate();
        self.drain().await;
        code
    }

    /// Terminate the process tree immediately.
    pub fn terminate(&mut self) {
        if let Err(e) = self.group.terminate() {
            tracing::warn!("terminating the process group failed: {e}");
        }
        if let Some(kill) = self.kill.take() {
            let _ = kill.send(());
        }
    }
}

async fn read_events(mut stdout: tokio::process::ChildStdout, tx: mpsc::Sender<Envelope>) {
    let mut decoder = LineDecoder::new();
    let mut buf = vec![0u8; 16 * 1024];
    loop {
        let n = match stdout.read(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        for result in decoder.push(&buf[..n]) {
            if !forward(result, &tx).await {
                return;
            }
        }
    }
    if let Some(result) = decoder.finish() {
        forward(result, &tx).await;
    }
}

async fn forward(
    result: Result<Envelope, crate::protocol::DecodeError>,
    tx: &mpsc::Sender<Envelope>,
) -> bool {
    match result {
        Ok(event) => tx.send(event).await.is_ok(),
        Err(e) => {
            tracing::warn!("ignoring core output line: {e}");
            true
        }
    }
}

/// Every line of `output` until it ends. Programs the core starts may write in the system's
/// encoding, so a line that is not UTF-8 must not end the log.
async fn forward_lines(output: impl tokio::io::AsyncRead + Unpin, log: impl Fn(&str)) {
    let mut output = BufReader::new(output);
    let mut line = Vec::new();
    while output
        .read_until(b'\n', &mut line)
        .await
        .is_ok_and(|n| n > 0)
    {
        log(String::from_utf8_lossy(&line).trim_end_matches(['\r', '\n']));
        line.clear();
    }
}

/// Batch events for the UI: everything except progress passes in order; progress is reduced to
/// the latest value per VOD and stage. At most one batch per `interval`, plus a final one.
pub async fn coalesce(mut rx: mpsc::Receiver<Envelope>, mut sink: Sink, interval: Duration) {
    let mut pending: Vec<Envelope> = Vec::new();
    let mut tick = tokio::time::interval_at(tokio::time::Instant::now() + interval, interval);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            event = rx.recv() => match event {
                Some(event) => push(&mut pending, event),
                None => break,
            },
            _ = tick.tick() => {
                if !pending.is_empty() {
                    sink(std::mem::take(&mut pending));
                }
            }
        }
    }
    if !pending.is_empty() {
        sink(pending);
    }
}

fn push(pending: &mut Vec<Envelope>, event: Envelope) {
    if let Event::Progress { stage, .. } = &event.event {
        // Replace an older progress of the same stage, but never move it past another event.
        for older in pending.iter_mut().rev() {
            match &older.event {
                Event::Progress { stage: s, .. } if s == stage && older.vod == event.vod => {
                    *older = event;
                    return;
                }
                Event::Progress { .. } => {}
                _ => break,
            }
        }
    }
    pending.push(event);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{StageName, StageState};
    use std::sync::Mutex;

    fn env(event: Event) -> Envelope {
        Envelope {
            v: 1,
            ts: "2026-12-09T14:00:00Z".into(),
            vod: Some("1".into()),
            clip: None,
            event,
        }
    }

    fn progress(stage: StageName, pct: f64) -> Envelope {
        env(Event::Progress {
            stage,
            pct,
            eta_s: None,
            speed: None,
            unit: None,
        })
    }

    fn stage(name: StageName, state: StageState) -> Envelope {
        env(Event::Stage { name, state })
    }

    fn collecting() -> (Sink, Arc<Mutex<Vec<Vec<Envelope>>>>) {
        let batches = Arc::new(Mutex::new(Vec::new()));
        let sink_batches = Arc::clone(&batches);
        (
            Box::new(move |batch| sink_batches.lock().unwrap().push(batch)),
            batches,
        )
    }

    #[tokio::test]
    async fn a_log_line_in_another_encoding_does_not_end_the_log() {
        let output: &[u8] = b"one\r\nJ\xfcrgen\n\nlast";
        let lines = Mutex::new(Vec::new());
        forward_lines(output, |l| lines.lock().unwrap().push(l.to_owned())).await;
        assert_eq!(*lines.lock().unwrap(), ["one", "J\u{fffd}rgen", "", "last"]);
    }

    #[tokio::test(start_paused = true)]
    async fn thousand_progress_events_per_second_become_ten_batches() {
        let (tx, rx) = mpsc::channel(4096);
        let (sink, batches) = collecting();
        let started = tokio::time::Instant::now();
        let consumer = tokio::spawn(coalesce(rx, sink, UI_INTERVAL));
        tx.send(stage(StageName::Render, StageState::Start))
            .await
            .unwrap();
        for i in 0..1000 {
            tx.send(progress(StageName::Render, f64::from(i) / 10.0))
                .await
                .unwrap();
            if i % 250 == 0 {
                tx.send(env(Event::ClipDone {
                    index: i / 250 + 1,
                    title: String::new(),
                    hook: String::new(),
                    caption: String::new(),
                    start: 0.0,
                    end: 1.0,
                    files: vec!["x.mp4".into()],
                }))
                .await
                .unwrap();
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        tx.send(env(Event::Error {
            code: "x".into(),
            msg: String::new(),
            retryable: false,
        }))
        .await
        .unwrap();
        tx.send(stage(StageName::Render, StageState::End))
            .await
            .unwrap();
        drop(tx);
        consumer.await.unwrap();

        let elapsed = started.elapsed().as_secs_f64();
        let batches = batches.lock().unwrap();
        // One batch per 100 ms of producing, plus the final flush when the stream ends.
        let allowed = (elapsed * 10.0).floor() + 1.0;
        assert!(elapsed >= 1.0, "producer ran {elapsed} s");
        let count = f64::from(u32::try_from(batches.len()).unwrap());
        assert!(count <= allowed, "{count} batches in {elapsed:.3} s");
        let all: Vec<&Envelope> = batches.iter().flatten().collect();
        let important: Vec<&Event> = all
            .iter()
            .map(|e| &e.event)
            .filter(|e| !matches!(e, Event::Progress { .. }))
            .collect();
        assert_eq!(important.len(), 7); // start, 4 clips, error, end
        assert!(matches!(
            important[0],
            Event::Stage {
                state: StageState::Start,
                ..
            }
        ));
        assert!(matches!(
            important[6],
            Event::Stage {
                state: StageState::End,
                ..
            }
        ));
        let last_progress = all.iter().rev().find_map(|e| match e.event {
            Event::Progress { pct, .. } => Some(pct),
            _ => None,
        });
        assert_eq!(last_progress, Some(99.9));
    }

    #[test]
    fn progress_is_replaced_only_within_its_stage_and_vod() {
        let mut pending = Vec::new();
        push(&mut pending, progress(StageName::Download, 1.0));
        push(&mut pending, progress(StageName::Render, 1.0));
        push(&mut pending, progress(StageName::Download, 2.0));
        assert_eq!(pending.len(), 2);
        push(&mut pending, stage(StageName::Download, StageState::End));
        push(&mut pending, progress(StageName::Download, 3.0)); // after a stage event: no reordering
        assert_eq!(pending.len(), 4);
        let mut other_vod = progress(StageName::Download, 4.0);
        other_vod.vod = Some("2".into());
        push(&mut pending, other_vod);
        assert_eq!(pending.len(), 5);
    }

    #[cfg(windows)]
    mod process {
        use super::*;
        use crate::platform::{self, Guard};
        use std::sync::atomic::{AtomicUsize, Ordering};

        /// Fake core: starts a long-running grandchild, reports its PID as a log event, then
        /// waits for `cancel` (exit 130) or sleeps forever if `ignore_cancel`.
        fn fake_core(ignore_cancel: bool) -> CoreCommand {
            let wait = if ignore_cancel {
                "Start-Sleep -Seconds 120"
            } else {
                "$l = [Console]::In.ReadLine(); if ($l -eq 'cancel') { exit 130 }"
            };
            let script = format!(
                "$p = Start-Process -FilePath ping -ArgumentList '-n','120','127.0.0.1' -PassThru -WindowStyle Hidden; \
                 [Console]::Out.WriteLine('{{\"v\":1,\"type\":\"log\",\"ts\":\"2026-12-09T14:00:00Z\",\"level\":\"info\",\"msg\":\"' + $p.Id + '\"}}'); \
                 [Console]::Out.Flush(); {wait}"
            );
            CoreCommand {
                program: "powershell.exe".into(),
                args: ["-NoProfile", "-NonInteractive", "-Command", &script]
                    .map(OsString::from)
                    .to_vec(),
                ..CoreCommand::default()
            }
        }

        fn alive(pid: u32) -> bool {
            let out = std::process::Command::new("tasklist")
                .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
                .output()
                .expect("tasklist");
            String::from_utf8_lossy(&out.stdout).contains(&format!("\"{pid}\""))
        }

        async fn grandchild_pid(batches: &Arc<Mutex<Vec<Vec<Envelope>>>>) -> u32 {
            // Usually a second or two, but on a busy CI runner 20 s were not enough
            for _ in 0..600 {
                let found = batches
                    .lock()
                    .unwrap()
                    .iter()
                    .flatten()
                    .find_map(|e| match &e.event {
                        Event::Log { msg, .. } => msg.parse().ok(),
                        _ => None,
                    });
                if let Some(pid) = found {
                    return pid;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            panic!(
                "fake core did not report its grandchild, only {:?}",
                batches.lock().unwrap()
            );
        }

        async fn eventually_dead(pid: u32) -> bool {
            for _ in 0..50 {
                if !alive(pid) {
                    return true;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            false
        }

        /// Counts active keep-awake guards; otherwise the real Windows platform.
        struct Counting(Arc<AtomicUsize>);
        struct CountGuard(Arc<AtomicUsize>);
        impl Drop for CountGuard {
            fn drop(&mut self) {
                self.0.fetch_sub(1, Ordering::SeqCst);
            }
        }
        impl Platform for Counting {
            fn prepare(&self, cmd: &mut Command) {
                platform::current().prepare(cmd);
            }
            fn contain(&self, child: &Child) -> io::Result<Box<dyn ProcessGroup>> {
                platform::current().contain(child)
            }
            fn keep_awake(&self) -> Guard {
                self.0.fetch_add(1, Ordering::SeqCst);
                Box::new(CountGuard(Arc::clone(&self.0)))
            }
            fn has_nvidia_gpu(&self) -> bool {
                false
            }
            fn local_data_dir(&self) -> Option<std::path::PathBuf> {
                platform::current().local_data_dir()
            }
            fn config_dir(&self) -> Option<std::path::PathBuf> {
                platform::current().config_dir()
            }
            fn free_space(&self, path: &std::path::Path) -> Option<u64> {
                platform::current().free_space(path)
            }
            fn hide_console(&self, cmd: &mut Command) {
                platform::current().hide_console(cmd);
            }
            fn open_terminal(&self, program: &std::path::Path, args: &[&str]) -> io::Result<Child> {
                platform::current().open_terminal(program, args)
            }
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn graceful_stop_ends_core_and_grandchildren() {
            let awake = Arc::new(AtomicUsize::new(0));
            let platform: Arc<dyn Platform> = Arc::new(Counting(Arc::clone(&awake)));
            let (sink, batches) = collecting();
            let mut job = start(&fake_core(false), &platform, sink).expect("start");
            let pid = grandchild_pid(&batches).await;
            assert!(alive(pid));
            assert_eq!(awake.load(Ordering::SeqCst), 1, "keep-awake while running");
            assert_eq!(job.stop(STOP_GRACE).await, Some(130));
            assert!(eventually_dead(pid).await, "grandchild {pid} survived");
            tokio::time::sleep(Duration::from_millis(100)).await;
            assert_eq!(
                awake.load(Ordering::SeqCst),
                0,
                "keep-awake released after exit"
            );
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn wait_returns_after_the_last_event_reached_the_sink() {
            let script = "[Console]::Out.WriteLine('{\"v\":1,\"type\":\"done\",\"ts\":\"2026-12-09T14:00:00Z\",\"exit_code\":0,\"summary\":\"last\"}'); exit 0";
            let cmd = CoreCommand {
                program: "powershell.exe".into(),
                args: ["-NoProfile", "-NonInteractive", "-Command", script]
                    .map(OsString::from)
                    .to_vec(),
                ..CoreCommand::default()
            };
            let (sink, batches) = collecting();
            let mut job = start(&cmd, &platform::current(), sink).expect("start");
            assert_eq!(job.wait().await, Some(0));
            let seen = batches.lock().unwrap().concat();
            assert!(
                matches!(seen.last().map(|e| &e.event), Some(Event::Done { summary, .. }) if summary == "last"),
                "{seen:?}"
            );
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn stop_terminates_a_core_that_ignores_cancel() {
            let (sink, batches) = collecting();
            let mut job = start(&fake_core(true), &platform::current(), sink).expect("start");
            let pid = grandchild_pid(&batches).await;
            let code = job.stop(Duration::from_millis(500)).await;
            assert_ne!(code, Some(0));
            assert!(eventually_dead(pid).await, "grandchild {pid} survived");
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn dropping_the_job_kills_the_whole_tree() {
            let (sink, batches) = collecting();
            let job = start(&fake_core(true), &platform::current(), sink).expect("start");
            let pid = grandchild_pid(&batches).await;
            drop(job);
            assert!(eventually_dead(pid).await, "grandchild {pid} survived");
        }

        #[test]
        fn real_keep_awake_guard_can_be_taken_and_released() {
            let guard = platform::current().keep_awake();
            drop(guard);
        }
    }
}
