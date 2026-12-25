use std::io::Write;

use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;

const BODY: &[u8] = b"0123456789abcdefghij";

fn asset(url: String, body: &[u8], unpack: Unpack) -> Asset {
    Asset {
        id: "thing",
        version: "1.0",
        url,
        sha256: Box::leak(hex(&Sha256::digest(body)).into_boxed_str()),
        size: body.len() as u64,
        unpack,
        repo: None,
    }
}

fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut buf = std::io::Cursor::new(Vec::new());
    let mut w = zip::ZipWriter::new(&mut buf);
    for (name, data) in entries {
        w.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        w.write_all(data).unwrap();
    }
    w.finish().unwrap();
    buf.into_inner()
}

#[tokio::test]
async fn a_file_is_downloaded_verified_and_recorded() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/m.bin"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(BODY))
        .mount(&server)
        .await;
    let tmp = tempfile::tempdir().unwrap();
    let tools = Tools::new(tmp.path().join("tools"));
    let a = asset(
        format!("{}/m.bin", server.uri()),
        BODY,
        Unpack::File("model.bin"),
    );
    assert_eq!(tools.missing(std::slice::from_ref(&a)).len(), 1);

    let seen = std::sync::Mutex::new(Vec::new());
    tools
        .install(&a, &|done, total| seen.lock().unwrap().push((done, total)))
        .await
        .unwrap();
    assert_eq!(std::fs::read(tools.dir.join("model.bin")).unwrap(), BODY);
    assert_eq!(seen.lock().unwrap().last(), Some(&(20, 20)));
    assert!(!tools.dir.join("thing.part").exists());
    assert_eq!(
        tools.installed().0.get("thing").map(String::as_str),
        Some("1.0")
    );
    assert_eq!(
        tools.missing(std::slice::from_ref(&a)),
        Vec::<&Asset>::new()
    );
    // A deleted file counts as missing again, as does a new pinned version.
    let newer = Asset {
        version: "1.1",
        ..a.clone()
    };
    assert_eq!(tools.missing(std::slice::from_ref(&newer)).len(), 1);
    std::fs::remove_file(tools.dir.join("model.bin")).unwrap();
    assert_eq!(tools.missing(std::slice::from_ref(&a)).len(), 1);
}

#[tokio::test]
async fn a_checksum_mismatch_deletes_the_download() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(b"0123456789abcdefghiX".as_slice()))
        .mount(&server)
        .await;
    let tmp = tempfile::tempdir().unwrap();
    let tools = Tools::new(tmp.path().to_owned());
    let a = asset(
        format!("{}/m.bin", server.uri()),
        BODY,
        Unpack::File("model.bin"),
    );
    let err = tools.install(&a, &|_, _| {}).await.unwrap_err();
    assert!(matches!(err, ToolError::Checksum(_)), "{err}");
    assert!(!tmp.path().join("thing.part").exists());
    assert!(!tmp.path().join("model.bin").exists());
    assert_eq!(tools.installed(), Installed::default());
}

#[tokio::test]
async fn an_oversized_download_is_stopped() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes([BODY, b"more"].concat()))
        .mount(&server)
        .await;
    let tmp = tempfile::tempdir().unwrap();
    let tools = Tools::new(tmp.path().to_owned());
    let a = asset(
        format!("{}/m.bin", server.uri()),
        BODY,
        Unpack::File("model.bin"),
    );
    assert!(matches!(
        tools.install(&a, &|_, _| {}).await,
        Err(ToolError::Checksum(_))
    ));
    assert!(!tmp.path().join("thing.part").exists());
}

#[tokio::test]
async fn an_interrupted_download_resumes_with_a_range_request() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(header("range", "bytes=8-"))
        .respond_with(ResponseTemplate::new(206).set_body_bytes(&BODY[8..]))
        .expect(1)
        .mount(&server)
        .await;
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("thing.part"), &BODY[..8]).unwrap();
    let tools = Tools::new(tmp.path().to_owned());
    let a = asset(
        format!("{}/m.bin", server.uri()),
        BODY,
        Unpack::File("model.bin"),
    );
    let first = std::sync::Mutex::new(None);
    tools
        .install(&a, &|done, _| {
            first.lock().unwrap().get_or_insert(done);
        })
        .await
        .unwrap();
    assert_eq!(std::fs::read(tmp.path().join("model.bin")).unwrap(), BODY);
    assert_eq!(
        *first.lock().unwrap(),
        Some(20),
        "progress continues from the part already there"
    );
}

