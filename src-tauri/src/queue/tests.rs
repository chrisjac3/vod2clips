use super::*;

fn job(id: &str) -> Job {
    Job::new(id)
}

fn statuses(changes: &[Change]) -> Vec<(&str, VodStatus)> {
    changes
        .iter()
        .map(|c| (c.vod_id.as_str(), c.status))
        .collect()
}

fn queue_of(ids: &[&str]) -> Queue {
    let mut q = Queue::default();
    for id in ids {
        assert!(q.enqueue(job(id)).is_some());
    }
    q
}

#[test]
fn vods_run_one_at_a_time_in_order() {
    let mut q = queue_of(&["1", "2"]);
    let (first, change) = q.start_next().unwrap();
    assert_eq!(first.vod_id, "1");
    assert_eq!(statuses(&[change]), [("1", VodStatus::Running)]);
    assert!(q.start_next().is_none(), "only one core run at a time");

    let done = q.finish(Outcome::Done {
        out_dir: Some("D:/out/1".into()),
    });
    assert_eq!(statuses(&done), [("1", VodStatus::Done)]);
    assert_eq!(done[0].out_dir.as_deref(), Some("D:/out/1"));
    assert_eq!(q.start_next().unwrap().0.vod_id, "2");
}

#[test]
fn enqueue_marks_queued_and_ignores_duplicates() {
    let mut q = Queue::default();
    assert_eq!(
        statuses(&[q.enqueue(job("1")).unwrap()]),
        [("1", VodStatus::Queued)]
    );
    assert!(q.enqueue(job("1")).is_none());
    assert!(
        q.enqueue(Job {
            reselect: true,
            ..job("1")
        })
        .is_none()
    );
    assert!(q.pending()[0].reselect, "a later reselect request sticks");

    q.start_next().unwrap();
    assert!(
        q.enqueue(job("1")).is_none(),
        "the running VOD is not queued again"
    );
}

#[test]
fn an_ai_edit_waits_next_to_a_render_of_the_same_vod() {
    let job = |clip: u32, ai_cut| Job {
        clips: vec![clip],
        ai_cut,
        ..Job::new("1")
    };
    let mut q = Queue::default();
    q.enqueue(job(1, false));
    q.enqueue(job(2, true));
    q.enqueue(job(3, true));
    let waiting: Vec<_> = q.pending().iter().map(|j| (j.ai_cut, &j.clips)).collect();
    assert_eq!(waiting, [(false, &vec![1]), (true, &vec![2, 3])]);
    q.start_next().unwrap();
    q.start_next();
    assert_eq!(
        q.enqueue(job(4, true)),
        None,
        "the running VOD keeps its status"
    );
    assert_eq!(q.pending()[0].clips, [2, 3, 4]);
}

#[test]
fn a_clip_sent_while_its_vod_is_processed_waits_for_its_turn() {
    let clip = |n: u32| Job {
        clips: vec![n],
        ..Job::new("1")
    };
    let edit = Job {
        ai_cut: true,
        ..clip(1)
    };
    for running in [clip(1), edit, Job::new("1")] {
        let mut q = Queue::default();
        q.enqueue(running);
        q.start_next().unwrap();
        // Also the clip that renders: it may have been edited again since
        for n in [2, 1] {
            assert_eq!(q.enqueue(clip(n)), None, "the VOD is running already");
        }
        q.finish(Outcome::Done { out_dir: None });
        assert_eq!(q.start_next().unwrap().0.clips, [1, 2]);
    }

    // The whole VOD again: only if the running job does not do that already
    let mut q = Queue::default();
    q.enqueue(clip(1));
    q.start_next().unwrap();
    q.enqueue(Job::new("1"));
    assert_eq!(q.pending().len(), 1);
    q.finish(Outcome::Done { out_dir: None });
    q.start_next().unwrap();
    q.enqueue(Job::new("1"));
    assert_eq!(q.pending().len(), 0);

    // A Twitch clip is one clip, edited and rendered again like those of a VOD
    let mut q = Queue::default();
    q.enqueue(Job::twitch_clip("Ab", None));
    q.start_next().unwrap();
    q.enqueue(Job::twitch_clip("Ab", None));
    assert_eq!(q.pending().len(), 1);
}

