use std::io::Write;
use std::sync::Mutex;

use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::platform;

fn zip_with(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, data) in entries {
        w.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        w.write_all(data).unwrap();
    }
    w.finish().unwrap().into_inner()
}

async fn serve(bytes: Vec<u8>) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/uv.zip"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(bytes))
        .mount(&server)
        .await;
    server
}

fn core_dir(root: &Path, lock: &str) -> PathBuf {
    let dir = root.join("core");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("uv.lock"), lock).unwrap();
    dir
}

#[tokio::test]
async fn downloads_verifies_and_extracts_uv_flat() {
    let zip = zip_with(&[
        (&format!("uv-x86_64-pc-windows-msvc/uv{EXE}"), b"uv-binary"),
        (
            &format!("uv-x86_64-pc-windows-msvc/uvx{EXE}"),
            b"uvx-binary",
        ),
        ("../evil.exe", b"nope"),
        ("README.md", b"docs"),
    ]);
    let sha256 = hex(&Sha256::digest(&zip));
    let server = serve(zip).await;
    let tmp = tempfile::tempdir().unwrap();
    let layout = Layout::new(tmp.path().join("runtime"));
    let platform = platform::current();
    let asset = UvAsset {
        url: format!("{}/uv.zip", server.uri()),
        sha256: sha256.to_uppercase(),
    };
    let installer = Installer::new(layout.clone(), Some(asset), platform.as_ref());
    let seen = Mutex::new(Vec::new());
    installer
        .download_uv(&|step, pct| seen.lock().unwrap().push((step, pct)))
        .await
        .unwrap();

    assert_eq!(std::fs::read(&layout.uv).unwrap(), b"uv-binary");
    let uv_dir = layout.uv.parent().unwrap();
    assert!(uv_dir.join(format!("uvx{EXE}")).is_file());
    for dir in [uv_dir, layout.root.as_path(), tmp.path()] {
        assert!(
            !dir.join("evil.exe").exists(),
            "`..` entry extracted to {}",
            dir.display()
        );
    }
    assert_eq!(
        seen.lock().unwrap().last(),
        Some(&(Step::DownloadUv, Some(100.0)))
    );
}

#[tokio::test]
async fn a_wrong_checksum_installs_nothing() {
    let server = serve(zip_with(&[("uv.exe", b"tampered")])).await;
    let tmp = tempfile::tempdir().unwrap();
    let layout = Layout::new(tmp.path().join("runtime"));
    let platform = platform::current();
    let asset = UvAsset {
        url: format!("{}/uv.zip", server.uri()),
        sha256: "00".repeat(32),
    };
    let installer = Installer::new(layout.clone(), Some(asset), platform.as_ref());
    let err = installer.download_uv(&|_, _| {}).await.unwrap_err();
    assert!(matches!(err, RuntimeError::Checksum), "{err}");
    assert!(!layout.uv.exists());
}

#[tokio::test]
async fn no_build_for_this_os_is_reported() {
    let tmp = tempfile::tempdir().unwrap();
    let platform = platform::current();
    let installer = Installer::new(Layout::new(tmp.path().join("rt")), None, platform.as_ref());
    let core = core_dir(tmp.path(), "lock");
    let err = installer
        .install(&core, false, &|_, _| {})
        .await
        .unwrap_err();
    assert!(matches!(err, RuntimeError::Unsupported), "{err}");
}

