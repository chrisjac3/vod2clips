use super::*;

fn original() -> Value {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../core/tests/fixtures/pipeline_config.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn original_config_round_trips_without_losing_anything() {
    let (migrated, from) = migrate(original()).unwrap();
    assert_eq!(from, 0);
    let config = parse(migrated).expect("original shape is valid");
    let out = serde_json::to_value(&config).unwrap();
    let orig = original();
    for (key, value) in orig.as_object().unwrap() {
        assert_eq!(&out["pipeline"][key], value, "pipeline.{key}");
    }
    // Only keys the original lacks are added (channel style for the prompt, #8).
    let added: Vec<_> = out["pipeline"]
        .as_object()
        .unwrap()
        .keys()
        .filter(|k| !orig.as_object().unwrap().contains_key(*k))
        .collect();
    assert_eq!(added, ["prompt"]);
    assert_eq!(parse(out).unwrap(), config);
}

#[test]
fn defaults_match_the_original_pipeline() {
    let defaults = serde_json::to_value(Pipeline::default()).unwrap();
    for (key, value) in original().as_object().unwrap() {
        if matches!(key.as_str(), "channel" | "chat_reactions" | "overlay") {
            continue; // personal values, and the overlay path is relative to the assets folder now
        }
        assert_eq!(&defaults[key], value, "default of {key}");
    }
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
    write_core_config(&Pipeline::default(), &paths, &file).unwrap();
    let snap: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(snap["clips_per_vod"], json!(10));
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
