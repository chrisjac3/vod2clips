use super::*;

fn original() -> Value {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../core/tests/fixtures/pipeline_config.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn editor_export_is_off_for_new_configs() {
    assert!(!Pipeline::default().resolve_export.enabled);
}

#[test]
fn original_config_round_trips_without_losing_anything() {
    let (migrated, from) = migrate(original()).unwrap();
    assert_eq!(from, 0);
    let config = parse(migrated).expect("original shape is valid");
    let mut out = serde_json::to_value(&config).unwrap();
    // Added inside a group: music of the clip's own (#238), on also for configs without the key
    let skip = out["pipeline"]["audio"]
        .as_object_mut()
        .unwrap()
        .remove("skip_if_music");
    assert_eq!(skip, Some(json!(true)));
    // The logo's new keys (#221): an image, in the split layout only, as in the original
    let logo = out["pipeline"]["overlay"].as_object_mut().unwrap();
    let added = ["layouts", "source", "name_style"].map(|k| logo.remove(k));
    assert_eq!(
        added,
        [
            Some(json!("split")),
            Some(json!("image")),
            Some(json!("outline"))
        ]
    );
    // The word highlight in Resolve (#40) is off for configs without the key
    let highlight = out["pipeline"]["resolve_export"]
        .as_object_mut()
        .unwrap()
        .remove("word_highlight");
    assert_eq!(highlight, Some(json!(false)));
    let orig = original();
    for (key, value) in orig.as_object().unwrap() {
        assert_eq!(&out["pipeline"][key], value, "pipeline.{key}");
    }
    out["pipeline"]["audio"]["skip_if_music"] = json!(true);
    out["pipeline"]["overlay"]["layouts"] = json!("split");
    out["pipeline"]["overlay"]["source"] = json!("image");
    out["pipeline"]["overlay"]["name_style"] = json!("outline");
    // Only keys the original lacks are added (channel style for the prompt, #8; audio-only
    // download, #160, on also for configs without the key; parallel rendering, #331; editor
    // previews, #299).
    let added: Vec<_> = out["pipeline"]
        .as_object()
        .unwrap()
        .keys()
        .filter(|k| !orig.as_object().unwrap().contains_key(*k))
        .collect();
    assert_eq!(
        added,
        [
            "ai",
            "camera",
            "cuts",
            "download_audio_only",
            "keep_editor_previews",
            "parallel_renders",
            "prompt",
            "transcribe",
            "triggers"
        ]
    );
    assert_eq!(out["pipeline"]["download_audio_only"], json!(true));
    assert_eq!(parse(out).unwrap(), config);
}

#[test]
fn defaults_match_the_original_pipeline() {
    let mut defaults = serde_json::to_value(Pipeline::default()).unwrap();
    defaults["audio"]
        .as_object_mut()
        .unwrap()
        .remove("skip_if_music"); // #238, not in the original
    for (key, value) in original().as_object().unwrap() {
        if matches!(key.as_str(), "channel" | "chat_reactions" | "overlay") {
            continue; // personal values, and the overlay path is relative to the assets folder now
        }
        if key == "resolve_export" {
            continue; // off for new configs (#235); existing configs keep their value
        }
        assert_eq!(&defaults[key], value, "default of {key}");
    }
}

#[test]
fn close_to_tray_is_off_by_default_and_round_trips() {
    let config = parse(json!({ "schema_version": 1 })).unwrap();
    assert!(!config.app.close_to_tray);
    assert!(config.app.notifications, "notifications are on by default");
    let config = parse(json!({ "schema_version": 1, "app": { "locale": "de" } })).unwrap();
    assert!(
        config.app.notifications,
        "a file without the key keeps them on"
    );
    let config = parse(json!({ "schema_version": 1, "app": { "close_to_tray": true } })).unwrap();
    assert!(config.app.close_to_tray);
    assert_eq!(
        serde_json::to_value(&config).unwrap()["app"]["close_to_tray"],
        json!(true)
    );
}

#[test]
fn daily_check_is_off_and_its_time_is_checked() {
    let config = parse(json!({ "schema_version": 1 })).unwrap();
    assert_eq!(config.app.daily_check, DailyCheck::Off);
    assert_eq!(parse_time(&config.app.daily_check_time), Some((6, 0)));
    let mut config =
        parse(json!({ "schema_version": 1, "app": { "daily_check": "task", "daily_check_time": "23:59" } }))
            .unwrap();
    assert_eq!(config.app.daily_check, DailyCheck::Task);
    assert_eq!(validate(&config), []);
    for bad in ["24:00", "6:00", "06:60", "noon", ""] {
        config.app.daily_check_time = bad.into();
        let errors = validate(&config);
        assert_eq!(errors[0].path, "app.daily_check_time", "{bad}");
    }
    assert!(parse(json!({ "schema_version": 1, "app": { "daily_check": "hourly" } })).is_err());
}

#[test]
fn unknown_keys_survive_at_every_level() {
    let mut doc = json!({ "schema_version": 1, "future": [1], "pipeline": original() });
    doc["pipeline"]["new_option"] = json!("x");
    doc["pipeline"]["audio"]["new_audio"] = json!(true);
    doc["app"] = json!({ "theme": "dark" });
    let config = parse(doc.clone()).unwrap();
    let out = serde_json::to_value(&config).unwrap();
    assert_eq!(out["future"], json!([1]));
    assert_eq!(out["pipeline"]["new_option"], json!("x"));
    assert_eq!(out["pipeline"]["audio"]["new_audio"], json!(true));
    assert_eq!(out["app"]["theme"], json!("dark"));
}

#[test]
fn type_errors_name_the_field() {
    let mut doc = json!({ "schema_version": 1, "pipeline": original() });
    doc["pipeline"]["audio"]["sfx_volume"] = json!("loud");
    let Err(ConfigError::Invalid(errors)) = parse(doc) else {
        panic!("accepted a string volume")
    };
    assert_eq!(errors[0].path, "pipeline.audio.sfx_volume");
    assert!(
        errors[0].message.contains("invalid type"),
        "{}",
        errors[0].message
    );
}

#[test]
fn value_errors_list_every_field_with_a_message() {
    let mut doc = json!({ "schema_version": 1, "pipeline": original() });
    let p = &mut doc["pipeline"];
    p["clip_min_seconds"] = json!(50);
    p["layout"] = json!("diagonal");
    p["subtitles"]["highlight_color"] = json!("pink");
    p["chat_reactions"][0] = json!(" ");
    p["channel"] = json!("not a channel!");
    let Err(ConfigError::Invalid(errors)) = parse(doc) else {
        panic!("accepted invalid values")
    };
    let paths: Vec<_> = errors.iter().map(|e| e.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "pipeline.channel",
            "pipeline.clip_max_seconds",
            "pipeline.chat_reactions[0]",
            "pipeline.layout",
            "pipeline.subtitles.highlight_color",
        ]
    );
    assert!(
        errors[3]
            .to_string()
            .contains("must be one of auto, split, blur, crop")
    );
}