#[test]
fn an_ai_edit_never_changes_the_status_of_its_vod() {
    let db = Db::open_in_memory().unwrap();
    db.upsert_vod("1", "examplechannel", "t", None, None, 0)
        .unwrap();
    db.set_vod_status("1", VodStatus::Done, None, None, 0)
        .unwrap();
    let edit = || Job {
        clips: vec![1],
        ai_cut: true,
        ..Job::new("1")
    };
    let failed = Outcome::Failed {
        message: "usage limit".into(),
    };
    for outcome in [failed, Outcome::Cancelled, Outcome::Done { out_dir: None }] {
        let mut q = Queue::default();
        let mut changes = vec![q.enqueue(edit()).unwrap(), q.start_next().unwrap().1];
        q.enqueue(edit());
        changes.extend(q.finish(outcome));
        changes.extend(q.stop());
        assert!(changes.iter().all(|c| c.ai_cut), "{changes:?}");
        apply(&db, &changes, 1).unwrap();
        assert_eq!(db.vod("1").unwrap().unwrap().status, VodStatus::Done);
    }
    // The next job of the queue is a normal one again
    let mut q = Queue::default();
    q.enqueue(edit());
    q.enqueue(Job::new("2"));
    q.start_next();
    q.finish(Outcome::Done { out_dir: None });
    q.start_next();
    assert!(!q.finish(Outcome::Done { out_dir: None })[0].ai_cut);
}

#[test]
fn rendering_single_clips_keeps_the_status_of_the_vod_but_reports_a_failure() {
    let db = Db::open_in_memory().unwrap();
    db.upsert_vod("1", "examplechannel", "t", None, None, 0)
        .unwrap();
    db.set_vod_status("1", VodStatus::Done, None, Some("C:/out/1"), 0)
        .unwrap();
    let again = || Job {
        clips: vec![2],
        ..Job::new("1")
    };
    let run = |outcome: Option<Outcome>| {
        let mut q = Queue::default();
        let mut changes = vec![q.enqueue(again()).unwrap()];
        if let Some(outcome) = outcome {
            changes.push(q.start_next().unwrap().1);
            changes.extend(q.finish(outcome));
        } else {
            changes.extend(q.stop()); // while it waits
        }
        assert!(changes.iter().all(|c| c.partial), "{changes:?}");
        apply(&db, &changes, 1).unwrap();
        // Also after a crash, when nothing puts the status back
        db.reset_unfinished(2).unwrap();
        db.vod("1").unwrap().unwrap()
    };
    let failed = run(Some(Outcome::Failed {
        message: "disk full".into(),
    }));
    assert_eq!(failed.status, VodStatus::Done);
    assert_eq!(failed.error.as_deref(), Some("disk full"));
    let done = Outcome::Done { out_dir: None };
    for outcome in [None, Some(Outcome::Cancelled), Some(done)] {
        let vod = run(outcome);
        assert_eq!((vod.status, vod.error), (VodStatus::Done, None));
        assert_eq!(vod.out_dir.as_deref(), Some("C:/out/1"));
    }

    // Asked to process the whole VOD while single clips wait: an ordinary job again
    let mut q = Queue::default();
    q.enqueue(again());
    q.enqueue(Job::new("1"));
    assert!(!q.start_next().unwrap().1.partial);
    assert!(!q.finish(Outcome::Cancelled)[0].partial);
}

#[test]
fn a_failed_vod_does_not_stop_the_queue() {
    let mut q = queue_of(&["1", "2"]);
    q.start_next().unwrap();
    let changes = q.finish(Outcome::Failed {
        message: "vod_failed: boom".into(),
    });
    assert_eq!(statuses(&changes), [("1", VodStatus::Error)]);
    assert_eq!(changes[0].error.as_deref(), Some("vod_failed: boom"));
    assert_eq!(q.state(), &QueueState::Idle);
    assert_eq!(q.start_next().unwrap().0.vod_id, "2");
}

#[test]
fn stop_leaves_every_vod_resumable() {
    let mut q = queue_of(&["1", "2", "3"]);
    q.start_next().unwrap();
    let waiting = q.stop();
    assert_eq!(
        statuses(&waiting),
        [("2", VodStatus::Open), ("3", VodStatus::Open)]
    );
    assert_eq!(
        q.state(),
        &QueueState::Stopping {
            vod_id: "1".into(),
            select_only: false
        }
    );
    assert!(q.start_next().is_none());

    let running = q.finish(Outcome::Cancelled);
    assert_eq!(statuses(&running), [("1", VodStatus::Open)]);
    assert_eq!(running[0].error, None);
    assert_eq!(q.state(), &QueueState::Idle);
    assert_eq!(q.pending().len(), 0);
}