#[test]
fn state_follows_the_manifest() {
    let tmp = tempfile::tempdir().unwrap();
    let layout = Layout::new(tmp.path().to_path_buf());
    assert_eq!(state(&layout, "h1", false), RuntimeState::Missing);

    let write = |m: &Manifest| {
        std::fs::write(layout.manifest_path(), serde_json::to_vec(m).unwrap()).unwrap();
    };
    let manifest = Manifest {
        uv_version: UV_VERSION.into(),
        python_version: PYTHON_VERSION.into(),
        lock_hash: "h1".into(),
        cuda: false,
    };
    write(&manifest);
    assert_eq!(
        state(&layout, "h1", false),
        RuntimeState::Missing,
        "files are gone"
    );

    std::fs::create_dir_all(layout.uv.parent().unwrap()).unwrap();
    std::fs::write(&layout.uv, "").unwrap();
    std::fs::create_dir_all(layout.core_exe().parent().unwrap()).unwrap();
    std::fs::write(layout.core_exe(), "").unwrap();
    assert_eq!(state(&layout, "h1", false), RuntimeState::Ready);
    assert!(
        matches!(state(&layout, "h2", false), RuntimeState::Outdated { reason } if reason.contains("core was updated"))
    );
    assert!(
        matches!(state(&layout, "h1", true), RuntimeState::Outdated { reason } if reason.contains("NVIDIA"))
    );
    write(&Manifest {
        uv_version: "0.0.1".into(),
        ..manifest
    });
    assert!(
        matches!(state(&layout, "h1", false), RuntimeState::Outdated { reason } if reason.contains("uv"))
    );
}

#[test]
fn core_env_isolates_python_without_touching_path() {
    let layout = Layout::new(PathBuf::from("rt"));
    let keys: Vec<_> = layout
        .core_env()
        .into_iter()
        .map(|(k, _)| k.into_string().unwrap())
        .collect();
    assert_eq!(
        keys,
        [
            "UV_NO_CONFIG",
            "PYTHONNOUSERSITE",
            "PYTHONUTF8",
            "PYTHONIOENCODING",
            "PYTHONHOME",
            "PYTHONPATH"
        ]
    );
    // Another program's Python folder must not reach ours: empty counts as not set
    let foreign = layout
        .core_env()
        .into_iter()
        .filter(|(k, _)| k == "PYTHONHOME" || k == "PYTHONPATH");
    assert!(foreign.into_iter().all(|(_, v)| v.is_empty()));
    let uv_keys: Vec<_> = layout
        .uv_env()
        .into_iter()
        .map(|(k, _)| k.into_string().unwrap())
        .collect();
    assert!(!uv_keys.contains(&"PATH".to_owned()));
    assert!(uv_keys.contains(&"UV_PYTHON_INSTALL_DIR".to_owned()));
}

/// A fake uv that logs `args|python dir|venv|UV_NO_CONFIG|PYTHONNOUSERSITE` per call and creates
/// the core entry point on `sync`; with `fail_sync` the sync fails like a resolver error.
#[cfg(windows)]
fn fake_uv(dir: &Path, fail_sync: bool) -> PathBuf {
    let on_sync = if fail_sync {
        "(echo error: no solution for the locked requirements 1>&2& exit /b 2)"
    } else {
        "(mkdir \"%UV_PROJECT_ENVIRONMENT%\\Scripts\" 2>nul& type nul > \"%UV_PROJECT_ENVIRONMENT%\\Scripts\\vod2clips-core.exe\")"
    };
    let script = format!(
        "@echo off\r\n\
         echo %*^|%UV_PYTHON_INSTALL_DIR%^|%UV_PROJECT_ENVIRONMENT%^|%UV_NO_CONFIG%^|%PYTHONNOUSERSITE%^|>>\"%~dp0calls.log\"\r\n\
         echo working... 1>&2\r\n\
         if \"%1\"==\"sync\" {on_sync}\r\n\
         exit /b 0\r\n"
    );
    std::fs::create_dir_all(dir).unwrap();
    let uv = dir.join("uv.cmd");
    std::fs::write(&uv, script).unwrap();
    uv
}

#[cfg(windows)]
fn calls(uv: &Path) -> Vec<Vec<String>> {
    std::fs::read_to_string(uv.with_file_name("calls.log"))
        .unwrap()
        .lines()
        // Each line ends with `|` so cmd does not read a trailing digit as `1>>` (a redirect).
        // Quotes are dropped: Rust quotes .cmd arguments with characters like `~` (`RUNNER~1`).
        .map(|l| {
            l.trim_end()
                .trim_end_matches('|')
                .split('|')
                .map(|p| p.trim().replace('"', ""))
                .collect()
        })
        .collect()
}

