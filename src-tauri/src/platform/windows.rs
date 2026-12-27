//! Windows: Job Objects for the core's process tree, `SetThreadExecutionState` for keep-awake.
#![allow(unsafe_code)] // Win32 FFI; every call is wrapped and documented below.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject, TerminateJobObject,
};
use windows::Win32::System::Power::{ES_CONTINUOUS, ES_SYSTEM_REQUIRED, SetThreadExecutionState};
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows::Win32::System::Threading::{OpenThread, ResumeThread, THREAD_SUSPEND_RESUME};

use super::{
    Editor, Guard, Launch, Platform, ProcessGroup, ensure_not_legacy, newest_premiere, xml_escape,
};

const CREATE_SUSPENDED: u32 = 0x0000_0004;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
/// PCI vendor ID of NVIDIA.
const NVIDIA: u32 = 0x10DE;

pub struct Windows;

/// The per-user autostart entries.
const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

/// A program of Windows itself, by its full path in the system folder. A bare name is looked up in
/// the app's own folder first, which a per-user install leaves writable (#345).
fn system_program(name: &str) -> PathBuf {
    let mut buf = [0u16; 260];
    // SAFETY: the buffer is valid for its whole length; the call writes at most that many units
    // and returns the length without the terminating zero (0 on failure, more if too small).
    let len = unsafe { GetSystemDirectoryW(Some(&mut buf)) } as usize;
    let dir = if (1..buf.len()).contains(&len) {
        PathBuf::from(String::from_utf16_lossy(&buf[..len]))
    } else {
        PathBuf::from(r"C:\Windows\System32")
    };
    dir.join(name)
}

/// Run a short system tool without a console window; an error carries its output.
fn system_tool(program: &str, args: &[&str]) -> io::Result<String> {
    use std::os::windows::process::CommandExt as _;
    let out = std::process::Command::new(system_program(program))
        .args(args)
        .stdin(std::process::Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output()?;
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    if out.status.success() {
        Ok(stdout)
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr);
        Err(io::Error::other(format!(
            "{program} failed: {}",
            stderr.trim().lines().last().unwrap_or(stdout.trim())
        )))
    }
}

/// In every task the app creates; those from before #435 lack it.
const TASK_DESCRIPTION: &str = "VOD2Clips looks for new VODs once a day.";

/// Whether a task is from before #435. One the user disabled is not: a new one would be enabled.
fn is_outdated(xml: &str) -> bool {
    !xml.contains(TASK_DESCRIPTION) && !xml.contains("<Enabled>false</Enabled>")
}

/// The first time after `now` that is `hour:minute`, as a task's local start time.
fn first_run(now: chrono::NaiveDateTime, hour: u8, minute: u8) -> String {
    let time = chrono::NaiveTime::from_hms_opt(hour.into(), minute.into(), 0).unwrap_or_default();
    let day = if now.time() < time {
        now.date()
    } else {
        now.date() + chrono::Days::new(1)
    };
    day.and_time(time).format("%Y-%m-%dT%H:%M:%S").to_string()
}

/// A daily task as the Task Scheduler stores it: also on battery, and caught up when the computer
/// was off or asleep. It belongs to the current user and runs only while that user is logged in,
/// which is also where the Claude Code login lives.
fn task_xml(launch: &Launch, start: &str) -> String {
    let program = xml_escape(&launch.program.to_string_lossy());
    let args = xml_escape(&launch.args.join(" "));
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo><Description>{TASK_DESCRIPTION}</Description></RegistrationInfo>
  <Triggers>
    <CalendarTrigger>
      <StartBoundary>{start}</StartBoundary>
      <ScheduleByDay><DaysInterval>1</DaysInterval></ScheduleByDay>
    </CalendarTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author"><LogonType>InteractiveToken</LogonType></Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <StartWhenAvailable>true</StartWhenAvailable>
  </Settings>
  <Actions Context="Author">
    <Exec><Command>{program}</Command><Arguments>{args}</Arguments></Exec>
  </Actions>
</Task>
"#
    )
}

