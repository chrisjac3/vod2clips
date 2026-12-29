//! Clips gallery: the finished clips, their thumbnails, and opening them in the file manager.
//! Video files are played through the asset protocol, whose scope is only the output folder.

use std::path::{Path, PathBuf};

use base64::Engine as _;
use serde::Serialize;
use sha2::{Digest, Sha256};

use super::{DbState, setup};
use crate::db::{Clip, ClipSource};
use crate::platform::{self, Editor, Platform};
use crate::tools;

#[derive(Debug, Serialize)]
#[allow(clippy::struct_excessive_bools)] // independent facts for the UI
pub struct ClipView {
    #[serde(flatten)]
    clip: Clip,
    /// A VOD highlight or a Twitch clip (#136); Twitch clips cannot be shortened or extended.
    source: ClipSource,
    /// Title of its VOD; none for other sources and VODs that are no longer known.
    vod_title: Option<String>,
    /// On TikTok, or marked by the user as posted elsewhere (#477).
    posted: bool,
    /// Whether the files are still there (the user may have moved or deleted them).
    clean_exists: bool,
    music_exists: bool,
    /// The version the AI edited, if there is one (ADR 0013).
    ai_file: Option<PathBuf>,
    /// That version can be changed (#474): its plan was kept.
    ai_plan: bool,
    /// The clip's Resolve package folder, if one was exported.
    resolve_dir: Option<PathBuf>,
    /// The package has a timeline for Premiere; packages from before #194 have none.
    premiere: bool,
}

fn exists(file: Option<&String>) -> bool {
    file.is_some_and(|f| Path::new(f).is_file())
}

/// `<VOD folder>\resolve\<clip name>` next to `ohne_musik` / `mit_musik`.
fn resolve_dir(clip: &Clip) -> Option<PathBuf> {
    let file = Path::new(clip.clean_file.as_ref().or(clip.music_file.as_ref())?);
    let dir = file
        .parent()?
        .parent()?
        .join("resolve")
        .join(file.file_stem()?);
    dir.is_dir().then_some(dir)
}

/// The AI's edit of the clip, if there is one.
fn ai_file(clip: &Clip) -> Option<PathBuf> {
    clip.ai_file().filter(|f| f.is_file())
}

/// `<VOD folder>\ki_schnitt\<clip name>.json` (`ai_cut.plan_file` in the core), the plan of the
/// AI's edit (#474). The clip of an own video has one too, though it is no extra version.
fn plan_file(clip: &Clip) -> Option<PathBuf> {
    let file = Path::new(clip.clean_file.as_ref().or(clip.music_file.as_ref())?);
    let plan = file
        .parent()?
        .parent()?
        .join("ki_schnitt")
        .join(file.file_stem()?)
        .with_added_extension("json");
    plan.is_file().then_some(plan)
}

/// What the core kept of a clip's AI edit: `source`, `start`, `end`, `words` and the `plan`.
pub(super) fn saved_plan(
    state: &DbState,
    vod_id: &str,
    index: u32,
) -> Result<serde_json::Value, String> {
    let clips = state.with_app(|db| db.clips().map_err(|e| format!("database: {e}")))?;
    let file = clips
        .iter()
        .find(|c| c.vod_id == vod_id && c.index == index)
        .and_then(plan_file)
        .ok_or("this AI edit has no plan to change")?;
    let text = std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", file.display()))
}

/// Put the clip's caption into its kept AI edit. For the clip of an own video the plan is where the
/// core takes the caption from when the edit is changed (#496); the gallery only edits the database.
pub(super) fn caption_into_plan(clip: &Clip) -> Result<(), String> {
    let Some(file) = plan_file(clip) else {
        return Ok(()); // the core reports the missing plan
    };
    let failed = |e: &dyn std::fmt::Display| format!("{}: {e}", file.display());
    let text = std::fs::read_to_string(&file).map_err(|e| failed(&e))?;
    let mut kept: serde_json::Value = serde_json::from_str(&text).map_err(|e| failed(&e))?;
    let Some(plan) = kept["plan"].as_object_mut() else {
        return Ok(());
    };
    if plan.get("caption").and_then(|c| c.as_str()) == Some(clip.caption.as_str()) {
        return Ok(());
    }
    plan.insert("caption".into(), clip.caption.clone().into());
    let tmp = file.with_added_extension("tmp");
    std::fs::write(&tmp, kept.to_string()).map_err(|e| failed(&e))?;
    std::fs::rename(&tmp, &file).map_err(|e| failed(&e))
}

