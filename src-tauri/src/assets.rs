//! The assets folder: music, sound effects, the logo (`overlay`, #221) and fonts. Files are always
//! copied in, never moved, and checked before they are added.

use std::io::Read as _;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Music,
    Sfx,
    Overlay,
    Font,
}

impl Kind {
    pub const ALL: [Self; 4] = [Self::Music, Self::Sfx, Self::Overlay, Self::Font];

    /// The folder inside the assets folder; the core reads the same names.
    #[must_use]
    pub fn dir(self) -> &'static str {
        match self {
            Self::Music => "music",
            Self::Sfx => "sfx",
            Self::Overlay => "overlay",
            Self::Font => "fonts",
        }
    }

    /// Accepted file extensions, lower case.
    #[must_use]
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            // The same list the core picks music and effects from.
            Self::Music | Self::Sfx => &["mp3", "wav", "m4a", "ogg", "flac", "aac"],
            Self::Overlay => &["png"],
            Self::Font => &["ttf", "otf"],
        }
    }
}

/// Smallest and largest side of a logo image in pixels (#221: any size in between).
pub const LOGO_SIDE: (u32, u32) = (16, 4096);

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AssetFile {
    pub kind: Kind,
    /// Path inside the kind's folder, with `/`.
    pub name: String,
    pub path: PathBuf,
    pub size: u64,
    /// Why the core cannot use the file, if it cannot.
    pub problem: Option<String>,
    /// A font's family name, as the subtitles name it (`subtitles.font`).
    pub family: Option<String>,
}

#[derive(Debug, Default, PartialEq, Serialize)]
pub struct AddReport {
    /// Names of the copied files, inside the kind's folder.
    pub added: Vec<String>,
    /// Files that are already there with the same content.
    pub unchanged: Vec<String>,
    pub rejected: Vec<Rejected>,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Rejected {
    pub file: String,
    pub reason: String,
}

fn has_extension(kind: Kind, path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| kind.extensions().contains(&e.to_ascii_lowercase().as_str()))
}

/// Hidden files and macOS metadata (`._x`) are never assets.
fn hidden(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.starts_with('.'))
}

/// Why `path` cannot be a `kind` asset; `None` when it can.
#[must_use]
pub fn check(kind: Kind, path: &Path) -> Option<String> {
    if !has_extension(kind, path) {
        return Some(format!(
            "not a supported file type (allowed: {})",
            kind.extensions().join(", ")
        ));
    }
    match kind {
        Kind::Overlay => check_overlay(path).err(),
        Kind::Font => check_font(path).err(),
        Kind::Music | Kind::Sfx => None,
    }
}

fn check_font(path: &Path) -> Result<(), String> {
    let mut magic = [0u8; 4];
    std::fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut magic))
        .map_err(|_| "not a font file".to_owned())?;
    // TrueType, OpenType (CFF), and the old Mac "true" tag.
    match &magic {
        [0, 1, 0, 0] | b"OTTO" | b"true" => Ok(()),
        _ => Err("not a font file".into()),
    }
}

/// The family name (name ID 1) from a TrueType/OpenType `name` table; Windows names first.
#[must_use]
pub fn font_family(data: &[u8]) -> Option<String> {
    let (offset, len) = name_table(data)?;
    family_in_name_table(data.get(offset..offset.checked_add(len)?)?)
}

/// Offset and length of the `name` table, from the table directory at the start of the file.
fn name_table(head: &[u8]) -> Option<(usize, usize)> {
    let u32_at = |at: usize| {
        head.get(at..at + 4)
            .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    };
    let tables = usize::from(u16::from_be_bytes([*head.get(4)?, *head.get(5)?]));
    let rec = (0..tables)
        .map(|i| 12 + 16 * i)
        .find(|&rec| head.get(rec..rec + 4) == Some(b"name"))?;
    Some((u32_at(rec + 8)? as usize, u32_at(rec + 12)? as usize))
}