#[test]
fn migration_from_the_original_keeps_a_backup() {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().join("config.json"));
    let before = serde_json::to_string_pretty(&original()).unwrap();
    std::fs::write(store.path(), &before).unwrap();

    let config = store.load().unwrap();
    assert_eq!(config.schema_version, SCHEMA_VERSION);
    assert_eq!(config.pipeline.channel, "examplechannel");
    assert_eq!(
        std::fs::read_to_string(store.backup_path(0)).unwrap(),
        before
    );
    let saved: Value =
        serde_json::from_str(&std::fs::read_to_string(store.path()).unwrap()).unwrap();
    assert_eq!(saved["schema_version"], json!(1));
    assert_eq!(saved["pipeline"]["clips_per_vod"], json!(10));

    // A second load finds nothing to migrate and leaves the backup alone.
    std::fs::remove_file(store.backup_path(0)).unwrap();
    assert_eq!(store.load().unwrap(), config);
    assert!(!store.backup_path(0).exists());
}

#[test]
fn missing_file_gives_defaults_and_newer_files_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().join("sub").join("config.json"));
    assert_eq!(store.load().unwrap(), Config::default());
    store.save(&Config::default()).unwrap();
    assert!(store.path().exists());

    std::fs::write(store.path(), r#"{"schema_version": 99}"#).unwrap();
    assert!(matches!(store.load(), Err(ConfigError::TooNew(99))));
    std::fs::write(store.path(), "{ not json").unwrap();
    assert!(matches!(store.load(), Err(ConfigError::Syntax(_))));
}

