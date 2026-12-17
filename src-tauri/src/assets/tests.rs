use super::*;

/// A PNG header (CRCs are not checked): signature, IHDR, optional extra chunks, IEND.
fn png(width: u32, height: u32, color: u8, chunks: &[&[u8; 4]]) -> Vec<u8> {
    let mut d = b"\x89PNG\r\n\x1a\n".to_vec();
    let chunk = |d: &mut Vec<u8>, name: &[u8; 4], body: &[u8]| {
        d.extend(u32::try_from(body.len()).unwrap().to_be_bytes());
        d.extend(name);
        d.extend(body);
        d.extend([0; 4]);
    };
    let mut ihdr = Vec::new();
    ihdr.extend(width.to_be_bytes());
    ihdr.extend(height.to_be_bytes());
    ihdr.extend([8, color, 0, 0, 0]);
    chunk(&mut d, b"IHDR", &ihdr);
    for name in chunks {
        chunk(&mut d, name, &[0, 0]);
    }
    chunk(&mut d, b"IDAT", &[1, 2, 3]);
    chunk(&mut d, b"IEND", &[]);
    d
}

fn write(path: &Path, data: &[u8]) -> PathBuf {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, data).unwrap();
    path.to_owned()
}

#[test]
fn logos_are_pngs_of_any_sensible_size_with_alpha() {
    let tmp = tempfile::tempdir().unwrap();
    let ok = |data: Vec<u8>| check(Kind::Overlay, &write(&tmp.path().join("o.png"), &data));
    assert_eq!(ok(png(1080, 1920, 6, &[])), None);
    assert_eq!(ok(png(1080, 1920, 4, &[])), None);
    assert_eq!(ok(png(1080, 1920, 3, &[b"PLTE", b"tRNS"])), None);
    assert!(
        ok(png(1080, 1920, 2, &[]))
            .unwrap()
            .contains("transparency")
    );
    assert!(
        ok(png(1080, 1920, 2, &[b"PLTE"]))
            .unwrap()
            .contains("transparency")
    );
    assert_eq!(ok(png(400, 120, 6, &[])), None);
    assert_eq!(ok(png(1920, 1080, 6, &[])), None);
    assert!(ok(png(8, 1920, 6, &[])).unwrap().contains("8×1920"));
    assert!(ok(png(1080, 5000, 6, &[])).unwrap().contains("1080×5000"));
    assert!(ok(b"GIF89a....".to_vec()).unwrap().contains("not a PNG"));
    let jpg = write(&tmp.path().join("o.jpg"), b"x");
    assert!(check(Kind::Overlay, &jpg).unwrap().contains("allowed: png"));
}

#[test]
fn the_only_overlay_is_used_when_the_configured_file_is_missing() {
    let tmp = tempfile::tempdir().unwrap();
    let assets = tmp.path();
    let good = png(1080, 1920, 6, &[]);
    let active = |configured: &str| active_overlay(assets, configured);
    assert_eq!(active("overlay/Overlay.png"), None);

    // Added with "Add folder": one level deeper than the setting says (#220)
    write(&assets.join("overlay/overlay/Overlay.png"), &good);
    write(&assets.join("overlay/opaque.png"), &png(540, 960, 2, &[]));
    let nested = Some("overlay/overlay/Overlay.png".to_owned());
    assert_eq!(active("overlay/Overlay.png"), nested);
    assert_eq!(active(""), nested);

    // Two usable ones: no guessing, but the configured one still counts
    write(&assets.join("overlay/Other.png"), &good);
    assert_eq!(active("overlay/Overlay.png"), None);
    assert_eq!(
        active("overlay/Other.png"),
        Some("overlay/Other.png".into())
    );
}

#[test]
fn audio_and_fonts_are_checked_by_type() {
    let tmp = tempfile::tempdir().unwrap();
    let mp3 = write(&tmp.path().join("a.MP3"), b"id3");
    assert_eq!(check(Kind::Music, &mp3), None);
    assert!(check(Kind::Font, &mp3).is_some());
    let ttf = write(&tmp.path().join("f.ttf"), &[0, 1, 0, 0, 9]);
    let otf = write(&tmp.path().join("f.otf"), b"OTTO....");
    let fake = write(&tmp.path().join("g.ttf"), b"<html>");
    assert_eq!(check(Kind::Font, &ttf), None);
    assert_eq!(check(Kind::Font, &otf), None);
    assert_eq!(check(Kind::Font, &fake).as_deref(), Some("not a font file"));
}

