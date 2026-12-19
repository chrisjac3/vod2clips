//! Log files: the app's own rolling log (tracing), reading and searching every log in the logs
//! folder (the core writes there too), and a redacted zip export for bug reports.

use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

/// File name prefix of the app's own log; the appender adds the date.
pub const APP_LOG: &str = "app";
/// Daily files kept before the oldest is deleted.
const KEEP_DAYS: usize = 14;

/// A non-blocking daily rolling file writer in `dir`; keep the guard alive until exit so the
/// last lines are flushed.
///
/// # Errors
/// The folder cannot be created or the appender cannot open its file.
pub fn file_writer(
    dir: &Path,
) -> io::Result<(
    tracing_appender::non_blocking::NonBlocking,
    tracing_appender::non_blocking::WorkerGuard,
)> {
    std::fs::create_dir_all(dir)?;
    let appender = tracing_appender::rolling::Builder::new()
        .rotation(tracing_appender::rolling::Rotation::DAILY)
        .filename_prefix(APP_LOG)
        .filename_suffix("log")
        .max_log_files(KEEP_DAYS)
        .build(dir)
        .map_err(io::Error::other)?;
    Ok(tracing_appender::non_blocking(appender))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}

impl Level {
    fn parse(word: &str) -> Option<Self> {
        match word.trim_matches(|c: char| !c.is_ascii_alphabetic()) {
            "TRACE" => Some(Self::Trace),
            "DEBUG" => Some(Self::Debug),
            "INFO" => Some(Self::Info),
            "WARN" | "WARNING" => Some(Self::Warn),
            "ERROR" | "CRITICAL" => Some(Self::Error),
            _ => None,
        }
    }

    /// The level of a line: the first level word among its first few words (tracing writes
    /// `<time>  INFO target: …`, Python logging `<time> [INFO] …`).
    fn of_line(line: &str) -> Option<Self> {
        line.split_whitespace().take(4).find_map(Self::parse)
    }
}

/// One line of a log file.
#[derive(Debug, Clone, Serialize)]
pub struct LogLine {
    pub file: String,
    pub text: String,
    /// The line's own level, or that of the line it continues (stack traces).
    pub level: Option<Level>,
    #[serde(skip)]
    lower: String,
}

/// All lines of the `*.log` files in `dir`, oldest file first.
#[derive(Debug, Default)]
pub struct Logs {
    lines: Vec<LogLine>,
}

impl Logs {
    /// Read every `.log` file in `dir` (missing folder = no lines), ordered by modification time.
    ///
    /// # Errors
    /// I/O errors other than a missing folder.
    pub fn read(dir: &Path) -> io::Result<Self> {
        let mut logs = Self::default();
        for path in log_files(dir)? {
            let bytes = std::fs::read(&path)?;
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            logs.push_file(&name, &String::from_utf8_lossy(&bytes));
        }
        Ok(logs)
    }

    fn push_file(&mut self, name: &str, text: &str) {
        let mut level = None;
        for line in text.lines() {
            if let Some(own) = Level::of_line(line) {
                level = Some(own);
            }
            self.lines.push(LogLine {
                file: name.to_owned(),
                text: line.to_owned(),
                level,
                lower: line.to_lowercase(),
            });
        }
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.lines.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// Lines at `min` level or above that contain `query` (case-insensitive), the newest
    /// `limit`; and how many matched in total.
    #[must_use]
    pub fn search(&self, query: &str, min: Option<Level>, limit: usize) -> (Vec<&LogLine>, usize) {
        let query = query.trim().to_lowercase();
        let matches: Vec<&LogLine> = self
            .lines
            .iter()
            .filter(|l| min.is_none_or(|m| l.level.is_some_and(|own| own >= m)))
            .filter(|l| query.is_empty() || l.lower.contains(&query))
            .collect();
        let total = matches.len();
        let skip = total.saturating_sub(limit);
        (matches.into_iter().skip(skip).collect(), total)
    }
}

fn log_files(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("log"))
            && path.is_file()
        {
            let modified = entry
                .metadata()?
                .modified()
                .unwrap_or(std::time::UNIX_EPOCH);
            files.push((modified, path));
        }
    }
    files.sort();
    Ok(files.into_iter().map(|(_, p)| p).collect())
}

static SECRETS: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
    [
        // `Authorization: Bearer …`, `OAuth …`
        (r"(?i)\b(bearer|oauth)(\s+|:)[A-Za-z0-9._~+/=-]{8,}", "$1$2<redacted>"),
        // key=value / "key": "value" for anything named like a secret
        (
            r#"(?i)\b([a-z_]*(?:token|secret|password|api[_-]?key|client[_-]?id|device[_-]?code))\b("?\s*[:=]\s*"?)[^\s"'&,}]+"#,
            "$1$2<redacted>",
        ),
        // e-mail addresses
        (r"[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}", "<email>"),
        // user folders: C:\Users\<name>, /Users/<name>, /home/<name>
        // (Windows user names may contain spaces: the name runs to the next separator.)
        (r#"(?i)\b([a-z]:[\\/]+users[\\/]+)[^\\/\r\n"']+"#, "$1<user>"),
        (r"(/(?:Users|home)/)[^/\s]+", "$1<user>"),
        // a bare Twitch token: 30 lowercase letters and digits
        (r"\b[a-z0-9]{30}\b", "<redacted>"),
    ]
    .into_iter()
    .map(|(re, with)| (Regex::new(re).expect("valid regex"), with))
    .collect()
});

/// Remove tokens, secrets, e-mail addresses and user names in paths from log text.
#[must_use]
pub fn redact(text: &str) -> String {
    SECRETS.iter().fold(text.to_owned(), |acc, (re, with)| {
        re.replace_all(&acc, *with).into_owned()
    })
}

/// Write every log of `dir`, redacted, into a zip at `dest`; returns how many files.
///
/// # Errors
/// I/O or zip errors.
/// [`redact`], plus the channel name (it shows in Twitch URLs and paths) when given.
#[must_use]
pub fn redact_channel(text: &str, channel: &str) -> String {
    let text = redact(text);
    let channel = channel.trim();
    if channel.is_empty() {
        return text;
    }
    match Regex::new(&format!(r"(?i)\b{}\b", regex::escape(channel))) {
        Ok(re) => re.replace_all(&text, "<channel>").into_owned(),
        Err(_) => text,
    }
}

/// Zip the log files of `dir` and the `extra` files (name, text) into `dest`, all redacted;
/// returns how many log files went in.
///
/// # Errors
/// When a log file cannot be read or the zip cannot be written.
pub fn export(
    dir: &Path,
    dest: &Path,
    extra: &[(&str, String)],
    channel: &str,
) -> io::Result<usize> {
    let files = log_files(dir)?;
    let mut zip = zip::ZipWriter::new(std::fs::File::create(dest)?);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for path in &files {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let text = String::from_utf8_lossy(&std::fs::read(path)?).into_owned();
        zip.start_file(name, options).map_err(io::Error::other)?;
        zip.write_all(redact_channel(&text, channel).as_bytes())?;
    }
    for (name, text) in extra {
        zip.start_file(*name, options).map_err(io::Error::other)?;
        zip.write_all(redact_channel(text, channel).as_bytes())?;
    }
    zip.finish().map_err(io::Error::other)?;
    Ok(files.len())
}

#[cfg(test)]
mod tests;