#[test]
fn save_refuses_invalid_settings() {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().join("config.json"));
    let mut config = Config::default();
    config.pipeline.audio.music_lufs = 0;
    assert!(
        matches!(store.save(&config), Err(ConfigError::Invalid(e)) if e[0].path == "pipeline.audio.music_lufs")
    );
    assert!(!store.path().exists());
}

#[test]
fn core_snapshot_has_pipeline_keys_and_paths() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("run").join("core-config.json");
    let paths = CorePaths {
        data: "D:/v2c/data".into(),
        output: "D:/Videos/VOD2Clips".into(),
        logs: "D:/v2c/logs".into(),
        assets: "D:/v2c/assets".into(),
        models: "D:/v2c/models".into(),
        ffmpeg: Some("D:/v2c/tools/ffmpeg.exe".into()),
        ..CorePaths::default()
    };
    write_core_config(
        &Pipeline::default(),
        &paths,
        &[],
        &[],
        &SelectionHints::default(),
        &file,
    )
    .unwrap();
    let snap: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(snap["clips_per_vod"], json!(10));
    assert_eq!(snap["references"], json!([]));
    assert_eq!(snap["paths"]["data"], json!("D:/v2c/data"));
    assert_eq!(snap["paths"]["ffmpeg"], json!("D:/v2c/tools/ffmpeg.exe"));
    assert!(
        snap["paths"].get("claude").is_none(),
        "unset binaries are searched on PATH by the core"
    );
    assert!(snap.get("schema_version").is_none() && snap.get("app").is_none());
}

#[test]
fn json_schema_describes_the_settings() {
    let schema = json_schema();
    assert_eq!(schema["title"], json!("Config"));
    let pipeline = &schema["$defs"]["Pipeline"]["properties"];
    assert!(pipeline["clips_per_vod"].is_object());
    assert!(pipeline["audio"].is_object());
    assert!(pipeline["clip_min_seconds"].is_object());
}

#[test]
fn the_newer_checks_cover_title_facecam_and_denoise() {
    let mut p = Pipeline::default();
    p.title_overlay.position = "left".into();
    p.title_overlay.size = 5;
    p.facecam_detect.cam_zoom = 0.5;
    p.denoise.light_nr = 0;
    p.subtitles.font = " ".into();
    p.whisper_model_cpu = String::new();
    let config = Config {
        pipeline: p,
        ..Config::default()
    };
    let paths: Vec<_> = validate(&config).into_iter().map(|e| e.path).collect();
    assert_eq!(
        paths,
        [
            "pipeline.whisper_model_cpu",
            "pipeline.facecam_detect.cam_zoom",
            "pipeline.subtitles.font",
            "pipeline.title_overlay.size",
            "pipeline.title_overlay.position",
            "pipeline.denoise.light_nr",
        ]
    );
    assert!(
        validate(&Config::default()).is_empty(),
        "the defaults are valid"
    );
}