/// Put a clip's caption into the `captions.md` of its VOD's output folder (#492). The file is only a
/// list to copy from: when it is open elsewhere, the caption still counts as saved.
pub(super) fn caption_into_list(clip: &Clip, caption: &str) {
    let file = clip.clean_file.as_ref().or(clip.music_file.as_ref());
    let Some(file) = file.map(Path::new) else {
        return;
    };
    let out_dir = file.parent().and_then(Path::parent);
    let (Some(out_dir), Some(name)) = (out_dir, file.file_name()) else {
        return;
    };
    if let Err(e) = crate::review::set_listed_caption(out_dir, &name.to_string_lossy(), caption) {
        tracing::warn!("could not change the caption in the list: {e}");
    }
}

/// The plan of a clip's AI edit (#474).
#[tauri::command]
pub async fn clip_ai_plan(
    state: tauri::State<'_, DbState>,
    vod_id: String,
    index: u32,
) -> Result<serde_json::Value, String> {
    Ok(saved_plan(&state, &vod_id, index)?["plan"].take())
}

/// The timeline for Premiere in a package (`premiere_export.XML_NAME`).
const PREMIERE_XML: &str = "clip.xml";

pub(super) fn output_dir(platform: &dyn Platform) -> Result<PathBuf, String> {
    setup::load(&setup::store(platform)?)?
        .output_dir
        .ok_or_else(|| "no output folder is set".to_owned())
}

/// Whether `path` lies inside `dir` (both resolved, so `..` and links cannot leave it).
pub(super) fn inside(dir: &Path, path: &Path) -> bool {
    match (std::fs::canonicalize(dir), std::fs::canonicalize(path)) {
        (Ok(dir), Ok(path)) => path.starts_with(dir),
        _ => false,
    }
}

/// Let the webview play files from the output folder, and nothing else.
fn allow_output(app: &tauri::AppHandle, dir: &Path) {
    use tauri::Manager;
    // Older settings files were saved before this was checked (#346).
    if let Some(why) = crate::config::unsafe_output_dir(dir, std::env::home_dir().as_deref()) {
        tracing::warn!(
            "output folder {} not allowed for playback: {why}",
            dir.display()
        );
        return;
    }
    if let Err(e) = app.asset_protocol_scope().allow_directory(dir, true) {
        tracing::warn!("could not allow the output folder for playback: {e}");
    }
}

/// All finished clips, newest VOD first.
#[tauri::command]
pub async fn clips_list(
    app: tauri::AppHandle,
    state: tauri::State<'_, DbState>,
) -> Result<Vec<ClipView>, String> {
    if let Ok(dir) = output_dir(platform::current().as_ref()) {
        allow_output(&app, &dir);
    }
    let (clips, posted, titles) = state.with_app(|db| {
        let read = || {
            let clips = db.clips()?;
            let posted = db.posted_marks(&clips)?;
            crate::db::Result::Ok((clips, posted, db.vod_titles()?))
        };
        read().map_err(|e| format!("database: {e}"))
    })?;
    Ok(clips
        .into_iter()
        .zip(posted)
        .map(|(clip, posted)| {
            let resolve_dir = resolve_dir(&clip);
            ClipView {
                clean_exists: exists(clip.clean_file.as_ref()),
                music_exists: exists(clip.music_file.as_ref()),
                ai_file: ai_file(&clip),
                ai_plan: plan_file(&clip).is_some(),
                premiere: resolve_dir
                    .as_ref()
                    .is_some_and(|d| d.join(PREMIERE_XML).is_file()),
                resolve_dir,
                source: clip.source(),
                vod_title: titles.get(&clip.vod_id).cloned(),
                posted,
                clip,
            }
        })
        .collect())
}

/// A clip to delete: its VOD (or `clip:<slug>`, `file:<id>`) and index.
#[derive(Debug, serde::Deserialize)]
pub struct ClipRef {
    vod_id: String,
    index: u32,
}