#[test]
fn a_failure_while_stopping_counts_as_stopped() {
    let mut q = queue_of(&["1"]);
    q.start_next().unwrap();
    q.stop();
    let changes = q.finish(Outcome::Failed {
        message: "the core was terminated".into(),
    });
    assert_eq!(statuses(&changes), [("1", VodStatus::Open)]);
}

#[test]
fn an_unexpected_cancel_stops_the_queue() {
    let mut q = queue_of(&["1", "2"]);
    q.start_next().unwrap();
    let changes = q.finish(Outcome::Cancelled);
    assert_eq!(
        statuses(&changes),
        [("1", VodStatus::Open), ("2", VodStatus::Open)]
    );
    assert!(q.start_next().is_none());
}

#[test]
fn claude_unavailable_pauses_the_queue_and_keeps_the_vods() {
    let mut q = queue_of(&["1", "2"]);
    q.start_next().unwrap();
    let changes = q.finish(Outcome::ClaudeUnavailable {
        message: "rate limited".into(),
    });
    assert_eq!(
        statuses(&changes),
        [("1", VodStatus::Error), ("2", VodStatus::Open)]
    );
    assert_eq!(changes[0].error.as_deref(), Some("rate limited"));
    assert_eq!(
        q.state(),
        &QueueState::Paused {
            reason: "rate limited".into()
        }
    );

    // Nothing starts while paused, even when VODs are queued again.
    q.enqueue(job("1")).unwrap();
    assert!(q.start_next().is_none());
    q.resume();
    assert_eq!(q.start_next().unwrap().0.vod_id, "1");
}

#[test]
fn an_outcome_without_a_running_vod_changes_nothing() {
    let mut q = queue_of(&["1"]);
    assert_eq!(q.finish(Outcome::Cancelled), []);
    assert_eq!(q.pending().len(), 1);
}

fn envelope(event: Event) -> Envelope {
    Envelope {
        v: 1,
        ts: "2026-12-10T00:00:00Z".into(),
        vod: Some("1".into()),
        clip: None,
        event,
    }
}

fn error(code: &str, msg: &str) -> Envelope {
    envelope(Event::Error {
        code: code.into(),
        msg: msg.into(),
        retryable: true,
    })
}

fn outcome(events: &[Envelope], exit_code: Option<i32>) -> Outcome {
    let mut tracker = OutcomeTracker::default();
    for e in events {
        tracker.observe(e);
    }
    tracker.finish(exit_code)
}

#[test]
fn outcomes_follow_the_core_events_and_exit_code() {
    let vod_done = envelope(Event::VodDone {
        clips: 3,
        out_dir: "D:/out/1".into(),
    });
    assert_eq!(
        outcome(std::slice::from_ref(&vod_done), Some(0)),
        Outcome::Done {
            out_dir: Some("D:/out/1".into())
        }
    );
    assert_eq!(
        outcome(&[vod_done], Some(EXIT_CANCELLED)),
        Outcome::Cancelled
    );
    assert_eq!(
        outcome(
            &[error("claude_unavailable", "limit"), error("x", "y")],
            Some(1)
        ),
        Outcome::ClaudeUnavailable {
            message: "limit".into()
        }
    );
    assert_eq!(
        outcome(&[error("vod_failed", "disk full")], Some(1)),
        Outcome::Failed {
            message: "vod_failed: disk full".into()
        }
    );
    assert_eq!(
        outcome(&[], Some(0)),
        Outcome::Failed {
            message: "the core finished without processing the VOD".into()
        }
    );
    assert_eq!(
        outcome(&[], Some(3)),
        Outcome::Failed {
            message: "the core exited with code 3".into()
        }
    );
    assert_eq!(
        outcome(&[], None),
        Outcome::Failed {
            message: "the core was terminated".into()
        }
    );
}

#[test]
fn changes_are_written_to_the_database() {
    let db = Db::open_in_memory().unwrap();
    for id in ["1", "2"] {
        db.upsert_vod(
            id,
            "examplechannel",
            id,
            Some(i64::from(id == "2")),
            None,
            0,
        )
        .unwrap();
    }
    let mut q = queue_of(&["1", "2"]);
    apply(&db, &[q.start_next().unwrap().1], 1).unwrap();
    assert_eq!(db.vod("1").unwrap().unwrap().status, VodStatus::Running);

    let changes = q.finish(Outcome::Done {
        out_dir: Some("D:/out/1".into()),
    });
    apply(&db, &changes, 2).unwrap();
    let vod = db.vod("1").unwrap().unwrap();
    assert_eq!(
        (vod.status, vod.out_dir.as_deref()),
        (VodStatus::Done, Some("D:/out/1"))
    );

    apply(&db, &[Change::failed("2", "boom".into())], 3).unwrap();
    // Unknown VODs are skipped, not an error.
    apply(&db, &[Change::to("404", VodStatus::Done)], 3).unwrap();
    let pending: Vec<_> = db
        .pending_vods("examplechannel")
        .unwrap()
        .into_iter()
        .map(|v| v.id)
        .collect();
    assert_eq!(pending, ["2"]);
}

