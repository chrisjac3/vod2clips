//! The daily check on Linux (#30, #37): a systemd user timer, which runs only while the user is
//! logged in, like the Windows task with `/it`. Autostart is a desktop entry in
//! `~/.config/autostart`, which every desktop reads.

use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::super::Launch;

/// `VOD2Clips daily check` → `vod2clips-daily-check`.
fn slug(name: &str) -> String {
    name.trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect()
}

/// One word of `ExecStart=`: quoted, without `%` specifiers and `$` variables.
fn systemd_word(text: &str) -> String {
    let text = text.replace('\\', r"\\").replace('"', "\\\"");
    format!("\"{}\"", text.replace('%', "%%").replace('$', "$$"))
}

/// One word of a desktop entry's `Exec=`. Its quoting rules apply first, then those for strings,
/// which double every backslash.
fn desktop_word(text: &str) -> String {
    let mut word = String::new();
    for c in text.chars() {
        if matches!(c, '\\' | '"' | '`' | '$') {
            word.push('\\');
        }
        word.push(c);
        if c == '%' {
            word.push('%');
        }
    }
    format!("\"{}\"", word.replace('\\', r"\\"))
}

fn command(launch: &Launch, word: fn(&str) -> String) -> String {
    std::iter::once(word(&launch.program.to_string_lossy()))
        .chain(launch.args.iter().map(|a| word(a)))
        .collect::<Vec<_>>()
        .join(" ")
}

fn service(name: &str, launch: &Launch) -> String {
    let exec = command(launch, systemd_word);
    format!("[Unit]\nDescription={name}\n\n[Service]\nType=exec\nExecStart={exec}\n")
}

fn timer(name: &str, hour: u8, minute: u8) -> String {
    format!(
        "[Unit]\nDescription={name}\n\n[Timer]\nOnCalendar=*-*-* {hour:02}:{minute:02}:00\n\n\
         [Install]\nWantedBy=timers.target\n"
    )
}

fn desktop_entry(name: &str, launch: &Launch) -> String {
    let exec = command(launch, desktop_word);
    format!("[Desktop Entry]\nType=Application\nName={name}\nExec={exec}\nTerminal=false\n")
}

fn systemctl(args: &[&str]) -> io::Result<()> {
    let status = Command::new("systemctl")
        .arg("--user")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "systemctl --user {} failed ({status})",
            args.join(" ")
        )))
    }
}

fn unit(config: &Path, name: &str, kind: &str) -> PathBuf {
    config
        .join("systemd/user")
        .join(format!("{}.{kind}", slug(name)))
}

fn remove_file(path: &Path) -> io::Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Whether the timer exists in the config folder (`~/.config`).
pub fn exists(config: &Path, name: &str) -> bool {
    unit(config, name, "timer").is_file()
}

/// Write the timer and start it; an older one with the same name is replaced.
pub fn install(config: &Path, name: &str, launch: &Launch, hour: u8, minute: u8) -> io::Result<()> {
    let file = unit(config, name, "timer");
    std::fs::create_dir_all(config.join("systemd/user"))?;
    std::fs::write(unit(config, name, "service"), service(name, launch))?;
    std::fs::write(&file, timer(name, hour, minute))?;
    let id = format!("{}.timer", slug(name));
    let started = systemctl(&["daemon-reload"])
        .and_then(|()| systemctl(&["enable", &id]))
        // `enable --now` would leave a running timer at its old time.
        .and_then(|()| systemctl(&["restart", &id]));
    if started.is_err() {
        let _ = remove(config, name); // a timer that never runs must not look installed
    }
    started
}

/// Stop and delete the timer; a missing one is not an error.
pub fn remove(config: &Path, name: &str) -> io::Result<()> {
    if !exists(config, name) {
        return Ok(());
    }
    let _ = systemctl(&["disable", "--now", &format!("{}.timer", slug(name))]);
    remove_file(&unit(config, name, "timer"))?;
    remove_file(&unit(config, name, "service"))?;
    let _ = systemctl(&["daemon-reload"]);
    Ok(())
}

fn autostart_file(config: &Path, name: &str) -> PathBuf {
    config
        .join("autostart")
        .join(format!("{}.desktop", slug(name)))
}

/// The command of the autostart entry, if there is one.
pub fn autostart(config: &Path, name: &str) -> Option<String> {
    std::fs::read_to_string(autostart_file(config, name))
        .ok()?
        .lines()
        .find_map(|l| l.strip_prefix("Exec=").map(ToOwned::to_owned))
}

/// Write or delete the autostart entry.
pub fn set_autostart(config: &Path, name: &str, launch: Option<&Launch>) -> io::Result<()> {
    let file = autostart_file(config, name);
    match launch {
        Some(launch) => {
            std::fs::create_dir_all(config.join("autostart"))?;
            std::fs::write(file, desktop_entry(name, launch))
        }
        None => remove_file(&file),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn launch(program: &str) -> Launch {
        Launch {
            program: program.into(),
            args: vec!["--check".into()],
        }
    }

    #[test]
    fn units_start_the_program_every_day() {
        let text = service("VOD2Clips daily check", &launch(r#"/opt/50% "a" $b\c/app"#));
        assert!(
            text.contains(r#"ExecStart="/opt/50%% \"a\" $$b\\c/app" "--check""#),
            "{text}"
        );
        assert!(timer("x", 6, 5).contains("OnCalendar=*-*-* 06:05:00\n"));
    }

    #[test]
    fn the_autostart_entry_is_written_read_and_removed() {
        let tmp = tempfile::tempdir().unwrap();
        let name = "VOD2Clips";
        assert_eq!(autostart(tmp.path(), name), None);
        set_autostart(tmp.path(), name, None).unwrap();
        set_autostart(tmp.path(), name, Some(&launch("/opt/50% $b/app"))).unwrap();
        assert!(tmp.path().join("autostart/vod2clips.desktop").is_file());
        assert_eq!(
            autostart(tmp.path(), name).unwrap(),
            r#""/opt/50%% \\$b/app" "--check""#
        );
        set_autostart(tmp.path(), name, None).unwrap();
        assert_eq!(autostart(tmp.path(), name), None);
    }

    #[test]
    fn a_missing_timer_is_removed_without_systemd() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(!exists(tmp.path(), "VOD2Clips daily check"));
        remove(tmp.path(), "VOD2Clips daily check").unwrap();
    }

    /// systemd itself checks the files, as `plutil` does for launchd.
    #[cfg(target_os = "linux")]
    #[test]
    fn systemd_accepts_the_units() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("vod2clips-test.timer");
        std::fs::write(&file, timer("test", 6, 5)).unwrap();
        std::fs::write(
            tmp.path().join("vod2clips-test.service"),
            service("test", &launch("/bin/true")),
        )
        .unwrap();
        let out = Command::new("systemd-analyze")
            .args(["--user", "verify"])
            .arg(&file)
            .output()
            .unwrap();
        let problems = String::from_utf8_lossy(&out.stderr);
        assert!(
            out.status.success() && !problems.contains("vod2clips-test"),
            "{problems}"
        );
    }
}