#[tokio::test]
async fn a_stalled_download_ends_and_keeps_what_it_has() {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/m.bin", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let _ = socket.read(&mut [0; 1024]).await;
        let half = b"HTTP/1.1 200 OK\r\nContent-Length: 20\r\n\r\n0123456789";
        socket.write_all(half).await.unwrap();
        std::future::pending::<()>().await; // the connection stays open, but nothing comes
    });
    let tmp = tempfile::tempdir().unwrap();
    let tools =
        Tools::with_read_timeout(tmp.path().to_owned(), std::time::Duration::from_millis(300));
    let a = asset(url, BODY, Unpack::File("model.bin"));
    let err = tools.install(&a, &|_, _| {}).await.unwrap_err();
    assert!(err.to_string().contains("connection was lost"), "{err}");
    let part = std::fs::read(tmp.path().join("thing.part")).unwrap();
    assert_eq!(part, b"0123456789", "the next try resumes here");
    server.abort();
}

#[tokio::test]
async fn a_server_without_range_support_restarts_cleanly() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(BODY))
        .mount(&server)
        .await;
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("thing.part"), b"garbage!").unwrap();
    let tools = Tools::new(tmp.path().to_owned());
    let a = asset(
        format!("{}/m.bin", server.uri()),
        BODY,
        Unpack::File("model.bin"),
    );
    tools.install(&a, &|_, _| {}).await.unwrap();
    assert_eq!(std::fs::read(tmp.path().join("model.bin")).unwrap(), BODY);
}

#[tokio::test]
async fn zips_unpack_only_the_named_files_flat() {
    let zip = zip_of(&[
        ("ffmpeg-9.1/bin/ffmpeg.exe", b"ff"),
        ("ffmpeg-9.1/bin/ffplay.exe", b"unused"),
        ("ffmpeg-9.1/LICENSE", b"GPL"),
        ("../escape.exe", b"evil"),
    ]);
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(zip.clone()))
        .mount(&server)
        .await;
    let tmp = tempfile::tempdir().unwrap();
    let tools = Tools::new(tmp.path().join("tools"));
    let a = asset(
        format!("{}/f.zip", server.uri()),
        &zip,
        Unpack::Zip(&["ffmpeg.exe", "LICENSE"]),
    );
    tools.install(&a, &|_, _| {}).await.unwrap();
    let mut files: Vec<_> = std::fs::read_dir(&tools.dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    files.sort();
    assert_eq!(files, ["LICENSE", "ffmpeg.exe", "tools.json"]);
    assert!(!tmp.path().join("escape.exe").exists());

    // A required file the archive lacks fails the install and records nothing.
    let b = Asset {
        id: "other",
        ..asset(
            format!("{}/f.zip", server.uri()),
            &zip,
            Unpack::Zip(&["ffprobe.exe"]),
        )
    };
    let err = tools.install(&b, &|_, _| {}).await.unwrap_err();
    assert!(err.to_string().contains("ffprobe.exe is missing"), "{err}");
    assert!(!tools.installed().0.contains_key("other"));
}

#[test]
fn pinned_assets_are_complete() {
    let assets = pinned();
    let ids: Vec<_> = assets.iter().map(|a| a.id).collect();
    if cfg!(windows) {
        assert_eq!(ids, ["ffmpeg", "twitch-downloader", "yunet", "rnnoise"]);
    } else if cfg!(any(target_os = "macos", target_os = "linux")) {
        // ffmpeg comes from PATH there.
        assert_eq!(ids, ["twitch-downloader", "yunet", "rnnoise"]);
    }
    for a in &assets {
        assert!(a.url.starts_with("https://"), "{}", a.id);
        assert_eq!(a.sha256.len(), 64, "{}", a.id);
        assert!(a.size > 0, "{}", a.id);
    }
}

const FILTERS: &str = " TS arnndn            A->A       Reduce noise
 .. sidechaincompress AA->A      Sidechain compressor.
 .. ass               V->V       Render ASS subtitles
";