#[test]
fn adding_copies_and_never_moves() {
    let tmp = tempfile::tempdir().unwrap();
    let assets = tmp.path().join("assets");
    let src = tmp.path().join("src");
    let a = write(&src.join("a.mp3"), b"aaa");
    let txt = write(&src.join("notes.txt"), b"t");
    let folder = src.join("Chill");
    write(&folder.join("b.mp3"), b"bbb");
    write(&folder.join("deep/c.wav"), b"ccc");
    write(&folder.join("cover.jpg"), b"j");
    write(&folder.join("._b.mp3"), b"mac");

    let report = add(&assets, Kind::Music, &[a.clone(), txt, folder.clone()]).unwrap();
    assert_eq!(report.added, ["a.mp3", "Chill/b.mp3", "Chill/deep/c.wav"]);
    assert_eq!(
        report
            .rejected
            .iter()
            .map(|r| r.file.as_str())
            .collect::<Vec<_>>(),
        ["notes.txt", "Chill/cover.jpg"]
    );
    assert!(
        a.is_file() && folder.join("b.mp3").is_file(),
        "sources stay"
    );
    assert_eq!(
        std::fs::read(assets.join("music/Chill/deep/c.wav")).unwrap(),
        b"ccc"
    );

    // Again: same content is left alone, a different file with the same name gets a new name.
    write(&a, b"changed");
    let again = add(&assets, Kind::Music, &[a, folder]).unwrap();
    assert_eq!(again.added, ["a (2).mp3"]);
    assert_eq!(again.unchanged, ["Chill/b.mp3", "Chill/deep/c.wav"]);
    assert_eq!(std::fs::read(assets.join("music/a.mp3")).unwrap(), b"aaa");
}

#[test]
fn listing_shows_problems_and_removing_stays_inside() {
    let tmp = tempfile::tempdir().unwrap();
    let assets = tmp.path().join("assets");
    write(
        &assets.join("overlay/Overlay.png"),
        &png(1080, 1920, 6, &[]),
    );
    write(&assets.join("overlay/old/small.png"), &png(8, 8, 6, &[]));
    write(&assets.join("overlay/readme.txt"), b"x");
    let secret = write(&tmp.path().join("secret.png"), b"x");

    let files = list(&assets, Kind::Overlay);
    let names: Vec<_> = files
        .iter()
        .map(|f| (f.name.as_str(), f.problem.is_some()))
        .collect();
    assert_eq!(names, [("old/small.png", true), ("Overlay.png", false)]);
    assert!(
        list(&assets, Kind::Font).is_empty(),
        "a missing folder is empty"
    );

    assert!(remove(&assets, Kind::Overlay, "../../secret.png").is_err());
    assert!(remove(&assets, Kind::Music, "Overlay.png").is_err());
    assert!(secret.is_file());
    remove(&assets, Kind::Overlay, "old/small.png").unwrap();
    assert!(!assets.join("overlay/old").exists(), "empty folder removed");
    assert!(assets.join("overlay").is_dir(), "the kind's folder stays");
}

#[test]
fn fonts_from_a_folder_land_directly_in_the_fonts_folder() {
    let tmp = tempfile::tempdir().unwrap();
    let assets = tmp.path().join("assets");
    let pack = tmp.path().join("Pack");
    write(&pack.join("Anton/Anton-Regular.ttf"), &[0, 1, 0, 0]);
    let report = add(&assets, Kind::Font, &[pack]).unwrap();
    assert_eq!(report.added, ["Anton-Regular.ttf"]);
    write(&assets.join("fonts/old/Other.otf"), b"OTTO");
    let fonts = list(&assets, Kind::Font);
    assert_eq!(fonts[0].problem, None);
    assert!(fonts[1].problem.as_deref().unwrap().contains("directly"));
}

/// A font file with only a `name` table holding the given (platform, name id, bytes) records.
fn font_with_names(names: &[(u16, u16, Vec<u8>)]) -> Vec<u8> {
    let mut d = vec![0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    let name_at: u32 = 12 + 16;
    let count = u16::try_from(names.len()).unwrap();
    let table_len = 6 + 12 * names.len() + names.iter().map(|n| n.2.len()).sum::<usize>();
    d.extend(b"name");
    d.extend([0; 4]);
    d.extend(name_at.to_be_bytes());
    d.extend(u32::try_from(table_len).unwrap().to_be_bytes());
    let strings = 6 + 12 * count;
    d.extend(0u16.to_be_bytes());
    d.extend(count.to_be_bytes());
    d.extend(strings.to_be_bytes());
    let mut offset = 0u16;
    for (platform, id, bytes) in names {
        let len = u16::try_from(bytes.len()).unwrap();
        for v in [*platform, 1, 0x409, *id, len, offset] {
            d.extend(v.to_be_bytes());
        }
        offset += len;
    }
    for (_, _, bytes) in names {
        d.extend(bytes);
    }
    d
}

fn utf16(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_be_bytes).collect()
}

