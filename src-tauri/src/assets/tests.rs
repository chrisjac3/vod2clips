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
fn overlays_must_be_full_frame_pngs_with_alpha() {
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
    assert!(ok(png(1920, 1080, 6, &[])).unwrap().contains("1920×1080"));
    assert!(ok(b"GIF89a....".to_vec()).unwrap().contains("not a PNG"));
    let jpg = write(&tmp.path().join("o.jpg"), b"x");
    assert!(check(Kind::Overlay, &jpg).unwrap().contains("allowed: png"));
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
    write(
        &assets.join("overlay/old/small.png"),
        &png(540, 960, 6, &[]),
    );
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
