//! Linux (#37): process groups with `killpg`, keep-awake with `systemd-inhibit`, data in the XDG
//! folders, the Claude login in the desktop's terminal, the daily check as a systemd user timer.

mod schedule;

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

use super::{Guard, Launch, Platform, ProcessGroup, ensure_not_legacy, unix, unsupported};

pub struct Linux;

/// Terminals in the order they are tried, with the arguments before the command to run. The first
/// two open the one the user prefers.
const TERMINALS: [(&str, &[&str]); 9] = [
    ("xdg-terminal-exec", &[]),
    ("x-terminal-emulator", &["-e"]),
    ("gnome-terminal", &["--"]),
    ("konsole", &["-e"]),
    ("xfce4-terminal", &["-x"]),
    ("kitty", &[]),
    ("alacritty", &["-e"]),
    ("foot", &[]),
    ("xterm", &["-e"]),
];

/// An XDG base folder: the variable when it is an absolute path, else `fallback` in the home folder.
fn xdg(value: Option<OsString>, fallback: &str) -> Option<PathBuf> {
    value
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| Some(std::env::home_dir()?.join(fallback)))
}

/// `~/.config`.
fn config() -> Option<PathBuf> {
    xdg(std::env::var_os("XDG_CONFIG_HOME"), ".config")
}

fn config_or_error() -> io::Result<PathBuf> {
    config().ok_or_else(|| io::Error::other("HOME is not set"))
}

/// The shell line that opens a terminal with `script`, for the first terminal that is `installed`.
fn terminal_line(script: &str, installed: impl Fn(&str) -> bool) -> Option<String> {
    let (program, args) = TERMINALS.iter().find(|(name, _)| installed(name))?;
    let words =
        [*program]
            .into_iter()
            .chain(args.iter().copied())
            .chain(["/bin/bash", "-c", script]);
    Some(words.map(unix::shell_quote).collect::<Vec<_>>().join(" "))
}

fn on_path(program: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|d| d.join(program).is_file()))
}

impl Platform for Linux {
    fn prepare(&self, cmd: &mut tokio::process::Command) {
        cmd.process_group(0);
    }

    fn contain(&self, child: &tokio::process::Child) -> io::Result<Box<dyn ProcessGroup>> {
        unix::contain(child)
    }

    fn keep_awake(&self) -> Guard {
        // `tail` ends with this process, and the lock with it, even after a crash.
        unix::awake_with(
            "systemd-inhibit",
            &[
                "--what=sleep:idle",
                "--who=VOD2Clips",
                "--why=Making clips",
                "tail",
                &format!("--pid={}", std::process::id()),
                "-f",
                "/dev/null",
            ],
        )
    }

    fn hide_console(&self, _cmd: &mut tokio::process::Command) {}

    fn open_terminal(&self, program: &Path, args: &[&str]) -> io::Result<tokio::process::Child> {
        let done = unix::done_file();
        let script = unix::terminal_script(program, args, &done);
        let open = terminal_line(&script, on_path)
            .ok_or_else(|| unsupported("opening a terminal (none was found)"))?;
        unix::spawn_waiter(&unix::waiter_script(&open, &done))
    }

    fn local_data_dir(&self) -> Option<PathBuf> {
        Some(xdg(std::env::var_os("XDG_DATA_HOME"), ".local/share")?.join(crate::APP_NAME))
    }

    fn config_dir(&self) -> Option<PathBuf> {
        Some(config()?.join(crate::APP_NAME))
    }

    fn free_space(&self, path: &Path) -> Option<u64> {
        unix::free_space(path)
    }

    fn has_nvidia_gpu(&self) -> bool {
        // Exists while NVIDIA's own driver is loaded, which CUDA needs.
        Path::new("/proc/driver/nvidia/version").exists()
    }

    fn font_dirs(&self) -> Vec<PathBuf> {
        let mut dirs = vec![
            PathBuf::from("/usr/share/fonts"),
            PathBuf::from("/usr/local/share/fonts"),
        ];
        dirs.extend(std::env::home_dir().map(|h| h.join(".local/share/fonts")));
        dirs
    }

    fn font_depth(&self) -> u8 {
        2 // by type and family: `truetype/dejavu`
    }

    fn scheduled_task_exists(&self, name: &str) -> bool {
        config().is_some_and(|dir| schedule::exists(&dir, name))
    }

    fn create_daily_task(
        &self,
        name: &str,
        launch: &Launch,
        hour: u8,
        minute: u8,
    ) -> io::Result<()> {
        ensure_not_legacy(name)?;
        schedule::install(&config_or_error()?, name, launch, hour, minute)
    }

    fn delete_task(&self, name: &str) -> io::Result<()> {
        ensure_not_legacy(name)?;
        schedule::remove(&config_or_error()?, name)
    }

    fn autostart(&self, name: &str) -> Option<String> {
        schedule::autostart(&config()?, name)
    }

    fn set_autostart(&self, name: &str, launch: Option<&Launch>) -> io::Result<()> {
        schedule::set_autostart(&config_or_error()?, name, launch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xdg_folders_must_be_absolute() {
        let home = std::env::home_dir().unwrap();
        assert_eq!(xdg(None, ".config"), Some(home.join(".config")));
        assert_eq!(xdg(Some("".into()), ".config"), Some(home.join(".config")));
        assert_eq!(
            xdg(Some("rel".into()), ".config"),
            Some(home.join(".config"))
        );
        assert_eq!(xdg(Some("/x".into()), ".config"), Some("/x".into()));
    }

    #[test]
    fn the_preferred_terminal_is_used_when_there_is_one() {
        assert_eq!(terminal_line("claude", |_| false), None);
        assert_eq!(
            terminal_line("it's", |name| ["kitty", "gnome-terminal"].contains(&name)).unwrap(),
            r"'gnome-terminal' '--' '/bin/bash' '-c' 'it'\''s'"
        );
        assert!(
            terminal_line("claude", |_| true)
                .unwrap()
                .starts_with("'xdg-terminal-exec' '/bin/bash'")
        );
    }
}