/// Every key of the settings has a field on the settings page, and every field names a key.
#[test]
fn the_settings_page_covers_every_key() {
    fn leaves(prefix: &str, value: &Value, out: &mut Vec<String>) {
        match value {
            Value::Object(map) => {
                for (k, v) in map {
                    leaves(&format!("{prefix}.{k}"), v, out);
                }
            }
            _ => out.push(prefix.to_owned()),
        }
    }
    let page = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../app/src/lib/settings/fields.ts"),
    )
    .unwrap();
    let fields: Vec<String> = regex::Regex::new(r"\bp\('([^']+)'")
        .unwrap()
        .captures_iter(&page)
        .map(|c| format!("pipeline.{}", &c[1]))
        .collect();
    let mut keys = Vec::new();
    leaves(
        "pipeline",
        &serde_json::to_value(Pipeline::default()).unwrap(),
        &mut keys,
    );
    let missing: Vec<_> = keys.iter().filter(|k| !fields.contains(k)).collect();
    // Stored only when set, so the defaults do not have them
    let optional = ["pipeline.title_overlay.font"];
    let unknown: Vec<_> = fields
        .iter()
        .filter(|f| !keys.contains(f) && !optional.contains(&f.as_str()))
        .collect();
    assert!(missing.is_empty(), "keys without a field: {missing:?}");
    assert!(unknown.is_empty(), "fields without a key: {unknown:?}");
}

#[test]
fn the_ai_is_claude_unless_chosen_and_a_local_one_stays_on_this_computer() {
    let ai = |value: Value| parse(json!({ "schema_version": 1, "pipeline": { "ai": value } }));
    assert_eq!(ai(json!({})).unwrap().pipeline.ai.provider, "claude");
    assert!(ai(json!({ "provider": "codex" })).is_ok());
    assert!(ai(json!({ "provider": "other" })).is_err());
    assert!(ai(json!({ "provider": "local" })).is_err(), "needs a model");
    assert!(ai(json!({ "provider": "local", "local_model": "m" })).is_ok());
    assert!(ai(json!({ "local_url": "http://example.com/v1" })).is_err());
}

#[test]
fn transcript_corrections_need_a_wrong_word() {
    let mut config = Config::default();
    config.pipeline.transcribe.hotwords = vec!["dozytv".into(), " ".into()];
    config.pipeline.transcribe.replacements = vec![
        "dosie = Dosi".into(),
        "no separator".into(),
        " = empty".into(),
        "gg=".into(),
    ];
    let fields: Vec<_> = validate(&config).into_iter().map(|e| e.path).collect();
    assert_eq!(
        fields,
        [
            "pipeline.transcribe.hotwords[1]",
            "pipeline.transcribe.replacements[1]",
            "pipeline.transcribe.replacements[2]",
        ]
    );
}

#[test]
fn cut_padding_must_leave_part_of_the_pause() {
    let mut config = Config::default();
    assert_eq!(validate(&config), []);
    config.pipeline.cuts.min_pause_seconds = 0.2;
    config.pipeline.cuts.padding_seconds = 0.5;
    let fields: Vec<_> = validate(&config).into_iter().map(|e| e.path).collect();
    assert_eq!(
        fields,
        [
            "pipeline.cuts.min_pause_seconds",
            "pipeline.cuts.padding_seconds"
        ]
    );
}

#[test]
fn the_hook_font_is_stored_only_when_chosen() {
    let config = parse(json!({ "schema_version": 1 })).unwrap();
    assert_eq!(config.pipeline.title_overlay.font, "");
    let out = serde_json::to_value(&config).unwrap();
    assert!(out["pipeline"]["title_overlay"].get("font").is_none());
    let chosen = parse(json!({
        "schema_version": 1,
        "pipeline": { "title_overlay": { "font": "Arial" } }
    }))
    .unwrap();
    assert_eq!(chosen.pipeline.title_overlay.font, "Arial");
    assert_eq!(
        serde_json::to_value(&chosen).unwrap()["pipeline"]["title_overlay"]["font"],
        "Arial"
    );
}

