//! Style references (#167): short videos whose style the clips should follow. Only the profile the
//! core made of a video, small pictures of it for the AI edit (ADR 0013) and the user's note are kept
//! (`references.json` and `references/` in the data folder), not the video.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// As many as the core puts into the selection prompt.
pub const MAX: usize = 5;
const FILE: &str = "references.json";

/// What the core found out about a video (`vod2clips_core.references.profile`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub duration_s: f64,
    pub cuts_per_minute: f64,
    pub words_per_minute: u32,
    /// The words of the first seconds.
    pub hook: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Reference {
    /// The video's file name; unique in the list.
    pub name: String,
    /// What the user likes about it.
    #[serde(default)]
    pub note: String,
    pub profile: Profile,
    /// Small pictures of the video; references from before ADR 0013 have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sheet: Option<PathBuf>,
}

/// Where the core writes the small pictures of the video `name`.
#[must_use]
pub fn sheet_path(dir: &Path, name: &str) -> PathBuf {
    let hash = crate::runtime::hex(&Sha256::digest(name.as_bytes()));
    dir.join("references").join(format!("{}.jpg", &hash[..16]))
}

/// The stored references; empty without a file.
///
/// # Errors
/// The file cannot be read or is damaged.
pub fn load(dir: &Path) -> Result<Vec<Reference>, String> {
    match std::fs::read(dir.join(FILE)) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| format!("{FILE}: {e}")),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("{FILE}: {e}")),
    }
}

/// Whether a video called `name` can be added (again).
///
/// # Errors
/// The list is full.
pub fn ensure_room(list: &[Reference], name: &str) -> Result<(), String> {
    if list.len() >= MAX && !list.iter().any(|r| r.name == name) {
        return Err(format!("at most {MAX} references: remove one first"));
    }
    Ok(())
}

/// Add a reference; one with the same name gets the new profile and keeps its note.
///
/// # Errors
/// The list is full or cannot be saved.
pub fn add(dir: &Path, name: String, profile: Profile) -> Result<Vec<Reference>, String> {
    change(dir, |list| {
        ensure_room(list, &name)?;
        let sheet = Some(sheet_path(dir, &name)).filter(|f| f.is_file());
        match list.iter_mut().find(|r| r.name == name) {
            Some(known) => {
                known.profile = profile;
                known.sheet = sheet;
            }
            None => list.push(Reference {
                name,
                note: String::new(),
                profile,
                sheet,
            }),
        }
        Ok(())
    })
}

/// Save the note of a reference.
///
/// # Errors
/// The reference is unknown or the list cannot be saved.
pub fn set_note(dir: &Path, name: &str, note: &str) -> Result<Vec<Reference>, String> {
    change(dir, |list| {
        let known = list.iter_mut().find(|r| r.name == name);
        note.trim()
            .clone_into(&mut known.ok_or("unknown reference")?.note);
        Ok(())
    })
}

/// Remove a reference from the list; the user's video is not touched.
///
/// # Errors
/// The list cannot be saved.
pub fn remove(dir: &Path, name: &str) -> Result<Vec<Reference>, String> {
    change(dir, |list| {
        list.retain(|r| r.name != name);
        Ok(())
    })
    .inspect(|_| {
        let _ = std::fs::remove_file(sheet_path(dir, name));
    })
}

fn change(
    dir: &Path,
    f: impl FnOnce(&mut Vec<Reference>) -> Result<(), String>,
) -> Result<Vec<Reference>, String> {
    let mut list = load(dir)?;
    f(&mut list)?;
    crate::config::write_json_atomic(&dir.join(FILE), &serde_json::json!(list))
        .map_err(|e| format!("{FILE}: {e}"))?;
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(duration_s: f64) -> Profile {
        Profile {
            duration_s,
            cuts_per_minute: 12.5,
            words_per_minute: 180,
            hook: "Warte mal".into(),
            text: "Warte mal, was?".into(),
        }
    }

    #[test]
    fn references_are_added_noted_and_removed() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        assert_eq!(load(dir).unwrap(), []);
        add(dir, "a.mp4".into(), profile(20.0)).unwrap();
        set_note(dir, "a.mp4", " trockener Humor\n").unwrap();
        let sheet = sheet_path(dir, "a.mp4");
        std::fs::create_dir_all(sheet.parent().unwrap()).unwrap();
        std::fs::write(&sheet, b"x").unwrap();
        let list = add(dir, "a.mp4".into(), profile(25.0)).unwrap();
        assert_eq!(list.len(), 1, "the same file is analysed again");
        assert_eq!(list[0].sheet.as_ref(), Some(&sheet));
        assert_eq!(list[0].note, "trockener Humor");
        assert!((list[0].profile.duration_s - 25.0).abs() < f64::EPSILON);
        assert_eq!(load(dir).unwrap(), list);
        assert!(set_note(dir, "b.mp4", "x").is_err());
        assert_eq!(remove(dir, "a.mp4").unwrap(), []);
        assert!(!sheet.exists(), "its pictures go with it");
    }

    #[test]
    fn the_list_has_a_limit() {
        let tmp = tempfile::tempdir().unwrap();
        for n in 0..MAX {
            add(tmp.path(), format!("{n}.mp4"), profile(20.0)).unwrap();
        }
        assert!(add(tmp.path(), "new.mp4".into(), profile(20.0)).is_err());
        assert!(add(tmp.path(), "0.mp4".into(), profile(30.0)).is_ok());
        assert_eq!(load(tmp.path()).unwrap().len(), MAX);
    }

    #[test]
    fn a_damaged_file_is_reported_and_kept() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join(FILE), "{ not json").unwrap();
        assert!(load(tmp.path()).unwrap_err().contains(FILE));
        assert!(add(tmp.path(), "a.mp4".into(), profile(20.0)).is_err());
        let kept = std::fs::read_to_string(tmp.path().join(FILE)).unwrap();
        assert_eq!(kept, "{ not json");
    }
}