/// The value of `name` in `reg query` output (`    name    REG_SZ    value`).
fn reg_value(output: &str, name: &str) -> Option<String> {
    output.lines().find_map(|line| {
        let rest = line.trim_start().strip_prefix(name)?;
        let rest = rest.trim_start().strip_prefix("REG_SZ")?;
        Some(rest.trim().to_owned())
    })
}

/// A program installed outside the usual folder, from its `App Paths` entry.
fn app_path(exe: &str) -> Option<PathBuf> {
    let key = format!(r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{exe}");
    let out = system_tool("reg.exe", &["query", &key, "/ve"]).ok()?;
    // The name of the default value is translated, so only the type is looked for.
    let (_, value) = out.split_once("REG_SZ")?;
    let path = PathBuf::from(value.lines().next()?.trim().trim_matches('"'));
    path.is_file().then_some(path)
}

/// Whether this executable runs from Cargo's `target\debug` or `target\release`.
fn is_dev_build() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
        .is_some_and(|dir| {
            ["debug", "release"]
                .iter()
                .any(|p| dir.ends_with(Path::new("target").join(p)))
        })
}

/// Owned Job Object handle with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`.
struct Job(HANDLE);

// SAFETY: a Job Object handle may be used and closed from any thread.
unsafe impl Send for Job {}
// SAFETY: TerminateJobObject on a shared handle is thread-safe.
unsafe impl Sync for Job {}

impl Job {
    fn new() -> io::Result<Self> {
        // SAFETY: no security attributes, unnamed job; the handle is owned by `Job` from here on.
        let job = Self(unsafe { CreateJobObjectW(None, None) }.map_err(io::Error::other)?);
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: `info` lives for the call and the size matches the information class.
        unsafe {
            SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                std::ptr::from_ref(&info).cast(),
                u32::try_from(size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>())
                    .expect("small struct"),
            )
        }
        .map_err(io::Error::other)?;
        Ok(job)
    }
}