/// The family name from a font file, reading only its table directory and `name` table, so that
/// listing hundreds of installed fonts stays fast.
#[must_use]
pub fn font_family_of_file(path: &Path) -> Option<String> {
    use std::io::{Read as _, Seek as _, SeekFrom};
    let mut file = std::fs::File::open(path).ok()?;
    let mut head = vec![0; 12];
    file.read_exact(&mut head).ok()?;
    let tables = usize::from(u16::from_be_bytes([head[4], head[5]]));
    head.resize(12 + 16 * tables, 0);
    file.read_exact(&mut head[12..]).ok()?;
    let (offset, len) = name_table(&head)?;
    let mut table = vec![0; len.min(1 << 20)];
    file.seek(SeekFrom::Start(offset as u64)).ok()?;
    file.read_exact(&mut table).ok()?;
    family_in_name_table(&table)
}

/// Name ID 1 from the bytes of a `name` table.
fn family_in_name_table(data: &[u8]) -> Option<String> {
    let u16_at = |at: usize| {
        data.get(at..at + 2)
            .map(|b| u16::from_be_bytes([b[0], b[1]]))
    };
    let name = 0;
    let count = usize::from(u16_at(name + 2)?);
    let strings = name + usize::from(u16_at(name + 4)?);
    let mut mac = None;
    for i in 0..count {
        let rec = name + 6 + 12 * i;
        let (Some(platform), Some(name_id), Some(len), Some(offset)) = (
            u16_at(rec),
            u16_at(rec + 6),
            u16_at(rec + 8),
            u16_at(rec + 10),
        ) else {
            break;
        };
        if name_id != 1 {
            continue;
        }
        let start = strings + usize::from(offset);
        let Some(bytes) = data.get(start..start + usize::from(len)) else {
            continue;
        };
        match platform {
            // Windows and Unicode: UTF-16 big endian.
            0 | 3 => {
                let units: Vec<u16> = bytes
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|&c| u16::from_be_bytes(c))
                    .collect();
                if let Ok(family) = String::from_utf16(&units) {
                    return Some(family);
                }
            }
            // Macintosh: Roman, ASCII for the names that matter here.
            1 if mac.is_none() => mac = Some(String::from_utf8_lossy(bytes).into_owned()),
            _ => {}
        }
    }
    mac
}

/// A PNG of any sensible size with an alpha channel (RGBA, grey + alpha, or a `tRNS` chunk).
fn check_overlay(path: &Path) -> Result<(), String> {
    const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    if !data.starts_with(SIGNATURE) || data.get(12..16) != Some(b"IHDR") {
        return Err("not a PNG image".into());
    }
    let be = |at: usize| {
        data.get(at..at + 4)
            .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    };
    let (Some(width), Some(height), Some(&color)) = (be(16), be(20), data.get(25)) else {
        return Err("not a PNG image".into());
    };
    let (min, max) = LOGO_SIDE;
    if !(min..=max).contains(&width) || !(min..=max).contains(&height) {
        return Err(format!(
            "each side of the logo must be {min} to {max} pixels, this one is {width}×{height}"
        ));
    }
    // Colour types 4 and 6 carry alpha; others only with a transparency chunk before the data.
    let mut alpha = matches!(color, 4 | 6);
    let mut at = SIGNATURE.len();
    while !alpha {
        let (Some(len), Some(name)) = (be(at), data.get(at + 4..at + 8)) else {
            break;
        };
        match name {
            b"tRNS" => alpha = true,
            b"IDAT" | b"IEND" => break,
            _ => {}
        }
        at += 12 + len as usize;
    }
    if alpha {
        Ok(())
    } else {
        Err("the logo needs transparency (a PNG with an alpha channel)".into())
    }
}

/// The files in `<assets>/<kind>`, sorted by name, each with its problem if it has one.
#[must_use]
pub fn list(assets: &Path, kind: Kind) -> Vec<AssetFile> {
    let root = assets.join(kind.dir());
    let mut files = Vec::new();
    walk(&root, &mut |path| {
        if !has_extension(kind, path) {
            return;
        }
        let Ok(rel) = path.strip_prefix(&root) else {
            return;
        };
        files.push(AssetFile {
            kind,
            name: slash(rel),
            size: std::fs::metadata(path).map_or(0, |m| m.len()),
            family: (kind == Kind::Font)
                .then(|| std::fs::read(path).ok().and_then(|d| font_family(&d)))
                .flatten(),
            problem: check(kind, path).or_else(|| {
                (kind == Kind::Font && rel.components().count() > 1)
                    .then(|| "not used: fonts must be directly in the fonts folder".to_owned())
            }),
            path: path.to_owned(),
        });
    });
    files.sort_by_key(|f| f.name.to_lowercase());
    files
}

