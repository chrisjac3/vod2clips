use std::fmt::Write as _;
use std::io::Read as _;
use std::time::Instant;

use super::*;

const TOKEN: &str = "abcdefghij0123456789klmnopqrst";

#[test]
fn redaction_removes_tokens_mail_addresses_and_user_names() {
    let text = format!(
        "2026-12-10T10:00:00Z  INFO twitch: token {TOKEN} refreshed\n\
         Authorization: Bearer {TOKEN}\n\
         {{\"access_token\":\"{TOKEN}\",\"refresh_token\": \"r3fr35h\",\"expires_in\":14400}}\n\
         client_secret=s3cr3t&grant_type=refresh\n\
         oauth:{TOKEN}\n\
         contact streamer.name+tag@example.co.uk now\n\
         reading C:\\Users\\Max Mustermann\\AppData\\Local\\VOD2Clips\\run\\config.json\n\
         and C:/Users/maxm/Videos and /home/maxm/x and /Users/maxm/y\n\
         input_tokens=1234 output_tokens=56 vod 2599999999"
    );
    let out = redact(&text);
    for secret in [
        TOKEN,
        "r3fr35h",
        "s3cr3t",
        "streamer.name",
        "example.co.uk",
        "Max Mustermann",
        "maxm",
    ] {
        assert!(!out.contains(secret), "{secret} left in:\n{out}");
    }
    for kept in [
        "\"expires_in\":14400",
        "grant_type=refresh",
        r"C:\Users\<user>\AppData\Local\VOD2Clips",
        "C:/Users/<user>/Videos",
        "/home/<user>/x",
        "/Users/<user>/y",
        "<email>",
        "input_tokens=1234 output_tokens=56 vod 2599999999",
        "Authorization: Bearer <redacted>",
    ] {
        assert!(out.contains(kept), "{kept} missing in:\n{out}");
    }
}

#[test]
fn levels_come_from_tracing_and_python_lines_and_carry_over() {
    let mut logs = Logs::default();
    logs.push_file(
        "app.log",
        "2026-12-10T10:00:00Z  INFO a: started\n\
         2026-12-10T10:00:01Z ERROR a: failed\n\
         \x20  at frame 1\n\
         2026-12-10 10:00:02 [WARNING] core: slow\n\
         plain line",
    );
    let levels: Vec<_> = logs.lines.iter().map(|l| l.level).collect();
    assert_eq!(
        levels,
        [
            Some(Level::Info),
            Some(Level::Error),
            Some(Level::Error),
            Some(Level::Warn),
            Some(Level::Warn)
        ]
    );
    let (lines, total) = logs.search("", Some(Level::Error), 10);
    assert_eq!(total, 2);
    assert_eq!(lines[1].text, "   at frame 1");
    let (lines, total) = logs.search("SLOW", None, 10);
    assert_eq!((total, lines[0].file.as_str()), (1, "app.log"));
}

#[test]
fn search_returns_the_newest_matches_up_to_the_limit() {
    let mut logs = Logs::default();
    logs.push_file(
        "a.log",
        &(0..10).fold(String::new(), |mut s, i| {
            let _ = writeln!(s, "INFO line {i}");
            s
        }),
    );
    let (lines, total) = logs.search("line", None, 3);
    assert_eq!(total, 10);
    let texts: Vec<_> = lines.iter().map(|l| l.text.as_str()).collect();
    assert_eq!(texts, ["INFO line 7", "INFO line 8", "INFO line 9"]);
}

#[test]
fn searching_100k_lines_is_fast() {
    let mut logs = Logs::default();
    let text = (0..100_000).fold(String::new(), |mut s, i| {
        let _ = writeln!(
            s,
            "2026-12-10T10:00:00Z  INFO vod2clips_lib::jobs: progress vod 2599999999 stage render pct {i}"
        );
        s
    });
    logs.push_file("app.log", &text);
    assert_eq!(logs.len(), 100_000);
    let started = Instant::now();
    let (_, total) = logs.search("PCT 99999", Some(Level::Info), 500);
    let (_, all) = logs.search("nothing like this", None, 500);
    let elapsed = started.elapsed();
    assert_eq!((total, all), (1, 0));
    // two searches; the criterion is < 200 ms for one, even in a debug build
    assert!(elapsed.as_millis() < 400, "took {elapsed:?}");
}

#[test]
fn export_writes_redacted_logs_into_a_zip() {
    let dir = tempfile::tempdir().unwrap();
    let logs = dir.path().join("logs");
    std::fs::create_dir(&logs).unwrap();
    std::fs::write(
        logs.join("app.2026-12-10.log"),
        format!("INFO token={TOKEN}\n"),
    )
    .unwrap();
    std::fs::write(
        logs.join("core.log"),
        "INFO mail a@b.de\nINFO https://www.twitch.tv/dozytv/videos\n",
    )
    .unwrap();
    std::fs::write(logs.join("notes.txt"), "not a log").unwrap();
    let dest = dir.path().join("out.zip");
    let config = r#"{"channel": "DozyTV", "output_dir": "/Users/chris/Videos"}"#.to_owned();
    let extra = [("config.json", config), ("system.json", "{}".to_owned())];
    assert_eq!(export(&logs, &dest, &extra, "DozyTV").unwrap(), 2);

    let mut zip = zip::ZipArchive::new(std::fs::File::open(&dest).unwrap()).unwrap();
    let mut names: Vec<String> = (0..zip.len())
        .map(|i| zip.by_index(i).unwrap().name().unwrap().into_owned())
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            "app.2026-12-10.log",
            "config.json",
            "core.log",
            "system.json"
        ]
    );
    for (name, secret) in [
        ("config.json", "DozyTV"),
        ("config.json", "chris"),
        ("core.log", "dozytv"),
    ] {
        let mut text = String::new();
        zip.by_name(name)
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        assert!(!text.contains(secret), "{name} still has {secret}: {text}");
        assert!(
            text.contains("<channel>") || secret == "chris",
            "{name}: {text}"
        );
    }
    let mut text = String::new();
    zip.by_name("app.2026-12-10.log")
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    assert_eq!(text, "INFO token=<redacted>\n");
}

#[test]
fn a_missing_folder_has_no_logs() {
    let dir = tempfile::tempdir().unwrap();
    assert!(Logs::read(&dir.path().join("nope")).unwrap().is_empty());
}