impl ProcessGroup for Job {
    fn terminate(&self) -> io::Result<()> {
        // SAFETY: valid job handle owned by self.
        unsafe { TerminateJobObject(self.0, 1) }.map_err(io::Error::other)
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        // SAFETY: closing our own handle once; KILL_ON_JOB_CLOSE then ends every process in the job.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Resume all threads of a process that was created with `CREATE_SUSPENDED`.
fn resume_process(pid: u32) -> io::Result<()> {
    // SAFETY: snapshot handle is closed below; THREADENTRY32 is initialised with its size.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0).map_err(io::Error::other)?;
        let mut entry = THREADENTRY32 {
            dwSize: u32::try_from(size_of::<THREADENTRY32>()).expect("small struct"),
            ..Default::default()
        };
        let mut resumed = 0;
        let mut more = Thread32First(snapshot, &raw mut entry).is_ok();
        while more {
            if entry.th32OwnerProcessID == pid
                && let Ok(thread) = OpenThread(THREAD_SUSPEND_RESUME, false, entry.th32ThreadID)
            {
                ResumeThread(thread);
                let _ = CloseHandle(thread);
                resumed += 1;
            }
            more = Thread32Next(snapshot, &raw mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
        if resumed == 0 {
            return Err(io::Error::other(format!(
                "no thread of process {pid} to resume"
            )));
        }
    }
    Ok(())
}

impl Platform for Windows {
    fn prepare(&self, cmd: &mut tokio::process::Command) {
        // Suspended, so the process is in the job before it can start ffmpeg & co.
        cmd.creation_flags(CREATE_SUSPENDED | CREATE_NO_WINDOW);
    }

    fn contain(&self, child: &tokio::process::Child) -> io::Result<Box<dyn ProcessGroup>> {
        let pid = child
            .id()
            .ok_or_else(|| io::Error::other("child already exited"))?;
        let handle = child
            .raw_handle()
            .ok_or_else(|| io::Error::other("child already exited"))?;
        let job = Job::new()?;
        // SAFETY: both handles are valid; the process handle stays owned by tokio's Child.
        unsafe { AssignProcessToJobObject(job.0, HANDLE(handle)) }.map_err(io::Error::other)?;
        resume_process(pid)?;
        Ok(Box::new(job))
    }

    fn font_dirs(&self) -> Vec<PathBuf> {
        let windir =
            std::env::var_os("WINDIR").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
        let mut dirs = vec![windir.join("Fonts")];
        // Fonts installed for the current user only.
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            dirs.push(PathBuf::from(local).join(r"Microsoft\Windows\Fonts"));
        }
        dirs
    }

    fn editor(&self, editor: Editor) -> Option<PathBuf> {
        let programs = std::env::var_os("ProgramFiles")
            .map_or_else(|| PathBuf::from(r"C:\Program Files"), PathBuf::from);
        match editor {
            Editor::Resolve => {
                let exe = programs.join(r"Blackmagic Design\DaVinci Resolve\Resolve.exe");
                exe.is_file()
                    .then_some(exe)
                    .or_else(|| app_path("Resolve.exe"))
            }
            Editor::Premiere => {
                let names = ["Adobe Premiere Pro.exe", "Adobe Premiere.exe"];
                newest_premiere(&programs.join("Adobe"), |_| names.map(str::to_owned).into())
                    .or_else(|| names.iter().find_map(|n| app_path(n)))
            }
        }
    }

    fn resolve_scripts_dir(&self) -> Option<PathBuf> {
        std::env::var_os("APPDATA").map(|dir| {
            PathBuf::from(dir)
                .join(r"Blackmagic Design\DaVinci Resolve\Support\Fusion\Scripts\Utility")
        })
    }

    fn local_data_dir(&self) -> Option<PathBuf> {
        std::env::var_os("LOCALAPPDATA").map(|dir| PathBuf::from(dir).join(crate::APP_NAME))
    }

    fn config_dir(&self) -> Option<PathBuf> {
        std::env::var_os("APPDATA").map(|dir| PathBuf::from(dir).join(crate::APP_NAME))
    }

    fn free_space(&self, path: &Path) -> Option<u64> {
        use std::os::windows::ffi::OsStrExt as _;
        let existing = path.ancestors().find(|p| p.exists())?;
        let wide: Vec<u16> = existing.as_os_str().encode_wide().chain(Some(0)).collect();
        let mut free = 0u64;
        // SAFETY: `wide` is a NUL-terminated path that outlives the call; `free` is a valid u64.
        unsafe {
            GetDiskFreeSpaceExW(
                windows::core::PCWSTR(wide.as_ptr()),
                Some(&raw mut free),
                None,
                None,
            )
        }
        .ok()?;
        Some(free)
    }

    fn has_nvidia_gpu(&self) -> bool {
        // SAFETY: plain COM calls; the factory and adapters are released when dropped.
        let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else {
            return false;
        };
        (0..)
            .map_while(|i| unsafe { factory.EnumAdapters1(i) }.ok())
            .filter_map(|adapter| unsafe { adapter.GetDesc1() }.ok())
            .any(|desc| desc.VendorId == NVIDIA)
    }

    fn scheduled_task_exists(&self, name: &str) -> bool {
        // `/query` only reads; schtasks exits with 1 when the task does not exist.
        system_tool("schtasks.exe", &["/query", "/tn", name]).is_ok()
    }

    fn create_daily_task(
        &self,
        name: &str,
        launch: &Launch,
        hour: u8,
        minute: u8,
    ) -> io::Result<()> {
        ensure_not_legacy(name)?;
        let xml = task_xml(
            launch,
            &first_run(chrono::Local::now().naive_local(), hour, minute),
        );
        // schtasks has no arguments for the battery and for missed runs, only this file
        let file = std::env::temp_dir().join(format!("{name} {}.xml", std::process::id()));
        let utf16: Vec<u8> = std::iter::once(0xFEFF)
            .chain(xml.encode_utf16())
            .flat_map(u16::to_le_bytes)
            .collect();
        std::fs::write(&file, utf16)?;
        let path = file.to_string_lossy();
        let created = system_tool(
            "schtasks.exe",
            &["/create", "/tn", name, "/xml", &path, "/f"],
        );
        let _ = std::fs::remove_file(&file);
        created.map(drop)
    }

    fn daily_task_outdated(&self, name: &str) -> bool {
        system_tool("schtasks.exe", &["/query", "/tn", name, "/xml"])
            .is_ok_and(|xml| is_outdated(&xml))
    }

    fn delete_task(&self, name: &str) -> io::Result<()> {
        ensure_not_legacy(name)?;
        if !self.scheduled_task_exists(name) {
            return Ok(());
        }
        system_tool("schtasks.exe", &["/delete", "/tn", name, "/f"]).map(drop)
    }

    fn autostart(&self, name: &str) -> Option<String> {
        let out = system_tool("reg.exe", &["query", RUN_KEY, "/v", name]).ok()?;
        reg_value(&out, name)
    }

    fn set_autostart(&self, name: &str, launch: Option<&Launch>) -> io::Result<()> {
        match launch {
            Some(launch) => system_tool(
                "reg.exe",
                &[
                    "add",
                    RUN_KEY,
                    "/v",
                    name,
                    "/t",
                    "REG_SZ",
                    "/d",
                    &launch.command_line(),
                    "/f",
                ],
            )
            .map(drop),
            None if self.autostart(name).is_none() => Ok(()),
            None => system_tool("reg.exe", &["delete", RUN_KEY, "/v", name, "/f"]).map(drop),
        }
    }

    fn notify(
        &self,
        app_id: &str,
        title: &str,
        body: &str,
        on_click: Box<dyn Fn() + Send>,
    ) -> bool {
        use tauri_winrt_notification::Toast;
        // A build run from `target\…` has no Start menu shortcut and so no AppUserModelID of its
        // own; PowerShell's lets the toast show anyway.
        let id = if is_dev_build() {
            Toast::POWERSHELL_APP_ID
        } else {
            app_id
        };
        let shown = Toast::new(id)
            .title(title)
            .text1(body)
            .on_activated(move |_| {
                on_click();
                Ok(())
            })
            .show();
        if let Err(e) = &shown {
            tracing::warn!("could not show the notification: {e}");
        }
        shown.is_ok()
    }

    fn hide_console(&self, cmd: &mut tokio::process::Command) {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    fn open_terminal(&self, program: &Path, args: &[&str]) -> io::Result<tokio::process::Child> {
        // cmd /k keeps the window open after the command so the user can read the result.
        // cmd strips the outer quotes of `/k "…"`, leaving `"program" args`.
        let mut line = format!("/k \"\"{}\"", program.display());
        for arg in args {
            line.push(' ');
            line.push_str(arg);
        }
        line.push('"');
        tokio::process::Command::new(system_program("cmd.exe"))
            .raw_arg(line)
            .creation_flags(CREATE_NEW_CONSOLE)
            .spawn()
    }

    fn keep_awake(&self) -> Guard {
        // The execution state belongs to a thread, so a dedicated thread holds it until the guard drops.
        let (tx, rx) = mpsc::channel::<()>();
        std::thread::Builder::new()
            .name("keep-awake".into())
            .spawn(move || {
                // SAFETY: plain flag call; it is reset when this thread ends.
                unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) };
                let _ = rx.recv(); // returns when the guard (sender) is dropped
                // SAFETY: as above.
                unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
            })
            .expect("spawn keep-awake thread");
        Box::new(tx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::LEGACY_TASK;

    #[test]
    fn system_programs_come_from_the_system_folder() {
        for name in ["cmd.exe", "reg.exe", "schtasks.exe"] {
            let path = system_program(name);
            assert!(path.is_absolute() && path.is_file(), "{}", path.display());
            assert!(
                path.parent()
                    .is_some_and(|d| d.ends_with("System32") || d.ends_with("system32")),
                "{}",
                path.display()
            );
        }
    }

    /// The original pipeline's task as XML, or `None` when it does not exist (read only).
    fn legacy_task_xml() -> Option<String> {
        system_tool("schtasks.exe", &["/query", "/tn", LEGACY_TASK, "/xml"]).ok()
    }

    fn launch() -> Launch {
        Launch {
            program: PathBuf::from(r"C:\Windows\System32\cmd.exe"),
            args: vec!["/c".into(), "exit".into()],
        }
    }

    #[test]
    fn reg_query_output_is_parsed() {
        let out = "\r\nHKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Run\r\n    VOD2Clips    REG_SZ    \"C:\\Apps\\VOD2Clips.exe\" --autostart\r\n\r\n";
        assert_eq!(
            reg_value(out, "VOD2Clips").as_deref(),
            Some(r#""C:\Apps\VOD2Clips.exe" --autostart"#)
        );
        assert_eq!(reg_value(out, "Other"), None);
    }

    #[test]
    fn app_paths_are_read_from_the_registry() {
        assert_eq!(app_path("no-such-program-vod2clips.exe"), None);
    }

    #[test]
    fn daily_task_round_trip_leaves_the_original_task_alone() {
        let before = legacy_task_xml();
        let name = format!("VOD2Clips test {}", std::process::id());
        let w = Windows;
        assert!(!w.scheduled_task_exists(&name));
        w.create_daily_task(&name, &launch(), 6, 30).unwrap();
        assert!(w.scheduled_task_exists(&name));
        assert!(!w.daily_task_outdated(&name));
        let xml = system_tool("schtasks.exe", &["/query", "/tn", &name, "/xml"]).unwrap();
        for setting in [
            "<DisallowStartIfOnBatteries>false<",
            "<StopIfGoingOnBatteries>false<",
            "<StartWhenAvailable>true<",
            "<LogonType>InteractiveToken<",
            "T06:30:00<",
            r"<Command>C:\Windows\System32\cmd.exe<",
            "<Arguments>/c exit<",
        ] {
            assert!(xml.contains(setting), "{setting} is missing in {xml}");
        }
        // Creating again replaces it.
        w.create_daily_task(&name, &launch(), 7, 0).unwrap();
        w.delete_task(&name).unwrap();
        assert!(!w.scheduled_task_exists(&name));
        w.delete_task(&name).unwrap(); // already gone: fine

        assert!(w.create_daily_task(LEGACY_TASK, &launch(), 6, 0).is_err());
        assert!(w.delete_task(LEGACY_TASK).is_err());
        assert_eq!(legacy_task_xml(), before, "the original task is unchanged");
    }

    #[test]
    fn the_first_run_is_the_next_time_of_day() {
        let now = chrono::NaiveDate::from_ymd_opt(2026, 12, 31)
            .unwrap()
            .and_hms_opt(6, 0, 0)
            .unwrap();
        assert_eq!(first_run(now, 6, 30), "2026-12-31T06:30:00");
        // Not now: a start that is over already could count as missed and run at once
        assert_eq!(first_run(now, 6, 0), "2027-01-01T06:00:00");
    }

    #[test]
    fn a_task_the_user_disabled_is_not_renewed() {
        assert!(is_outdated("<Settings></Settings>"));
        assert!(!is_outdated("<Enabled>false</Enabled>"));
        assert!(!is_outdated(TASK_DESCRIPTION));
    }

    #[test]
    fn a_path_with_special_characters_stays_valid_xml() {
        let launch = Launch {
            program: PathBuf::from(r"C:\Tom & Jörg\VOD2Clips.exe"),
            args: vec!["--check".into()],
        };
        let xml = task_xml(&launch, "2026-12-31T06:30:00");
        assert!(xml.contains(r"<Command>C:\Tom &amp; Jörg\VOD2Clips.exe</Command>"));
    }

    #[test]
    fn autostart_round_trip() {
        let name = format!("VOD2Clips test {}", std::process::id());
        let w = Windows;
        assert_eq!(w.autostart(&name), None);
        w.set_autostart(&name, Some(&launch())).unwrap();
        assert_eq!(
            w.autostart(&name).as_deref(),
            Some(r#""C:\Windows\System32\cmd.exe" /c exit"#)
        );
        w.set_autostart(&name, None).unwrap();
        assert_eq!(w.autostart(&name), None);
        w.set_autostart(&name, None).unwrap(); // already gone: fine
    }
}