/// The overlay the clips get, relative to the assets folder with `/`: the configured file, or the
/// only usable overlay when that file does not exist (#220: e.g. it was added inside its folder).
#[must_use]
pub fn active_overlay(assets: &Path, configured: &str) -> Option<String> {
    let configured = configured.trim();
    if !configured.is_empty() && assets.join(configured).is_file() {
        return Some(configured.replace('\\', "/"));
    }
    let mut usable = list(assets, Kind::Overlay)
        .into_iter()
        .filter(|f| f.problem.is_none());
    match (usable.next(), usable.next()) {
        (Some(only), None) => Some(overlay_setting(&only.name)),
        _ => None,
    }
}

/// `overlay.file` for an overlay named as in [`AssetFile::name`].
#[must_use]
pub fn overlay_setting(name: &str) -> String {
    format!("{}/{name}", Kind::Overlay.dir())
}

fn slash(rel: &Path) -> String {
    rel.components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// Every non-hidden file below `dir`.
fn walk(dir: &Path, found: &mut dyn FnMut(&Path)) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        if hidden(&path) {
            continue;
        }
        if path.is_dir() {
            walk(&path, found);
        } else if path.is_file() {
            found(&path);
        }
    }
}

fn same_content(a: &Path, b: &Path) -> bool {
    match (std::fs::metadata(a), std::fs::metadata(b)) {
        (Ok(ma), Ok(mb)) if ma.len() == mb.len() => {
            matches!((std::fs::read(a), std::fs::read(b)), (Ok(x), Ok(y)) if x == y)
        }
        _ => false,
    }
}

/// `name (2).ext`, `name (3).ext`, … for the first free name.
fn free_name(target: &Path) -> Option<PathBuf> {
    let stem = target
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = target
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    (2..10_000)
        .map(|n| target.with_file_name(format!("{stem} ({n}){ext}")))
        .find(|p| !p.exists())
}

/// Copy files into `<assets>/<kind>`. A folder is copied with its supported files, under its own
/// name. The sources are only read. A file whose name is taken gets a numbered name, unless its
/// content is the same.
///
/// # Errors
/// The kind's folder cannot be created.
pub fn add(assets: &Path, kind: Kind, sources: &[PathBuf]) -> std::io::Result<AddReport> {
    let root = assets.join(kind.dir());
    std::fs::create_dir_all(&root)?;
    let mut report = AddReport::default();
    for source in sources {
        if source.is_dir() {
            let base = source.parent().unwrap_or(source);
            walk(source, &mut |file| {
                // The core only reads fonts directly in the fonts folder.
                let rel = if kind == Kind::Font {
                    Path::new(file.file_name().unwrap_or(file.as_os_str()))
                } else {
                    file.strip_prefix(base).unwrap_or(file)
                };
                copy_one(&root, kind, file, rel, &mut report);
            });
        } else {
            let name = Path::new(source.file_name().unwrap_or(source.as_os_str()));
            copy_one(&root, kind, source, name, &mut report);
        }
    }
    Ok(report)
}

fn copy_one(root: &Path, kind: Kind, file: &Path, rel: &Path, report: &mut AddReport) {
    let shown = slash(rel);
    let reject = |report: &mut AddReport, reason: String| {
        report.rejected.push(Rejected {
            file: shown.clone(),
            reason,
        });
    };
    if !file.is_file() {
        return reject(report, "not found".into());
    }
    if let Some(reason) = check(kind, file) {
        return reject(report, reason);
    }
    let mut target = root.join(rel);
    if target.exists() {
        if same_content(file, &target) {
            report.unchanged.push(shown);
            return;
        }
        let Some(free) = free_name(&target) else {
            return reject(report, "too many files with this name".into());
        };
        target = free;
    }
    let copied = target
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::copy(file, &target));
    match copied {
        Ok(_) => report
            .added
            .push(slash(target.strip_prefix(root).unwrap_or(&target))),
        Err(e) => reject(report, format!("could not copy: {e}")),
    }
}