/// Change a clip's caption without rendering it (#478): in the gallery, in the selection, which
/// the next render of the clip takes it from, and in `captions.md`.
#[tauri::command]
pub async fn clip_set_caption(
    state: tauri::State<'_, DbState>,
    vod_id: String,
    index: u32,
    caption: String,
) -> Result<(), String> {
    let caption = caption.trim();
    let clips = state.with_app(|db| db.clips().map_err(|e| format!("database: {e}")))?;
    let clip = clips
        .iter()
        .find(|c| c.vod_id == vod_id && c.index == index)
        .ok_or("this clip is no longer in the gallery")?;
    if clip.source() != ClipSource::OwnVideo {
        let dir = super::review::vod_dir(&vod_id)?;
        crate::review::set_caption(&dir, index as usize, [clip.start, clip.end], caption)?;
    }
    state.with_app(|db| {
        db.set_clip_caption(&vod_id, index, caption)
            .map_err(|e| format!("database: {e}"))
    })?;
    caption_into_list(clip, caption);
    Ok(())
}

/// Mark clips as posted or not posted by hand (#477).
#[tauri::command]
pub async fn clips_set_posted(
    state: tauri::State<'_, DbState>,
    clips: Vec<ClipRef>,
    posted: bool,
) -> Result<(), String> {
    state.with_app(|db| {
        clips
            .iter()
            .try_for_each(|c| db.set_clip_posted(&c.vod_id, c.index, posted))
            .map_err(|e| format!("database: {e}"))
    })
}

/// Delete a clip's videos and Resolve package for good (#329, no recycle bin by the maintainer's
/// choice). Only paths inside `output` are touched; returns whether every file is gone. An error
/// when `output` itself cannot be reached: its files then only look gone.
fn delete_files(clip: &Clip, output: &Path) -> std::io::Result<bool> {
    std::fs::read_dir(output)?;
    let mut all_gone = true;
    let package = resolve_dir(clip);
    let files = [&clip.clean_file, &clip.music_file].map(|f| f.as_ref().map(PathBuf::from));
    for path in files
        .into_iter()
        .chain([ai_file(clip), plan_file(clip)])
        .flatten()
    {
        if !path.exists() {
            continue;
        }
        if !inside(output, &path) {
            all_gone = false;
            continue;
        }
        std::fs::remove_file(&path)?;
    }
    if let Some(dir) = package {
        if inside(output, &dir) {
            std::fs::remove_dir_all(&dir)?;
        } else {
            all_gone = false;
        }
    }
    Ok(all_gone)
}

/// Delete the given clips: their files and their gallery rows. A clip with files outside the
/// output folder keeps those files and its row; returns how many clips were deleted.
#[tauri::command]
pub async fn clips_delete(
    state: tauri::State<'_, DbState>,
    clips: Vec<ClipRef>,
) -> Result<usize, String> {
    let output = output_dir(platform::current().as_ref())?;
    let all = state.with_app(|db| db.clips().map_err(|e| format!("database: {e}")))?;
    let mut deleted = 0;
    for wanted in &clips {
        let Some(clip) = all
            .iter()
            .find(|c| c.vod_id == wanted.vod_id && c.index == wanted.index)
        else {
            continue;
        };
        let gone = delete_files(clip, &output)
            .map_err(|e| format!("could not delete “{}”: {e}", clip.title))?;
        if gone {
            state.with_app(|db| {
                db.delete_clip(&clip.vod_id, clip.index)
                    .map_err(|e| format!("database: {e}"))
            })?;
            // Its editor previews go with it (#299)
            if let Ok(dir) = super::review::vod_dir(&clip.vod_id) {
                crate::review::proxy::remove_clip(&dir.join("proxy"), clip.index as usize);
            }
            deleted += 1;
        } else {
            tracing::warn!(
                "clip {} {} has files outside the output folder: kept",
                clip.vod_id,
                clip.index
            );
        }
    }
    Ok(deleted)
}

/// Width of a gallery thumbnail; larger ones are for the settings previews (#165).
pub const THUMB_WIDTH: u32 = 270;

/// Cache file of a video's thumbnail: changes when the video or the width does.
fn thumb_path(cache: &Path, video: &Path, width: u32) -> std::io::Result<PathBuf> {
    let meta = std::fs::metadata(video)?;
    let modified = meta
        .modified()?
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let mut hash = Sha256::new();
    hash.update(video.to_string_lossy().as_bytes());
    hash.update(modified.to_le_bytes());
    hash.update(meta.len().to_le_bytes());
    if width != THUMB_WIDTH {
        hash.update(width.to_le_bytes());
    }
    Ok(cache.join(format!(
        "{}.jpg",
        &crate::runtime::hex(&hash.finalize())[..32]
    )))
}