#[test]
fn the_active_run_is_the_newest_unfinished_one() {
    let db = Db::open_in_memory().unwrap();
    assert_eq!(db.active_run().unwrap(), None);
    let first = db.start_run(1).unwrap();
    let second = db.start_run(2).unwrap();
    assert_eq!(db.active_run().unwrap(), Some(second));
    db.finish_run(second, 3, Some(0), "done").unwrap();
    assert_eq!(db.active_run().unwrap(), Some(first));
    db.start_run(5).unwrap();
    assert_eq!(db.close_unfinished_runs(6).unwrap(), 2);
    assert_eq!(db.active_run().unwrap(), None);
    assert_eq!(
        db.run(first).unwrap().unwrap().summary.as_deref(),
        Some("interrupted")
    );
}

#[test]
fn unfinished_vods_are_reset_after_a_restart() {
    let db = Db::open_in_memory().unwrap();
    for (id, status) in [
        ("1", VodStatus::Queued),
        ("2", VodStatus::Running),
        ("3", VodStatus::Done),
    ] {
        db.upsert_vod(id, "examplechannel", id, None, None, 0)
            .unwrap();
        db.set_vod_status(id, status, None, None, 0).unwrap();
    }
    assert_eq!(db.reset_unfinished(5).unwrap(), 2);
    let status = |id| db.vod(id).unwrap().unwrap().status;
    assert_eq!(
        [status("1"), status("2"), status("3")],
        [VodStatus::Open, VodStatus::Open, VodStatus::Done]
    );
}

#[test]
fn a_waiting_job_grows_to_cover_a_second_request() {
    let mut q = Queue::default();
    let clips = |c: &[u32]| Job {
        clips: c.to_vec(),
        ..job("1")
    };
    q.enqueue(clips(&[3, 1]));
    q.enqueue(clips(&[2, 3]));
    assert_eq!(q.pending()[0].clips, [1, 2, 3]);
    q.enqueue(job("1"));
    assert!(
        q.pending()[0].clips.is_empty(),
        "all clips cover single ones"
    );

    let mut q = Queue::default();
    let select = Job {
        select_only: true,
        ..job("1")
    };
    q.enqueue(select.clone());
    q.enqueue(select);
    assert!(q.pending()[0].select_only);
    q.enqueue(job("1"));
    assert!(
        !q.pending()[0].select_only,
        "a full run covers the selection"
    );
}

#[test]
fn a_select_only_run_ends_in_review() {
    let mut q = Queue::default();
    q.enqueue(Job {
        select_only: true,
        ..job("1")
    });
    q.start_next().unwrap();
    assert_eq!(
        *q.state(),
        QueueState::Running {
            vod_id: "1".into(),
            select_only: true
        },
        "the UI learns that this run ends after the selection"
    );
    let changes = q.finish(Outcome::SelectionReady);
    assert_eq!(statuses(&changes), [("1", VodStatus::Review)]);
    assert_eq!(*q.state(), QueueState::Idle);
}

#[test]
fn twitch_clip_jobs_write_to_the_twitch_clips_table() {
    let db = Db::open_in_memory().unwrap();
    let info = crate::db::TwitchClipInfo {
        slug: "Ab-1".into(),
        title: "Funny".into(),
        created_at: None,
        duration_s: None,
        views: 0,
        thumbnail: None,
    };
    db.upsert_twitch_clip("c", &info, 0).unwrap();
    db.upsert_vod("Ab-1", "c", "a VOD with the same id", None, None, 0)
        .unwrap();

    let job = Job::twitch_clip("Ab-1", Some("Funny".into()));
    assert_eq!(job.vod_id, "clip:Ab-1");
    assert_eq!(job.twitch_clip_slug(), Some("Ab-1"));
    assert_eq!(Job::new("1").twitch_clip_slug(), None);

    let mut q = Queue::default();
    let queued = q.enqueue(job).unwrap();
    apply(&db, &[queued], 1).unwrap();
    assert_eq!(
        db.twitch_clip("Ab-1").unwrap().unwrap().status,
        VodStatus::Queued
    );
    apply(&db, &[q.start_next().unwrap().1], 2).unwrap();
    let changes = q.finish(Outcome::Done {
        out_dir: Some("D:/out/2026-12-11_clip_Ab-1".into()),
    });
    apply(&db, &changes, 3).unwrap();
    let clip = db.twitch_clip("Ab-1").unwrap().unwrap();
    assert_eq!(
        (clip.status, clip.out_dir.as_deref()),
        (VodStatus::Done, Some("D:/out/2026-12-11_clip_Ab-1"))
    );
    assert_eq!(
        db.vod("Ab-1").unwrap().unwrap().status,
        VodStatus::Open,
        "the VOD table is not touched"
    );
}