/// Delete one asset; `name` is its path inside the kind's folder. Empty folders left behind are
/// removed too.
///
/// # Errors
/// The file is not an asset of this kind, or cannot be deleted.
pub fn remove(assets: &Path, kind: Kind, name: &str) -> Result<(), String> {
    let root = assets.join(kind.dir());
    let file = root.join(name);
    let inside = match (std::fs::canonicalize(&root), std::fs::canonicalize(&file)) {
        (Ok(root), Ok(file)) => file.starts_with(root) && file.is_file(),
        _ => false,
    };
    if !inside {
        return Err(format!("{name} is not in the {} folder", kind.dir()));
    }
    std::fs::remove_file(&file).map_err(|e| format!("could not delete {name}: {e}"))?;
    let mut dir = file.parent();
    while let Some(d) = dir.filter(|d| *d != root) {
        if std::fs::remove_dir(d).is_err() {
            break; // not empty
        }
        dir = d.parent();
    }
    Ok(())
}

/// Delete a folder of assets with everything in it, e.g. one added with "Add folder" (#161).
/// `folder` is its path inside the kind's folder; the kind's folder itself cannot be removed.
///
/// # Errors
/// The folder is not inside the kind's folder (`..`, an absolute path, a link), or cannot be
/// deleted.
pub fn remove_folder(assets: &Path, kind: Kind, folder: &str) -> Result<(), String> {
    let not_inside = || format!("{folder} is not a folder in the {} folder", kind.dir());
    let rel = Path::new(folder);
    let plain = !folder.trim().is_empty()
        && rel
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)));
    if !plain {
        return Err(not_inside());
    }
    let root = assets.join(kind.dir());
    let dir = root.join(rel);
    // A link is not followed: its target may be anywhere.
    let is_dir = std::fs::symlink_metadata(&dir).is_ok_and(|m| m.file_type().is_dir());
    let inside = match (std::fs::canonicalize(&root), std::fs::canonicalize(&dir)) {
        (Ok(root), Ok(dir)) => dir.starts_with(&root) && dir != root,
        _ => false,
    };
    if !is_dir || !inside {
        return Err(not_inside());
    }
    std::fs::remove_dir_all(&dir).map_err(|e| format!("could not delete {folder}: {e}"))?;
    let mut parent = dir.parent();
    while let Some(d) = parent.filter(|d| *d != root) {
        if std::fs::remove_dir(d).is_err() {
            break; // not empty
        }
        parent = d.parent();
    }
    Ok(())
}

/// A font installed on the computer (#162).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InstalledFont {
    pub family: String,
    pub path: PathBuf,
}

/// The fonts in `dirs` (and `depth` levels of subfolders), one per family, sorted by family. Of
/// several files of a family, the one with the shortest file name is kept: usually the regular
/// style (`arial.ttf` before `arialbd.ttf`).
#[must_use]
pub fn installed_fonts(dirs: &[PathBuf], depth: u8) -> Vec<InstalledFont> {
    let mut files = Vec::new();
    for dir in dirs {
        collect_fonts(dir, depth, &mut files);
    }
    let mut by_family: std::collections::BTreeMap<String, PathBuf> =
        std::collections::BTreeMap::new();
    for path in files {
        let Some(family) =
            font_family_of_file(&path).filter(|f| !f.trim().is_empty() && !f.starts_with('.'))
        else {
            continue;
        };
        let shorter = |old: &PathBuf| {
            let len = |p: &Path| p.file_name().map_or(usize::MAX, std::ffi::OsStr::len);
            len(&path) < len(old)
        };
        match by_family.get(&family) {
            Some(old) if !shorter(old) => {}
            _ => {
                by_family.insert(family, path);
            }
        }
    }
    let mut fonts: Vec<_> = by_family
        .into_iter()
        .map(|(family, path)| InstalledFont { family, path })
        .collect();
    fonts.sort_by_key(|f| f.family.to_lowercase());
    fonts
}

fn collect_fonts(dir: &Path, depth: u8, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for path in entries.filter_map(Result::ok).map(|e| e.path()) {
        if hidden(&path) {
            continue;
        }
        if path.is_dir() {
            if depth > 0 {
                collect_fonts(&path, depth - 1, found);
            }
        } else if has_extension(Kind::Font, &path) {
            found.push(path);
        }
    }
}

#[cfg(test)]
mod tests;
