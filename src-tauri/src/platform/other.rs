//! Fallback for non-Windows targets: compiles, but without process groups or keep-awake.
//! The sidecar manager still kills its direct child; grandchildren are not tracked yet.

use std::io;
use std::path::{Path, PathBuf};

use super::{Guard, Platform, ProcessGroup};

pub struct Other;

struct NoGroup;

impl ProcessGroup for NoGroup {
    fn terminate(&self) -> io::Result<()> {
        Ok(())
    }
}

impl Platform for Other {
    fn prepare(&self, _cmd: &mut tokio::process::Command) {}

    fn contain(&self, _child: &tokio::process::Child) -> io::Result<Box<dyn ProcessGroup>> {
        tracing::warn!("process groups are not implemented on this OS");
        Ok(Box::new(NoGroup))
    }

    fn keep_awake(&self) -> Guard {
        Box::new(())
    }

    fn hide_console(&self, _cmd: &mut tokio::process::Command) {}

    fn has_nvidia_gpu(&self) -> bool {
        false
    }

    fn config_dir(&self) -> Option<PathBuf> {
        let home = PathBuf::from(std::env::var_os("HOME")?);
        let base =
            std::env::var_os("XDG_CONFIG_HOME").map_or_else(|| home.join(".config"), PathBuf::from);
        Some(base.join(crate::APP_NAME))
    }

    fn free_space(&self, _path: &Path) -> Option<u64> {
        None
    }

    fn local_data_dir(&self) -> Option<PathBuf> {
        let home = PathBuf::from(std::env::var_os("HOME")?);
        let base = std::env::var_os("XDG_DATA_HOME")
            .map_or_else(|| home.join(".local").join("share"), PathBuf::from);
        Some(base.join(crate::APP_NAME))
    }

    fn scheduled_task_exists(&self, _name: &str) -> bool {
        false
    }

    fn open_terminal(&self, _program: &Path, _args: &[&str]) -> io::Result<tokio::process::Child> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "opening a terminal is not implemented on this OS",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn fallback_runs_a_child_without_a_group() {
        let platform = Other;
        let mut cmd = tokio::process::Command::new(if cfg!(windows) { "cmd" } else { "true" });
        if cfg!(windows) {
            cmd.args(["/C", "exit 0"]);
        }
        platform.prepare(&mut cmd);
        let mut child = cmd.spawn().expect("spawn");
        let group = platform.contain(&child).expect("contain");
        assert!(child.wait().await.expect("wait").success());
        group.terminate().expect("terminate is a no-op");
        drop(platform.keep_awake());
    }
}
