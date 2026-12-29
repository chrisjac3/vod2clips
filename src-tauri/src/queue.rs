//! The job queue (#23): one core run per VOD, one at a time, oldest VOD first.
//!
//! [`Queue`] is a plain state machine. Every transition returns the VOD status changes as
//! [`Change`]s, which [`apply`] writes to the state database. A VOD goes
//! `open → queued → running → done | error`; with the review before rendering (#33) a run that
//! only selects ends in `review`, and the render run later goes `review → queued → running →
//! done`. Stopping puts it back to `open`; the core keeps
//! finished steps, so the VOD is resumed next time. When Claude is unavailable the queue pauses,
//! like the original pipeline: the VOD is kept and no further VOD is started.
//!
//! A Twitch clip (#136) is a job too: its id is `clip:<slug>` (see [`Job::twitch_clip`]) and its
//! status changes go to the `twitch_clips` table. It has no selection and no review.
//!
//! A finished video that only gets subtitles (#230) is a job with the id `file:<id>` (see
//! [`Job::own_video`]), or that the AI makes one clip from (#473, [`Job::own_cut`]). It has no row
//! of its own; only its clip is saved.

use std::collections::VecDeque;
use std::path::PathBuf;

use serde::Serialize;

use sha2::{Digest, Sha256};

use crate::db::{self, Db, OWN_VIDEO_PREFIX, TWITCH_CLIP_PREFIX, VodStatus, twitch_clip_slug};
use crate::protocol::{Envelope, Event};

/// Exit code of a core run that was cancelled (`EXIT_CANCELLED` in `main.py`).
pub const EXIT_CANCELLED: i32 = 130;
/// The core's error code when Claude cannot be reached.
const CLAUDE_UNAVAILABLE: &str = "claude_unavailable";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Job {
    pub vod_id: String,
    /// Ask Claude for a new selection instead of reusing the last one (`--reselect`).
    pub reselect: bool,
    /// Stop after the selection so the clips can be reviewed (`--select-only`).
    pub select_only: bool,
    /// Render only these clips, 1-based (`--clips`); empty renders all.
    pub clips: Vec<u32>,
    /// The AI edits `clips`, or the Twitch clip, as an extra version (`--ai-cut`, ADR 0013). With
    /// a `source_file`: the AI makes one clip from that video (`--cut-file`, #473).
    pub ai_cut: bool,
    /// Changes the last AI edit instead of making a new one (#474).
    #[serde(skip)]
    pub ai_change: Option<AiChange>,
    /// What the user wants from the clip of an own video (`--ai-prompt`, #513); the last counts most.
    #[serde(skip)]
    pub ai_prompts: Vec<String>,
    /// A Twitch clip's title, used as its hook and caption (`--title`).
    pub title: Option<String>,
    /// The user's own video that gets subtitles (`--subtitle-file`, #230) or is cut by the AI.
    pub source_file: Option<PathBuf>,
}

/// How to change the last AI edit of a clip (#474).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AiChange {
    /// The AI changes its plan after this wish (`--ai-wish`).
    Wish(String),
    /// The plan the user edited is rendered without the AI (`--ai-plan`).
    Plan(serde_json::Value),
}

impl Job {
    /// Process `vod_id` completely, reusing an existing selection.
    #[must_use]
    pub fn new(vod_id: impl Into<String>) -> Self {
        Self {
            vod_id: vod_id.into(),
            ..Self::default()
        }
    }

    /// Render the Twitch clip `slug` (`--twitch-clip`).
    #[must_use]
    pub fn twitch_clip(slug: &str, title: Option<String>) -> Self {
        Self {
            title,
            ..Self::new(format!("{TWITCH_CLIP_PREFIX}{slug}"))
        }
    }

    /// Add subtitles to the finished video `file` (#230). The id comes from the path, so the
    /// same file is one job and one clip in the gallery.
    #[must_use]
    pub fn own_video(file: PathBuf) -> Self {
        let hash = Sha256::digest(file.to_string_lossy().as_bytes());
        Self {
            source_file: Some(file),
            ..Self::new(format!(
                "{OWN_VIDEO_PREFIX}{}",
                &crate::runtime::hex(&hash)[..16]
            ))
        }
    }