#[test]
fn the_font_family_comes_from_the_name_table() {
    let font = font_with_names(&[
        (1, 1, b"Mac Name".to_vec()),
        (3, 4, utf16("Anton Regular")),
        (3, 1, utf16("Anton")),
    ]);
    assert_eq!(font_family(&font).as_deref(), Some("Anton"));
    let mac_only = font_with_names(&[(1, 1, b"Impact".to_vec())]);
    assert_eq!(font_family(&mac_only).as_deref(), Some("Impact"));
    assert_eq!(
        font_family(&font_with_names(&[(3, 4, utf16("Full"))])),
        None
    );
    assert_eq!(font_family(b"OTTO"), None);
    assert_eq!(font_family(&font[..40]), None, "cut off");

    let tmp = tempfile::tempdir().unwrap();
    let assets = tmp.path().join("assets");
    write(&assets.join("fonts/Anton-Regular.ttf"), &font);
    assert_eq!(
        list(&assets, Kind::Font)[0].family.as_deref(),
        Some("Anton")
    );
}

#[test]
fn a_real_font_names_its_family() {
    let arial = Path::new("C:/Windows/Fonts/arial.ttf");
    let Ok(data) = std::fs::read(arial) else {
        eprintln!("no Arial on this system, skipped");
        return;
    };
    assert_eq!(font_family(&data).as_deref(), Some("Arial"));
}

#[test]
fn removing_a_folder_stays_inside_the_kind_folder() {
    let tmp = tempfile::tempdir().unwrap();
    let assets = tmp.path().join("assets");
    write(&assets.join("music/Chill/a.mp3"), b"a");
    write(&assets.join("music/Chill/deep/b.mp3"), b"b");
    write(&assets.join("music/Pack/Sub/c.mp3"), b"c");
    write(&assets.join("music/keep.mp3"), b"k");
    let outside = write(&tmp.path().join("Music/x.mp3"), b"x");

    for bad in [
        "",
        "..",
        "../Music",
        "/",
        "Chill/../..",
        "keep.mp3",
        "Missing",
    ] {
        assert!(remove_folder(&assets, Kind::Music, bad).is_err(), "{bad:?}");
    }
    assert!(
        remove_folder(&assets, Kind::Sfx, "Chill").is_err(),
        "only in its own kind"
    );
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(tmp.path().join("Music"), assets.join("music/Link")).unwrap();
        assert!(
            remove_folder(&assets, Kind::Music, "Link").is_err(),
            "a link is not followed"
        );
    }
    assert!(outside.is_file());

    remove_folder(&assets, Kind::Music, "Chill").unwrap();
    assert!(!assets.join("music/Chill").exists());
    remove_folder(&assets, Kind::Music, "Pack/Sub").unwrap();
    assert!(!assets.join("music/Pack").exists(), "empty parents removed");
    assert!(assets.join("music/keep.mp3").is_file());
    assert!(outside.is_file());
}

#[test]
fn installed_fonts_are_listed_once_per_family_from_their_name_table() {
    let tmp = tempfile::tempdir().unwrap();
    let system = tmp.path().join("Fonts");
    let user = tmp.path().join("UserFonts");
    write(
        &system.join("arial.ttf"),
        &font_with_names(&[(3, 1, utf16("Arial"))]),
    );
    write(
        &system.join("arialbd.ttf"),
        &font_with_names(&[(3, 1, utf16("Arial"))]),
    );
    write(
        &system.join("Supplemental/Impact.ttf"),
        &font_with_names(&[(3, 1, utf16("Impact"))]),
    );
    write(
        &system.join("a/b/Deep.ttf"),
        &font_with_names(&[(3, 1, utf16("Deep"))]),
    );
    write(&system.join("broken.ttf"), b"not a font");
    write(&system.join("readme.txt"), b"x");
    write(
        &user.join("Anton-Regular.otf"),
        &font_with_names(&[(3, 1, utf16("anton"))]),
    );

    let dirs = [system.clone(), user.clone(), tmp.path().join("missing")];
    let fonts = installed_fonts(&dirs, 1);
    let listed: Vec<_> = fonts
        .iter()
        .map(|f| {
            (
                f.family.as_str(),
                f.path.file_name().unwrap().to_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        listed,
        [
            ("anton", "Anton-Regular.otf"),
            ("Arial", "arial.ttf"),
            ("Impact", "Impact.ttf")
        ],
        "one level of subfolders, sorted by family, the shortest file per family"
    );
    assert!(
        installed_fonts(&dirs, 2).iter().any(|f| f.family == "Deep"),
        "two levels on Linux"
    );
    assert_eq!(
        font_family_of_file(&system.join("arial.ttf")).as_deref(),
        Some("Arial")
    );
}

#[test]
#[ignore = "reads the fonts installed on this computer"]
fn lists_the_fonts_installed_here() {
    let platform = crate::platform::current();
    let dirs = platform.font_dirs();
    let started = std::time::Instant::now();
    let fonts = installed_fonts(&dirs, platform.font_depth());
    println!(
        "{} families from {dirs:?} in {:?}; e.g. {:?}",
        fonts.len(),
        started.elapsed(),
        fonts.iter().take(5).map(|f| &f.family).collect::<Vec<_>>()
    );
    assert!(
        fonts
            .iter()
            .any(|f| f.family == "Impact" || f.family == "Arial")
    );
}