#[test]
fn a_second_request_for_a_twitch_clip_keeps_one_job_with_the_newest_title() {
    let mut q = Queue::default();
    q.enqueue(Job::twitch_clip("Ab", Some("old".into())));
    assert!(q.enqueue(Job::twitch_clip("Ab", None)).is_none());
    assert_eq!(q.pending().len(), 1);
    assert_eq!(q.pending()[0].title.as_deref(), Some("old"));
    q.enqueue(Job::twitch_clip("Ab", Some("new".into())));
    assert_eq!(q.pending()[0].title.as_deref(), Some("new"));
}

#[test]
fn a_twitch_clip_run_is_done_after_its_vod_done_event() {
    let ev = |event: Event| Envelope {
        clip: Some("Ab".into()),
        vod: None,
        ..envelope(event)
    };
    let events = [
        ev(Event::ClipDone {
            index: 1,
            title: "t".into(),
            hook: String::new(),
            caption: String::new(),
            start: 0.0,
            end: 31.0,
            files: vec![],
        }),
        ev(Event::VodDone {
            clips: 1,
            out_dir: "D:/out/c".into(),
        }),
    ];
    assert_eq!(
        outcome(&events, Some(0)),
        Outcome::Done {
            out_dir: Some("D:/out/c".into())
        }
    );
}

#[test]
fn an_own_video_job_is_named_by_its_path_and_keeps_no_status() {
    let db = Db::open_in_memory().unwrap();
    let file = PathBuf::from("D:/Videos/my clip.mp4");
    let job = Job::own_video(file.clone());
    assert!(job.vod_id.starts_with("file:"), "{}", job.vod_id);
    assert_eq!(job.own_video_id().map(str::len), Some(16));
    assert_eq!(job.source_file.as_deref(), Some(file.as_path()));
    assert_eq!(
        Job::own_video(file).vod_id,
        job.vod_id,
        "same file, same job"
    );
    assert_ne!(
        Job::own_video("D:/Videos/other.mp4".into()).vod_id,
        job.vod_id
    );
    assert_eq!(Job::new("1").own_video_id(), None);

    let mut q = Queue::default();
    let queued = q.enqueue(job.clone()).unwrap();
    assert!(q.enqueue(job).is_none(), "the same file waits only once");
    apply(&db, &[queued], 1).unwrap();
    apply(&db, &[q.start_next().unwrap().1], 2).unwrap();
    apply(&db, &q.finish(Outcome::Done { out_dir: None }), 3).unwrap();
    assert!(db.vods("c").unwrap().is_empty(), "no VOD row is made");
}

#[test]
fn a_video_added_again_takes_the_last_prompt() {
    let job = |prompt: &str| Job {
        ai_prompts: vec![prompt.into()],
        ..Job::own_cut("D:/Videos/my clip.mp4".into())
    };
    let mut q = Queue::default();
    q.enqueue(job("a"));
    q.enqueue(job("b"));
    assert_eq!(q.pending(), &[job("b")]);
}

#[test]
fn a_changed_ai_edit_is_never_merged_with_another_job() {
    let job = |clip: u32, wish: Option<&str>| Job {
        clips: vec![clip],
        ai_cut: true,
        ai_change: wish.map(|w| AiChange::Wish(w.into())),
        ..Job::new("1")
    };
    let mut q = Queue::default();
    q.enqueue(job(1, None));
    q.enqueue(job(2, Some("a")));
    q.enqueue(job(2, Some("b")));
    q.enqueue(job(3, None));
    let clips: Vec<_> = q.pending().iter().map(|j| j.clips.clone()).collect();
    assert_eq!(clips, [vec![1, 3], vec![2], vec![2]]);
}