    /// Let the AI make one vertical clip from the user's video `file` (#473). Its id differs from
    /// [`Job::own_video`], so the subtitled video and the clip are both kept.
    #[must_use]
    pub fn own_cut(file: PathBuf) -> Self {
        let hash = Sha256::digest(format!("cut:{}", file.to_string_lossy()).as_bytes());
        Self {
            ai_cut: true,
            source_file: Some(file),
            ..Self::new(format!(
                "{OWN_VIDEO_PREFIX}{}",
                &crate::runtime::hex(&hash)[..16]
            ))
        }
    }

    /// The core's `--file-id` if this job is about the user's own video.
    #[must_use]
    pub fn own_video_id(&self) -> Option<&str> {
        self.vod_id.strip_prefix(OWN_VIDEO_PREFIX)
    }

    /// The slug if this job renders a Twitch clip.
    #[must_use]
    pub fn twitch_clip_slug(&self) -> Option<&str> {
        twitch_clip_slug(&self.vod_id)
    }

    /// Renders only some clips of a VOD again.
    fn partial(&self) -> bool {
        !self.ai_cut && !self.clips.is_empty()
    }

    /// Fold a second request for the same VOD into this waiting one: the larger job wins.
    fn merge(&mut self, other: Job) {
        self.reselect |= other.reselect;
        self.select_only &= other.select_only;
        // The same video added again: what was asked for last counts
        self.ai_prompts = other.ai_prompts;
        if other.title.is_some() {
            self.title = other.title;
        }
        if self.clips.is_empty() || other.clips.is_empty() {
            self.clips.clear();
        } else {
            self.clips.extend(other.clips);
            self.clips.sort_unstable();
            self.clips.dedup();
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum QueueState {
    Idle,
    Running {
        vod_id: String,
        /// The run stops after choosing the clips (`--select-only`); the UI shows fewer steps.
        select_only: bool,
    },
    /// Stop was requested; the core is finishing its current step.
    Stopping {
        vod_id: String,
        select_only: bool,
    },
    /// Claude was unavailable; nothing starts until [`Queue::resume`].
    Paused {
        reason: String,
    },
}

/// How a core run for one VOD ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Done {
        out_dir: Option<String>,
    },
    /// The selection is saved and waits for the review (`--select-only`).
    SelectionReady,
    Failed {
        message: String,
    },
    ClaudeUnavailable {
        message: String,
    },
    Cancelled,
}

/// A VOD status to write; `out_dir` is kept when `None`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Change {
    pub vod_id: String,
    pub status: VodStatus,
    pub error: Option<String>,
    pub out_dir: Option<String>,
    /// Of an AI edit: the VOD keeps its status, since its clips are rendered already. An `open` or
    /// `error` would have the automatic check render all of them again.
    pub ai_cut: bool,
    /// Of a render of single clips: the VOD keeps its status for the same reason, but its error is
    /// saved.
    pub partial: bool,
}

impl Change {
    fn of_job(job: &Job, status: VodStatus) -> Self {
        Self {
            ai_cut: job.ai_cut,
            partial: job.partial(),
            ..Self::to(&job.vod_id, status)
        }
    }

    fn to(vod_id: &str, status: VodStatus) -> Self {
        Self {
            vod_id: vod_id.to_owned(),
            status,
            error: None,
            out_dir: None,
            ai_cut: false,
            partial: false,
        }
    }

    fn failed(vod_id: &str, message: String) -> Self {
        Self {
            error: Some(message),
            ..Self::to(vod_id, VodStatus::Error)
        }
    }
}

#[derive(Debug)]
pub struct Queue {
    pending: VecDeque<Job>,
    state: QueueState,
    /// The job of [`QueueState::Running`] and [`QueueState::Stopping`].
    current: Option<Job>,
}

impl Default for Queue {
    fn default() -> Self {
        Self {
            pending: VecDeque::new(),
            state: QueueState::Idle,
            current: None,
        }
    }
}

