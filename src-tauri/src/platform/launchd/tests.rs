use super::*;

fn launch(program: &str, args: &[&str]) -> Launch {
    Launch {
        program: PathBuf::from(program),
        args: args.iter().map(|a| (*a).to_owned()).collect(),
    }
}

fn lint(text: &str) {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("agent.plist");
    std::fs::write(&file, text).unwrap();
    let out = Command::new("/usr/bin/plutil")
        .arg("-lint")
        .arg(&file)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
}

#[test]
fn labels_are_reverse_dns_without_spaces() {
    assert_eq!(
        label("VOD2Clips daily check"),
        "io.github.chrisjac3.vod2clips.vod2clips-daily-check"
    );
    assert_eq!(
        label("VOD2Clips"),
        "io.github.chrisjac3.vod2clips.vod2clips"
    );
    assert!(
        agent_file(Path::new("/a"), "VOD2Clips")
            .ends_with("io.github.chrisjac3.vod2clips.vod2clips.plist")
    );
}

#[test]
fn a_daily_agent_is_a_valid_plist_with_the_time() {
    let text = plist(
        "VOD2Clips daily check",
        &launch(
            "/Applications/VOD2Clips.app/Contents/MacOS/vod2clips",
            &["--check"],
        ),
        When::Daily { hour: 6, minute: 5 },
    );
    lint(&text);
    assert!(text.contains("<key>Hour</key>\n\t\t<integer>6</integer>"));
    assert!(text.contains("<key>Minute</key>\n\t\t<integer>5</integer>"));
    assert!(!text.contains("RunAtLoad"));
    assert_eq!(
        command_line(&text).unwrap(),
        "\"/Applications/VOD2Clips.app/Contents/MacOS/vod2clips\" --check"
    );
}

#[test]
fn an_autostart_agent_runs_at_login_and_escapes_paths() {
    let text = plist(
        "VOD2Clips",
        &launch("/Users/a & b/<x>/vod2clips", &["--autostart"]),
        When::AtLogin,
    );
    lint(&text);
    assert!(text.contains("<key>RunAtLoad</key>\n\t<true/>"));
    assert!(text.contains("a &amp; b/&lt;x&gt;"));
    assert_eq!(
        command_line(&text).unwrap(),
        "\"/Users/a & b/<x>/vod2clips\" --autostart"
    );
}

#[test]
fn read_tells_the_kinds_apart_and_remove_tolerates_missing_agents() {
    let tmp = tempfile::tempdir().unwrap();
    let file = agent_file(tmp.path(), "VOD2Clips");
    std::fs::write(&file, plist("VOD2Clips", &launch("/x", &[]), When::AtLogin)).unwrap();
    assert!(read(tmp.path(), "VOD2Clips", true).is_some());
    assert!(read(tmp.path(), "VOD2Clips", false).is_none());
    assert!(read(tmp.path(), "other", true).is_none());
    remove(tmp.path(), "VOD2Clips").unwrap();
    assert!(!file.exists());
    remove(tmp.path(), "VOD2Clips").unwrap();
}

/// Registers a real agent for `/usr/bin/true` with launchd, then removes it again.
#[test]
#[ignore = "changes the user's launchd agents"]
fn a_real_agent_is_loaded_and_removed() {
    let tmp = tempfile::tempdir().unwrap();
    let name = "VOD2Clips test agent";
    install(
        tmp.path(),
        name,
        &launch("/usr/bin/true", &[]),
        When::Daily {
            hour: 3,
            minute: 17,
        },
    )
    .unwrap();
    let target = format!("{}/{}", domain(), label(name));
    assert!(launchctl(&["print", &target]).unwrap().success(), "loaded");
    remove(tmp.path(), name).unwrap();
    assert!(
        !launchctl(&["print", &target]).unwrap().success(),
        "unloaded"
    );
    assert!(!agent_file(tmp.path(), name).exists());
}