#[test]
fn trigger_phrases_are_on_and_checked() {
    let mut config = Config::default();
    assert!(config.pipeline.triggers.enabled);
    assert!(
        config
            .pipeline
            .triggers
            .phrases
            .contains(&"clip das".into())
    );
    config.pipeline.triggers.lead_seconds = 2;
    config.pipeline.triggers.phrases = vec![" ".into()];
    let fields: Vec<_> = validate(&config).into_iter().map(|e| e.path).collect();
    assert_eq!(
        fields,
        [
            "pipeline.triggers.lead_seconds",
            "pipeline.triggers.phrases"
        ]
    );
    config.pipeline.triggers.enabled = false;
    config.pipeline.triggers.lead_seconds = 35;
    assert_eq!(validate(&config), []);
}

#[test]
fn a_logo_is_placed_with_both_coordinates_inside_the_frame() {
    let logo =
        |value: Value| parse(json!({ "schema_version": 1, "pipeline": { "overlay": value } }));
    let config = logo(json!({ "file": "overlay/Logo.png" })).unwrap();
    assert_eq!(config.pipeline.overlay.layouts, "split");
    let out = serde_json::to_value(&config).unwrap();
    assert!(
        out["pipeline"]["overlay"].get("x").is_none(),
        "no position is stored"
    );
    let placed = json!({ "file": "a.png", "x": 900.0, "y": 200.0, "width": 200, "layouts": "all" });
    assert!(logo(placed).is_ok());
    let paths = |value: Value| match logo(value) {
        Err(ConfigError::Invalid(errors)) => errors.into_iter().map(|e| e.path).collect::<Vec<_>>(),
        other => panic!("expected invalid settings, got {other:?}"),
    };
    assert_eq!(paths(json!({ "x": 10.0 })), ["pipeline.overlay.y"]);
    // The channel name needs no file; an image does
    assert!(logo(json!({ "source": "name", "file": "", "name_style": "box" })).is_ok());
    assert_eq!(paths(json!({ "file": "" })), ["pipeline.overlay.file"]);
    assert_eq!(
        paths(json!({ "source": "text", "name_style": "neon" })),
        ["pipeline.overlay.source", "pipeline.overlay.name_style"]
    );
    assert_eq!(
        paths(json!({ "x": -1.0, "y": 2000.0, "width": 8, "layouts": "blur" })),
        [
            "pipeline.overlay.layouts",
            "pipeline.overlay.x",
            "pipeline.overlay.y",
            "pipeline.overlay.width"
        ]
    );
}

#[test]
fn output_folder_must_not_open_the_whole_disk() {
    let (root, home, system) = if cfg!(windows) {
        (r"D:\", r"C:\Users\Demo", r"C:\Windows\Temp")
    } else {
        ("/", "/home/demo", "/etc/clips")
    };
    let home = Path::new(home);
    let refused = |dir: &str| unsafe_output_dir(Path::new(dir), Some(home));
    assert!(refused(root).is_some());
    assert!(refused(&home.display().to_string()).is_some());
    assert!(refused(&format!("{}/.", home.display())).is_some());
    assert!(refused(&home.parent().unwrap().display().to_string()).is_some());
    assert!(refused(system).is_some());
    assert!(refused("clips").is_some());
    let up = home.join("Videos").join("..").join("..");
    assert!(refused(&up.display().to_string()).is_some());
    assert_eq!(
        refused(&home.join("Videos").join("VOD2Clips").display().to_string()),
        None
    );
    if cfg!(windows) {
        assert!(
            refused(r"c:\users\demo").is_some(),
            "Windows paths ignore case"
        );
        assert_eq!(refused(r"E:\Clips"), None);
    }

    let mut config = Config::default();
    config.app.output_dir = root.into();
    assert!(validate(&config).iter().any(|e| e.path == "app.output_dir"));
    config.app.output_dir = String::new();
    assert!(!validate(&config).iter().any(|e| e.path == "app.output_dir"));
}