impl Queue {
    #[must_use]
    pub fn state(&self) -> &QueueState {
        &self.state
    }

    #[must_use]
    pub fn pending(&self) -> &VecDeque<Job> {
        &self.pending
    }

    /// The job being processed, also while it stops.
    #[must_use]
    pub fn current(&self) -> Option<&Job> {
        self.current.as_ref()
    }

    fn running(&self) -> Option<&str> {
        match &self.state {
            QueueState::Running { vod_id, .. } | QueueState::Stopping { vod_id, .. } => {
                Some(vod_id)
            }
            _ => None,
        }
    }

    /// Add a VOD at the end. A VOD that is already waiting keeps its place and its job grows to
    /// cover both requests (see [`Job::merge`]). An AI edit is a job of its own next to a render of
    /// the same VOD.
    ///
    /// While a VOD is processed as a whole, a second request for the whole VOD is ignored. Anything
    /// else waits: the running job may not cover it, or may have read a clip before its last edit.
    /// Returns `None` if no status changed.
    pub fn enqueue(&mut self, job: Job) -> Option<Change> {
        let current = self.current.as_ref().filter(|c| c.vod_id == job.vod_id);
        let running = current.is_some();
        let whole = |j: &Job| !j.ai_cut && !j.partial();
        if current.is_some_and(whole) && whole(&job) && job.twitch_clip_slug().is_none() {
            return None;
        }
        // A change is about one clip and its own wish: it never becomes part of another job
        let same = |j: &&mut Job| {
            j.vod_id == job.vod_id
                && j.ai_cut == job.ai_cut
                && j.ai_change.is_none()
                && job.ai_change.is_none()
        };
        if let Some(waiting) = self.pending.iter_mut().find(same) {
            waiting.merge(job);
            return None;
        }
        let change = Change::of_job(&job, VodStatus::Queued);
        self.pending.push_back(job);
        (!running).then_some(change)
    }

    /// Take the next job if the queue is idle.
    pub fn start_next(&mut self) -> Option<(Job, Change)> {
        if self.state != QueueState::Idle {
            return None;
        }
        let job = self.pending.pop_front()?;
        self.state = QueueState::Running {
            vod_id: job.vod_id.clone(),
            select_only: job.select_only,
        };
        self.current = Some(job.clone());
        let change = Change::of_job(&job, VodStatus::Running);
        Some((job, change))
    }

    /// Stop: waiting VODs go back to `open`; the running one is told to stop (the caller cancels
    /// the core) and also ends up `open` once its [`Outcome::Cancelled`] arrives.
    pub fn stop(&mut self) -> Vec<Change> {
        if let QueueState::Running {
            vod_id,
            select_only,
        } = &self.state
        {
            self.state = QueueState::Stopping {
                vod_id: vod_id.clone(),
                select_only: *select_only,
            };
        }
        self.drain_to_open()
    }

    /// Leave the paused state; waiting VODs can start again.
    pub fn resume(&mut self) {
        if matches!(self.state, QueueState::Paused { .. }) {
            self.state = QueueState::Idle;
        }
    }

    /// The core run of the running VOD ended.
    pub fn finish(&mut self, outcome: Outcome) -> Vec<Change> {
        let Some(vod_id) = self.running().map(str::to_owned) else {
            tracing::warn!(?outcome, "queue: outcome without a running VOD");
            return Vec::new();
        };
        let stopping = matches!(self.state, QueueState::Stopping { .. });
        self.state = QueueState::Idle;
        let ran = self.current.take();
        let mut changes = self.changes_after(&vod_id, outcome, stopping);
        // The first one is about the job that ran
        if let (Some(own), Some(ran)) = (changes.first_mut(), ran) {
            own.ai_cut = ran.ai_cut;
            own.partial = ran.partial();
        }
        changes
    }