/// A JPEG of the frame one second in, `width` pixels wide, made once and kept in `cache`.
fn thumbnail(ffmpeg: &Path, video: &Path, cache: &Path, width: u32) -> Result<PathBuf, String> {
    let thumb = thumb_path(cache, video, width).map_err(|e| format!("{}: {e}", video.display()))?;
    if thumb.is_file() {
        return Ok(thumb);
    }
    std::fs::create_dir_all(cache).map_err(|e| e.to_string())?;
    let part = thumb.with_extension("part.jpg");
    let mut cmd = std::process::Command::new(ffmpeg);
    cmd.args(["-v", "error", "-y", "-ss", "1", "-i"])
        .arg(video)
        .args([
            "-frames:v",
            "1",
            "-vf",
            &format!("scale={width}:-2"),
            "-q:v",
            "4",
        ])
        .arg(&part);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let out = cmd
        .output()
        .map_err(|e| format!("could not run ffmpeg: {e}"))?;
    if !out.status.success() || !part.is_file() {
        let _ = std::fs::remove_file(&part);
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!(
            "ffmpeg could not make a thumbnail: {}",
            err.lines().last().unwrap_or("no output")
        ));
    }
    std::fs::rename(&part, &thumb).map_err(|e| e.to_string())?;
    Ok(thumb)
}