#[cfg(windows)]
#[tokio::test]
async fn install_runs_uv_inside_the_runtime_folder_and_writes_the_manifest() {
    let tmp = tempfile::tempdir().unwrap();
    let core = core_dir(tmp.path(), "lock v1");
    let mut layout = Layout::new(tmp.path().join("rt"));
    layout.uv = fake_uv(&layout.root.join("uv"), false);
    let platform = platform::current();
    let installer = Installer::new(layout.clone(), None, platform.as_ref()); // uv present: no download
    let steps = Mutex::new(Vec::new());
    let manifest = installer
        .install(&core, true, &|s, _| steps.lock().unwrap().push(s))
        .await
        .unwrap();

    assert_eq!(
        *steps.lock().unwrap(),
        [Step::InstallPython, Step::SyncPackages]
    );
    let log = calls(&layout.uv);
    let python = layout.root.join("python").display().to_string();
    let venv = layout.venv().display().to_string();
    assert_eq!(
        log[0],
        [
            format!("python install {PYTHON_VERSION} --no-bin --no-registry"),
            python.clone(),
            venv.clone(),
            "1".into(),
            "1".into()
        ]
    );
    assert_eq!(
        log[1][0],
        format!(
            "sync --frozen --no-dev --no-editable --reinstall-package vod2clips-core --project {} --extra cuda",
            core.display()
        )
    );
    assert_eq!(log[1][1..], [python, venv, "1".into(), "1".into()]);
    assert_eq!(
        manifest,
        Manifest {
            uv_version: UV_VERSION.into(),
            python_version: PYTHON_VERSION.into(),
            lock_hash: lock_hash(&core).unwrap(),
            cuda: true,
        }
    );
    assert_eq!(
        state(&layout, &manifest.lock_hash, true),
        RuntimeState::Ready
    );

    // Without a GPU the extra is left out.
    installer.install(&core, false, &|_, _| {}).await.unwrap();
    assert!(!calls(&layout.uv)[3][0].contains("cuda"));
}

#[cfg(windows)]
#[tokio::test]
async fn a_failed_sync_leaves_the_runtime_missing_with_uv_output() {
    let tmp = tempfile::tempdir().unwrap();
    let core = core_dir(tmp.path(), "lock");
    let mut layout = Layout::new(tmp.path().join("rt"));
    layout.uv = fake_uv(&layout.root.join("uv"), true);
    let platform = platform::current();
    let installer = Installer::new(layout.clone(), None, platform.as_ref());
    let err = installer
        .install(&core, false, &|_, _| {})
        .await
        .unwrap_err();
    let RuntimeError::Uv {
        step: Step::SyncPackages,
        detail,
    } = &err
    else {
        panic!("{err}")
    };
    assert!(detail.contains("no solution"), "{detail}");
    assert_eq!(
        state(&layout, &lock_hash(&core).unwrap(), false),
        RuntimeState::Missing
    );
}

#[cfg(windows)]
#[tokio::test]
async fn repair_starts_from_an_empty_folder() {
    let tmp = tempfile::tempdir().unwrap();
    let core = core_dir(tmp.path(), "lock");
    let mut layout = Layout::new(tmp.path().join("rt"));
    let stale = layout.root.join("venv").join("stale.txt");
    std::fs::create_dir_all(stale.parent().unwrap()).unwrap();
    std::fs::write(&stale, "old").unwrap();
    // The fake uv lives outside the runtime folder, like a download that repair fetches again.
    layout.uv = fake_uv(&tmp.path().join("fake"), false);
    let platform = platform::current();
    let installer = Installer::new(layout.clone(), None, platform.as_ref());
    installer.repair(&core, false, &|_, _| {}).await.unwrap();
    assert!(!stale.exists());
    assert!(layout.core_exe().is_file());
}