#[test]
fn ffmpeg_needs_version_6_and_the_filters() {
    let v = |s: &str| {
        format!("ffmpeg version {s} Copyright (c) 2000-2026 the FFmpeg developers\nbuilt with gcc")
    };
    assert_eq!(
        check_ffmpeg(&v("9.1-essentials_build-www.gyan.dev"), FILTERS),
        Ok("9.1-essentials_build-www.gyan.dev".into())
    );
    assert_eq!(check_ffmpeg(&v("6.0"), FILTERS), Ok("6.0".into()));
    assert!(
        check_ffmpeg(&v("N-121938-g2456a39581-20251130"), FILTERS).is_ok(),
        "git builds"
    );
    assert!(
        check_ffmpeg(&v("n7.1.1"), FILTERS).is_ok(),
        "distribution tags"
    );
    assert_eq!(
        check_ffmpeg(&v("5.1.2"), FILTERS),
        Err(FfmpegProblem::TooOld {
            version: "5.1.2".into()
        })
    );
    assert_eq!(
        check_ffmpeg(&v("7.0"), " .. ass  V->V  x\n"),
        Err(FfmpegProblem::MissingFilters {
            filters: vec!["arnndn".into(), "sidechaincompress".into()]
        })
    );
    assert_eq!(
        check_ffmpeg("bash: ffmpeg: not found", FILTERS),
        Err(FfmpegProblem::NotFound)
    );
}

#[tokio::test]
async fn a_missing_ffmpeg_is_reported() {
    let platform = crate::platform::current();
    let r = probe_ffmpeg(Path::new("Z:/does/not/exist/ffmpeg.exe"), platform.as_ref()).await;
    assert_eq!(r, Err(FfmpegProblem::NotFound));
}

#[tokio::test]
async fn the_update_check_compares_the_latest_tag() {
    let server = MockServer::start().await;
    Mock::given(path("/repos/lay295/TwitchDownloader/releases/latest"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(serde_json::json!({"tag_name": "1.57.0", "assets": []})),
        )
        .mount(&server)
        .await;
    Mock::given(path("/repos/GyanD/codexffmpeg/releases/latest"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({"tag_name": "v9.1"})),
        )
        .mount(&server)
        .await;
    let http = reqwest::Client::new();
    let api = server.uri();
    assert_eq!(
        newer_release(&http, &api, "lay295/TwitchDownloader", "1.56.6").await,
        Ok(Some("1.57.0".into()))
    );
    assert_eq!(
        newer_release(&http, &api, "GyanD/codexffmpeg", "9.1").await,
        Ok(None)
    );
    assert!(
        newer_release(&http, &api, "nobody/nothing", "1")
            .await
            .is_err()
    );
}

/// Run with `cargo test real_tools -- --ignored --nocapture`: downloads every pinned asset (about
/// 160 MB on Windows, 37 MB on macOS), checks that `TwitchDownloaderCLI` starts and, on Windows,
/// that the downloaded ffmpeg has the required filters.
#[tokio::test]
#[ignore = "downloads from GitHub"]
async fn real_tools_download() {
    let tmp = tempfile::tempdir().unwrap();
    let tools = Tools::new(tmp.path().to_owned());
    let assets = pinned();
    for a in &assets {
        let start = std::time::Instant::now();
        tools.install(a, &|_, _| {}).await.unwrap();
        println!("{} {} in {:?}", a.id, a.version, start.elapsed());
    }
    assert_eq!(tools.missing(&assets), Vec::<&Asset>::new());
    let platform = crate::platform::current();
    if cfg!(windows) {
        let ffmpeg = probe_ffmpeg(&binary(tmp.path(), "ffmpeg"), platform.as_ref()).await;
        println!("downloaded ffmpeg: {ffmpeg:?}");
        assert!(ffmpeg.is_ok());
    }
    // The downloaded binary starts (executable bit, no quarantine).
    let tdl = std::process::Command::new(binary(tmp.path(), "TwitchDownloaderCLI"))
        .arg("--version")
        .output()
        .unwrap();
    // Exits with 1 even for --version, so the printed version is the proof that it runs.
    let out = String::from_utf8_lossy(&tdl.stdout) + String::from_utf8_lossy(&tdl.stderr);
    assert!(out.contains("TwitchDownloaderCLI 1.56.6"), "{out}");
    println!(
        "system ffmpeg: {:?}",
        probe_ffmpeg(Path::new("ffmpeg"), platform.as_ref()).await
    );
}
