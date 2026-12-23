//! The Whisper model, fetched in the background while the setup is open (#333).

use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

use crate::platform::{self, ProcessGroup};
use crate::runtime::RuntimeState;

/// The running download, if there is one.
#[derive(Default)]
pub struct ModelDownload {
    one: Mutex<()>,
    process: std::sync::Mutex<Option<Box<dyn ProcessGroup>>>,
}

impl ModelDownload {
    fn set(&self, process: Option<Box<dyn ProcessGroup>>) {
        *self.process.lock().unwrap() = process;
    }

    /// End a running download and wait until its process is gone: it runs in the Python
    /// environment, which cannot be replaced meanwhile.
    /// The caller holds the [`super::RuntimeLock`], so no new one starts.
    pub(super) async fn stop(&self) {
        if let Some(process) = self.process.lock().unwrap().as_ref()
            && let Err(e) = process.terminate()
        {
            tracing::warn!("could not stop the model download: {e}");
        }
        drop(self.one.lock().await);
    }
}

/// One line of `vod2clips-core fetch-model`, emitted as `model://progress`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelProgress {
    model: String,
    pct: u8,
}

/// Download the Whisper model the settings ask for, unless it is there. Emits `model://progress`.
#[tauri::command]
pub async fn whisper_model_fetch(
    app: tauri::AppHandle,
    lock: tauri::State<'_, super::RuntimeLock>,
    download: tauri::State<'_, ModelDownload>,
) -> Result<(), String> {
    use tauri::Emitter as _;
    use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, BufReader};

    let _one = download
        .one
        .try_lock()
        .map_err(|_| "the model is already being downloaded")?;
    let mut child = {
        // Until `download` knows the process, the environment must not be replaced under it
        let _runtime = lock
            .0
            .try_lock()
            .map_err(|_| "the runtime is being installed")?;
        let platform = platform::current();
        let (layout, core) = super::runtime_paths(&app, platform.as_ref())?;
        let info = super::runtime_info(&layout, &core, platform.has_nvidia_gpu())?;
        if !matches!(info.state, RuntimeState::Ready) {
            return Err("the Python environment is not installed".into());
        }
        let config = super::jobs::reference_config(platform.as_ref())?;
        let mut cmd = tokio::process::Command::new(layout.core_exe());
        cmd.arg("fetch-model")
            .arg("--config")
            .arg(config)
            .envs(layout.core_env())
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true);
        platform.prepare(&mut cmd);
        let child = cmd
            .spawn()
            .map_err(|e| format!("could not start the core: {e}"))?;
        // The core is a launcher with Python as its child: only the group ends both
        download.set(Some(platform.contain(&child).map_err(|e| e.to_string())?));
        child
    };

    let mut lines = BufReader::new(child.stdout.take().expect("piped stdout")).lines();
    let mut stderr = child.stderr.take().expect("piped stderr");
    let mut err = Vec::new();
    let ((), _) = tokio::join!(
        async {
            while let Ok(Some(line)) = lines.next_line().await {
                if let Ok(update) = serde_json::from_str::<ModelProgress>(&line) {
                    let _ = app.emit("model://progress", update);
                }
            }
        },
        stderr.read_to_end(&mut err)
    );
    let status = child.wait().await;
    download.set(None);
    if status.map_err(|e| e.to_string())?.success() {
        return Ok(());
    }
    Err(last_line(&err).unwrap_or_else(|| "the download was stopped".into()))
}

/// What the core says went wrong.
fn last_line(stderr: &[u8]) -> Option<String> {
    String::from_utf8_lossy(stderr)
        .lines()
        .rev()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_core_output() {
        let update: ModelProgress =
            serde_json::from_str(r#"{"model": "small", "pct": 7}"#).unwrap();
        assert_eq!((update.model.as_str(), update.pct), ("small", 7));
        assert_eq!(
            last_line(b"warning\nno network \n\n").as_deref(),
            Some("no network")
        );
        assert_eq!(last_line(b"\n"), None);
    }

    #[tokio::test]
    async fn stopping_ends_the_process_and_waits_for_the_download() {
        struct Group(tokio::sync::mpsc::UnboundedSender<()>);
        impl ProcessGroup for Group {
            fn terminate(&self) -> std::io::Result<()> {
                self.0.send(()).map_err(std::io::Error::other)
            }
        }
        let download = std::sync::Arc::new(ModelDownload::default());
        download.stop().await; // nothing runs

        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let running = download.clone();
        let (started, wait) = tokio::sync::oneshot::channel();
        let task = tokio::spawn(async move {
            let _one = running.one.lock().await;
            running.set(Some(Box::new(Group(tx))));
            started.send(()).unwrap();
            rx.recv().await.unwrap();
            running.set(None);
        });
        wait.await.unwrap();
        download.stop().await;
        assert!(download.process.lock().unwrap().is_none());
        task.await.unwrap();
    }
}
