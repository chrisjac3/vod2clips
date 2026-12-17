//! Helpers shared by unit tests.

use std::io::Write;
use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
struct Buf(Arc<Mutex<Vec<u8>>>);

impl Write for Buf {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(data);
        Ok(data.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Runs `f` and returns its output with everything it logged, at every level. Use from a
/// current-thread runtime (the default of `#[tokio::test]`): the subscriber is thread-local.
pub async fn logged<T>(f: impl std::future::Future<Output = T>) -> (T, String) {
    let buf = Buf::default();
    let writer = buf.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_writer(move || writer.clone())
        .finish();
    let guard = tracing::subscriber::set_default(subscriber);
    let out = f.await;
    drop(guard);
    let text = String::from_utf8(buf.0.lock().unwrap().clone()).unwrap();
    (out, text)
}

/// Writes an executable script for a test to run (#266).
///
/// On Unix the file is written by a separate `sh` process. Tests run in parallel threads; when
/// another thread forks while this process holds the script open for writing, running the script
/// fails with `ETXTBSY` ("Text file busy"). A file opened only in another process cannot leak
/// into those forks.
pub fn write_script(path: &std::path::Path, text: &str) {
    #[cfg(unix)]
    {
        use std::process::{Command, Stdio};
        let mut child = Command::new("sh")
            .args(["-c", "cat > \"$1\" && chmod 755 \"$1\"", "sh"])
            .arg(path)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(text.as_bytes())
            .unwrap();
        assert!(
            child.wait().unwrap().success(),
            "could not write {}",
            path.display()
        );
    }
    #[cfg(not(unix))]
    std::fs::write(path, text).unwrap();
}
