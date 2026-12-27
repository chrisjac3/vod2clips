use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

use super::*;
use crate::platform::{self, Guard, ProcessGroup, ensure_not_legacy};

/// A scheduler in memory that refuses the original task like the real one.
#[derive(Default)]
struct FakeScheduler {
    tasks: Mutex<BTreeMap<String, (String, u8, u8)>>,
    autostart: Mutex<BTreeMap<String, String>>,
    outdated: bool,
}

impl FakeScheduler {
    fn with_legacy_task() -> Self {
        let fake = Self::default();
        fake.tasks
            .lock()
            .unwrap()
            .insert(LEGACY_TASK.into(), ("old.ps1".into(), 5, 0));
        fake
    }
    fn tasks(&self) -> BTreeMap<String, (String, u8, u8)> {
        self.tasks.lock().unwrap().clone()
    }
}

impl Platform for FakeScheduler {
    fn prepare(&self, _cmd: &mut tokio::process::Command) {}
    fn contain(&self, child: &tokio::process::Child) -> io::Result<Box<dyn ProcessGroup>> {
        platform::current().contain(child)
    }
    fn keep_awake(&self) -> Guard {
        Box::new(())
    }
    fn hide_console(&self, _cmd: &mut tokio::process::Command) {}
    fn open_terminal(&self, program: &Path, args: &[&str]) -> io::Result<tokio::process::Child> {
        platform::current().open_terminal(program, args)
    }
    fn local_data_dir(&self) -> Option<PathBuf> {
        None
    }
    fn config_dir(&self) -> Option<PathBuf> {
        None
    }
    fn free_space(&self, _path: &Path) -> Option<u64> {
        None
    }
    fn has_nvidia_gpu(&self) -> bool {
        false
    }
    fn scheduled_task_exists(&self, name: &str) -> bool {
        self.tasks.lock().unwrap().contains_key(name)
    }
    fn daily_task_outdated(&self, name: &str) -> bool {
        self.outdated && self.scheduled_task_exists(name)
    }
    fn create_daily_task(
        &self,
        name: &str,
        launch: &Launch,
        hour: u8,
        minute: u8,
    ) -> io::Result<()> {
        ensure_not_legacy(name)?;
        self.tasks
            .lock()
            .unwrap()
            .insert(name.into(), (launch.command_line(), hour, minute));
        Ok(())
    }
    fn delete_task(&self, name: &str) -> io::Result<()> {
        ensure_not_legacy(name)?;
        self.tasks.lock().unwrap().remove(name);
        Ok(())
    }
    fn autostart(&self, name: &str) -> Option<String> {
        self.autostart.lock().unwrap().get(name).cloned()
    }
    fn set_autostart(&self, name: &str, launch: Option<&Launch>) -> io::Result<()> {
        let mut entries = self.autostart.lock().unwrap();
        match launch {
            Some(l) => entries.insert(name.into(), l.command_line()),
            None => entries.remove(name),
        };
        Ok(())
    }
}

const EXE: &str = r"C:\Users\Demo\AppData\Local\VOD2Clips\VOD2Clips.exe";

#[test]
fn every_mode_round_trips_and_the_original_task_stays() {
    let os = FakeScheduler::with_legacy_task();
    let legacy = os.tasks()[LEGACY_TASK].clone();
    let exe = Path::new(EXE);
    assert_eq!(
        status(&os),
        Status {
            legacy_task: true,
            task: false,
            autostart: false
        }
    );

    apply(&os, DailyCheck::Task, "06:30", exe).unwrap();
    assert_eq!(os.tasks()[TASK_NAME], (format!("\"{EXE}\" --check"), 6, 30));
    assert_eq!(
        status(&os),
        Status {
            legacy_task: true,
            task: true,
            autostart: false
        }
    );

    apply(&os, DailyCheck::Autostart, "06:30", exe).unwrap();
    assert_eq!(
        os.autostart(AUTOSTART_NAME).as_deref(),
        Some(format!("\"{EXE}\" --autostart").as_str())
    );
    assert_eq!(
        status(&os),
        Status {
            legacy_task: true,
            task: false,
            autostart: true
        }
    );

    apply(&os, DailyCheck::Off, "06:30", exe).unwrap();
    assert_eq!(
        status(&os),
        Status {
            legacy_task: true,
            task: false,
            autostart: false
        }
    );
    assert_eq!(os.tasks().len(), 1);
    assert_eq!(
        os.tasks()[LEGACY_TASK],
        legacy,
        "the original task is unchanged"
    );
}

#[test]
fn only_an_outdated_task_that_is_in_use_is_renewed() {
    let exe = Path::new(EXE);
    for (outdated, mode, renewed) in [
        (true, DailyCheck::Task, true),
        (false, DailyCheck::Task, false),
        (true, DailyCheck::Off, false),
    ] {
        let os = FakeScheduler {
            outdated,
            ..FakeScheduler::with_legacy_task()
        };
        let old = ("old".to_owned(), 5, 0);
        os.tasks
            .lock()
            .unwrap()
            .insert(TASK_NAME.into(), old.clone());
        renew(&os, mode, "06:30", exe).unwrap();
        assert_eq!(os.tasks()[TASK_NAME] != old, renewed);
        assert_eq!(os.tasks()[LEGACY_TASK].0, "old.ps1");
    }
    // Removed by the user in the Task Scheduler: it stays away
    let os = FakeScheduler {
        outdated: true,
        ..FakeScheduler::default()
    };
    renew(&os, DailyCheck::Task, "06:30", exe).unwrap();
    assert!(!os.scheduled_task_exists(TASK_NAME));
}

#[test]
fn a_bad_time_changes_nothing() {
    let os = FakeScheduler::default();
    apply(&os, DailyCheck::Autostart, "06:00", Path::new(EXE)).unwrap();
    let err = apply(&os, DailyCheck::Task, "25:00", Path::new(EXE)).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
    assert!(os.autostart(AUTOSTART_NAME).is_some(), "autostart is kept");
    assert!(!os.scheduled_task_exists(TASK_NAME));
}

#[test]
fn the_original_task_is_never_changed() {
    for name in [LEGACY_TASK, "twittertiktokclips", " twitchtiktokclips "] {
        let refused = ensure_not_legacy(name).is_err();
        assert_eq!(
            refused,
            name.trim().eq_ignore_ascii_case(LEGACY_TASK),
            "{name}"
        );
    }
    assert!(ensure_not_legacy(TASK_NAME).is_ok());
}