    fn changes_after(&mut self, vod_id: &str, outcome: Outcome, stopping: bool) -> Vec<Change> {
        match outcome {
            Outcome::Done { out_dir } => vec![Change {
                out_dir,
                ..Change::to(vod_id, VodStatus::Done)
            }],
            Outcome::SelectionReady => vec![Change::to(vod_id, VodStatus::Review)],
            // A failure while stopping is most likely the stop itself.
            Outcome::Cancelled | Outcome::Failed { .. } if stopping => {
                vec![Change::to(vod_id, VodStatus::Open)]
            }
            Outcome::Cancelled => {
                // Cancelled without a stop request (e.g. the core was killed): stop the queue too.
                let mut changes = vec![Change::to(vod_id, VodStatus::Open)];
                changes.extend(self.drain_to_open());
                changes
            }
            Outcome::Failed { message } => vec![Change::failed(vod_id, message)],
            Outcome::ClaudeUnavailable { message } => {
                self.state = QueueState::Paused {
                    reason: message.clone(),
                };
                let mut changes = vec![Change::failed(vod_id, message)];
                changes.extend(self.drain_to_open());
                changes
            }
        }
    }

    fn drain_to_open(&mut self) -> Vec<Change> {
        self.pending
            .drain(..)
            .map(|job| Change::of_job(&job, VodStatus::Open))
            .collect()
    }
}

/// Write the changes to the database: VODs to `vods`, Twitch clips to `twitch_clips`.
///
/// # Errors
/// SQLite errors.
pub fn apply(db: &Db, changes: &[Change], now: i64) -> db::Result<()> {
    for c in changes {
        if c.vod_id.starts_with(OWN_VIDEO_PREFIX) {
            continue; // no status of its own
        }
        if c.ai_cut {
            continue;
        }
        let (error, out_dir) = (c.error.as_deref(), c.out_dir.as_deref());
        let known = match twitch_clip_slug(&c.vod_id) {
            Some(slug) => db.set_twitch_clip_status(slug, c.status, error, out_dir, now)?,
            None if c.partial => db.set_vod_error(&c.vod_id, error, out_dir, now)?,
            None => db.set_vod_status(&c.vod_id, c.status, error, out_dir, now)?,
        };
        if !known {
            tracing::warn!(vod = %c.vod_id, "queue: VOD or Twitch clip is not in the database");
        }
    }
    Ok(())
}

/// Follows the events of one core run and turns them into its [`Outcome`].
#[derive(Debug, Default)]
pub struct OutcomeTracker {
    out_dir: Option<String>,
    done: bool,
    selection_ready: bool,
    error: Option<(String, String)>,
}

impl OutcomeTracker {
    pub fn observe(&mut self, envelope: &Envelope) {
        match &envelope.event {
            Event::VodDone { out_dir, .. } => {
                self.done = true;
                self.out_dir = Some(out_dir.clone());
            }
            Event::SelectionReady { .. } => self.selection_ready = true,
            Event::Error { code, msg, .. } => {
                // The first error explains the run best; later ones are often consequences.
                if self.error.is_none() {
                    self.error = Some((code.clone(), msg.clone()));
                }
            }
            _ => {}
        }
    }

    /// The outcome once the core exited with `exit_code` (`None`: killed).
    #[must_use]
    pub fn finish(self, exit_code: Option<i32>) -> Outcome {
        if exit_code == Some(EXIT_CANCELLED) {
            return Outcome::Cancelled;
        }
        match self.error {
            Some((code, message)) if code == CLAUDE_UNAVAILABLE => {
                Outcome::ClaudeUnavailable { message }
            }
            Some((code, message)) => Outcome::Failed {
                message: format!("{code}: {message}"),
            },
            None if self.done && exit_code == Some(0) => Outcome::Done {
                out_dir: self.out_dir,
            },
            None if self.selection_ready && exit_code == Some(0) => Outcome::SelectionReady,
            None => Outcome::Failed {
                message: match exit_code {
                    Some(0) => "the core finished without processing the VOD".to_owned(),
                    Some(code) => format!("the core exited with code {code}"),
                    None => "the core was terminated".to_owned(),
                },
            },
        }
    }
}

#[cfg(test)]
mod tests;