/// The thumbnail of a clip in the output folder, as a `data:` URL.
#[tauri::command]
pub async fn clip_thumbnail(path: PathBuf, width: Option<u32>) -> Result<String, String> {
    let width = width.unwrap_or(THUMB_WIDTH).clamp(90, 1080);
    let platform = platform::current();
    if !inside(&output_dir(platform.as_ref())?, &path) {
        return Err("only clips in the output folder have thumbnails".into());
    }
    let data = setup::data_dir(platform.as_ref())?;
    let installed = tools::binary(&data.join("tools"), "ffmpeg");
    let ffmpeg = if installed.is_file() {
        installed
    } else {
        PathBuf::from("ffmpeg")
    };
    tokio::task::spawn_blocking(move || {
        let thumb = thumbnail(&ffmpeg, &path, &data.join("thumbs"), width)?;
        let bytes = std::fs::read(&thumb).map_err(|e| e.to_string())?;
        Ok(format!(
            "data:image/jpeg;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(bytes)
        ))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Show a file or folder from the output folder in the file manager.
#[tauri::command]
pub async fn clip_reveal(app: tauri::AppHandle, path: PathBuf) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    if !inside(&output_dir(platform::current().as_ref())?, &path) {
        return Err("only files in the output folder can be shown".into());
    }
    app.opener()
        .reveal_item_in_dir(&path)
        .map_err(|e| format!("could not open the file manager: {e}"))
}

/// The installed video editors a clip can be opened in (#129).
#[tauri::command]
pub async fn clip_editors() -> Vec<Editor> {
    let platform = platform::current();
    [Editor::Resolve, Editor::Premiere]
        .into_iter()
        .filter(|e| platform.editor(*e).is_some())
        .collect()
}

/// `text` as a Lua long string, which needs no escapes (like `resolve_export._lua_str`).
fn lua_string(text: &str) -> String {
    let mut level = "==".to_owned();
    while text.contains(&format!("]{level}]")) {
        level.push('=');
    }
    format!("[{level}[{text}]{level}]")
}

/// Make the import script in Resolve offer only this clip: an index with one package, which
/// `resolve_latest.lua` in the output folder names (like `resolve_export.write_index`).
fn offer_to_resolve(output: &Path, package: &Path, vod_id: &str) -> std::io::Result<()> {
    let index = package.join("index.lua");
    let vod = lua_string(&vod_id.replace(':', "_"));
    let clip = lua_string(&package.to_string_lossy());
    std::fs::write(
        &index,
        format!("return {{\n  [\"vod\"] = {vod},\n  [\"clips\"] = {{ {clip} }}\n}}\n"),
    )?;
    let index = lua_string(&index.to_string_lossy());
    std::fs::write(
        output.join("resolve_latest.lua"),
        format!("return {index}\n"),
    )
}

/// The import script the core installs into Resolve (`resolve_export.SCRIPT_TEMPLATE`).
const RESOLVE_SCRIPT: &str = "VOD2Clips Import.lua";
/// The line of the import script that names the output folder.
const OUTPUT_ROOT_LINE: &str = "local OUTPUT_ROOT = ";

/// The lines of the import script around the clips' data (like `resolve_export.READY_BEGIN`).
const READY_BEGIN: &str = "-- READY BEGIN";
const READY_END: &str = "-- READY END";

/// The clip's data for the import script itself: in the free Resolve 21.1 and later, scripts
/// cannot read files (#395). `clip.lua` returns a table, so it works as a function's body as it is.
fn ready_clip(package: &Path, vod_id: &str) -> std::io::Result<String> {
    let clip = std::fs::read_to_string(package.join("clip.lua"))?;
    let vod = lua_string(&vod_id.replace(':', "_"));
    Ok(format!(
        "READY = {{ [\"vod\"] = {vod}, [\"clips\"] = {{\n(function()\n{}\nend)(),\n}} }}",
        clip.trim_end()
    ))
}

/// Point the installed import script at `output` and put `ready` (from `ready_clip`) into it.
/// The core writes the output folder of the run into it, so after the folder changed in the
/// settings the script would look in the old one until the next run. Returns whether the script
/// was changed; a missing script is left alone, and so is one without the marker lines.
fn fill_script(script: &Path, output: &Path, ready: &str) -> std::io::Result<bool> {
    let text = match std::fs::read_to_string(script) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    };
    let wanted = format!(
        "{OUTPUT_ROOT_LINE}{}",
        lua_string(&output.to_string_lossy())
    );
    let mut lines: Vec<String> = text
        .split('\n')
        .map(|line| {
            let (body, cr) = line.strip_suffix('\r').map_or((line, ""), |b| (b, "\r"));
            if body.starts_with(OUTPUT_ROOT_LINE) {
                format!("{wanted}{cr}")
            } else {
                line.to_owned()
            }
        })
        .collect();
    let begin = lines.iter().position(|l| l.trim_end() == READY_BEGIN);
    let end = lines.iter().rposition(|l| l.trim_end() == READY_END);
    if let (Some(begin), Some(end)) = (begin, end)
        && begin < end
    {
        lines.splice(begin + 1..end, ready.lines().map(str::to_owned));
    }
    let filled = lines.join("\n");
    if filled == text {
        return Ok(false);
    }
    std::fs::write(script, filled)?;
    Ok(true)
}

/// Open a clip's package (`resolve_dir`) in an editor. Premiere gets the timeline. Resolve allows
/// no import from outside in its free version, so it is started with the clip ready for the
/// import script, which the user starts there.
#[tauri::command]
pub async fn clip_open_in(
    app: tauri::AppHandle,
    package: PathBuf,
    vod_id: String,
    editor: Editor,
) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let platform = platform::current();
    let output = output_dir(platform.as_ref())?;
    if !inside(&output, &package) {
        return Err("only clips in the output folder can be opened".into());
    }
    let program = platform
        .editor(editor)
        .ok_or("the program is not installed any more")?;
    let program = program.to_string_lossy();
    match editor {
        Editor::Resolve => {
            offer_to_resolve(&output, &package, &vod_id)
                .map_err(|e| format!("could not prepare the import: {e}"))?;
            if let Some(dir) = platform.resolve_scripts_dir() {
                let filled = ready_clip(&package, &vod_id)
                    .and_then(|ready| fill_script(&dir.join(RESOLVE_SCRIPT), &output, &ready));
                match filled {
                    Ok(true) => tracing::info!("Resolve import script now holds the clip"),
                    Ok(false) => {}
                    // The script then asks for the clip's index.lua; opening Resolve still helps.
                    Err(e) => tracing::warn!("could not update the Resolve import script: {e}"),
                }
            }
            app.opener().open_path(program, None::<&str>)
        }
        Editor::Premiere => app
            .opener()
            .open_path(package.join(PREMIERE_XML).to_string_lossy(), Some(program)),
    }
    .map_err(|e| format!("could not start the program: {e}"))
}

#[cfg(test)]
mod tests;