/// The real thing, from GitHub and `PyPI` into a temp folder (about 500 MB, a few minutes).
/// Run with `cargo test real_runtime -- --ignored --nocapture`; set `VOD2CLIPS_CORE_DIR` to
/// install from the bundled copy (`target/debug/core`) instead of the source tree.
#[tokio::test]
#[ignore = "downloads uv, Python and the core's dependencies"]
async fn real_runtime_install() {
    let tmp = tempfile::tempdir().unwrap();
    let layout = Layout::new(tmp.path().join("runtime"));
    // VOD2CLIPS_CORE_DIR checks a bundled copy, e.g. target/debug/core.
    let core = std::env::var_os("VOD2CLIPS_CORE_DIR").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../core"),
        PathBuf::from,
    );
    let platform = platform::current();
    let installer = Installer::new(layout.clone(), UvAsset::pinned(), platform.as_ref());
    let before = system_python_traces();
    let start = std::time::Instant::now();
    let manifest = installer
        .install(&core, false, &|s, p| {
            if p.is_none() {
                println!("{s:?}");
            }
        })
        .await
        .unwrap();
    println!("installed in {:?}: {manifest:?}", start.elapsed());
    assert_eq!(
        system_python_traces(),
        before,
        "the install changed the user's bin folder or registry"
    );
    assert_eq!(
        state(&layout, &lock_hash(&core).unwrap(), false),
        RuntimeState::Ready
    );
    let out = std::process::Command::new(layout.core_exe())
        .arg("--help")
        .envs(layout.core_env())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    println!(
        "{}",
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .next()
            .unwrap_or_default()
    );
}

/// What other programs see of Python outside the runtime folder: the user's `~/.local/bin` and the
/// PEP 514 registry entries.
fn system_python_traces() -> (Vec<String>, String) {
    let home =
        std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    let mut bin: Vec<String> = home
        .and_then(|h| std::fs::read_dir(h.join(".local").join("bin")).ok())
        .map(|dir| {
            dir.filter_map(Result::ok)
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    bin.sort();
    let registry = if cfg!(windows) {
        let out = std::process::Command::new("reg")
            .args(["query", r"HKCU\Software\Python", "/s"])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    } else {
        String::new()
    };
    (bin, registry)
}

#[cfg(unix)]
#[test]
fn the_uv_tar_gz_is_extracted_flat_and_executable() {
    use std::os::unix::fs::PermissionsExt as _;
    let mut tar = tar::Builder::new(Vec::new());
    for (name, data) in [
        ("uv-aarch64-apple-darwin/uv", &b"uv-binary"[..]),
        ("uv-aarch64-apple-darwin/uvx", b"uvx-binary"),
        ("uv-aarch64-apple-darwin/README.md", b"docs"),
    ] {
        let mut header = tar::Header::new_gnu();
        header.set_size(data.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        tar.append_data(&mut header, name, data).unwrap();
    }
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    std::io::Write::write_all(&mut gz, &tar.into_inner().unwrap()).unwrap();
    let bytes = gz.finish().unwrap();

    let tmp = tempfile::tempdir().unwrap();
    extract_binaries(&bytes, tmp.path()).unwrap();
    assert_eq!(std::fs::read(tmp.path().join("uv")).unwrap(), b"uv-binary");
    let mode = std::fs::metadata(tmp.path().join("uvx"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o111, 0o111, "executable");
    assert!(!tmp.path().join("README.md").exists());
}

#[test]
fn uv_is_pinned_where_there_is_a_build() {
    let asset = UvAsset::pinned();
    if cfg!(any(
        all(windows, target_arch = "x86_64"),
        all(
            any(target_os = "macos", target_os = "linux"),
            any(target_arch = "aarch64", target_arch = "x86_64")
        )
    )) {
        let asset = asset.unwrap();
        assert!(asset.url.contains(UV_VERSION));
        assert_eq!(asset.sha256.len(), 64);
    } else {
        assert!(asset.is_none());
    }
}

#[test]
fn a_changed_core_source_needs_a_new_install() {
    let tmp = tempfile::tempdir().unwrap();
    let core = core_dir(tmp.path(), "lock");
    let src = core.join("src").join("vod2clips_core");
    std::fs::create_dir_all(src.join("__pycache__")).unwrap();
    std::fs::write(src.join("main.py"), "v1").unwrap();
    let before = lock_hash(&core).unwrap();
    std::fs::write(src.join("__pycache__").join("main.pyc"), "cache").unwrap();
    assert_eq!(lock_hash(&core).unwrap(), before, "caches do not count");
    std::fs::write(src.join("main.py"), "v2").unwrap();
    assert_ne!(lock_hash(&core).unwrap(), before);
}
