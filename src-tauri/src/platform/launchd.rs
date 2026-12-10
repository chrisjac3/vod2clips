//! The daily check on macOS (#30, #37): a per-user launchd agent in `~/Library/LaunchAgents`.
//! A daily task gets `StartCalendarInterval`; autostart gets `RunAtLoad`. Agents run only while
//! the user is logged in, like the Windows task with `/it`.

use std::fmt::Write as _;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::Launch;

/// Prefix of every label: the app's bundle identifier.
const LABEL_PREFIX: &str = "io.github.chrisjac3.vod2clips";

/// When launchd starts the program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum When {
    Daily { hour: u8, minute: u8 },
    AtLogin,
}

/// `VOD2Clips daily check` → `io.github.chrisjac3.vod2clips.vod2clips-daily-check`.
#[must_use]
pub fn label(name: &str) -> String {
    let slug: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    format!("{LABEL_PREFIX}.{slug}")
}

/// `~/Library/LaunchAgents/<label>.plist`.
#[must_use]
pub fn agent_file(agents: &Path, name: &str) -> PathBuf {
    agents.join(format!("{}.plist", label(name)))
}

/// The per-user agents folder.
#[must_use]
pub fn agents_dir() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("HOME")?).join("Library/LaunchAgents"))
}

fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// The agent's property list.
#[must_use]
pub fn plist(name: &str, launch: &Launch, when: When) -> String {
    let mut args = format!(
        "\t\t<string>{}</string>\n",
        xml_escape(&launch.program.to_string_lossy())
    );
    for arg in &launch.args {
        let _ = writeln!(args, "\t\t<string>{}</string>", xml_escape(arg));
    }
    let start = match when {
        When::Daily { hour, minute } => format!(
            "\t<key>StartCalendarInterval</key>\n\t<dict>\n\t\t<key>Hour</key>\n\t\t<integer>{hour}</integer>\n\t\t<key>Minute</key>\n\t\t<integer>{minute}</integer>\n\t</dict>\n"
        ),
        When::AtLogin => "\t<key>RunAtLoad</key>\n\t<true/>\n".to_owned(),
    };
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n<dict>\n\
         \t<key>Label</key>\n\t<string>{}</string>\n\
         \t<key>ProgramArguments</key>\n\t<array>\n{args}\t</array>\n\
         {start}\
         \t<key>ProcessType</key>\n\t<string>Interactive</string>\n\
         </dict>\n</plist>\n",
        xml_escape(&label(name))
    )
}

/// The program and arguments of an agent file we wrote, as one command line.
#[must_use]
pub fn command_line(plist: &str) -> Option<String> {
    let array = plist.split("<key>ProgramArguments</key>").nth(1)?;
    let array = array.split("</array>").next()?;
    let parts: Vec<String> = array
        .split("<string>")
        .skip(1)
        .filter_map(|s| s.split("</string>").next())
        .map(|s| {
            s.replace("&quot;", "\"")
                .replace("&gt;", ">")
                .replace("&lt;", "<")
                .replace("&amp;", "&")
        })
        .collect();
    let (program, args) = parts.split_first()?;
    Some(
        Launch {
            program: PathBuf::from(program),
            args: args.to_vec(),
        }
        .command_line(),
    )
}

fn domain() -> String {
    // SAFETY: getuid cannot fail.
    #[allow(unsafe_code)]
    let uid = unsafe { libc::getuid() };
    format!("gui/{uid}")
}

fn launchctl(args: &[&str]) -> io::Result<std::process::ExitStatus> {
    Command::new("/bin/launchctl")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
}

/// Write the agent and load it; an older agent with the same label is replaced.
///
/// # Errors
/// When the file cannot be written or launchd refuses it.
pub fn install(agents: &Path, name: &str, launch: &Launch, when: When) -> io::Result<()> {
    std::fs::create_dir_all(agents)?;
    let file = agent_file(agents, name);
    let target = format!("{}/{}", domain(), label(name));
    let _ = launchctl(&["bootout", &target]); // not loaded yet is fine
    let tmp = file.with_extension("plist.tmp");
    std::fs::write(&tmp, plist(name, launch, when))?;
    std::fs::rename(&tmp, &file)?;
    let status = launchctl(&["bootstrap", &domain(), &file.to_string_lossy()])?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "launchctl bootstrap failed ({status})"
        )))
    }
}

/// Unload and delete the agent; a missing agent is not an error.
///
/// # Errors
/// When the file exists but cannot be deleted.
pub fn remove(agents: &Path, name: &str) -> io::Result<()> {
    let file = agent_file(agents, name);
    let _ = launchctl(&["bootout", &format!("{}/{}", domain(), label(name))]);
    match std::fs::remove_file(&file) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// The agent file's content when it is one with this schedule kind.
#[must_use]
pub fn read(agents: &Path, name: &str, at_login: bool) -> Option<String> {
    let text = std::fs::read_to_string(agent_file(agents, name)).ok()?;
    (text.contains("<key>RunAtLoad</key>") == at_login).then_some(text)
}

#[cfg(test)]
mod tests;
