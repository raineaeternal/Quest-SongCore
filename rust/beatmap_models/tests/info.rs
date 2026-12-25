//! Reading both Info.dat formats, and files that are not quite right.

use beatmap_models::{CustomColor, Difficulty, v2, v4};

#[test]
fn reads_v2() {
    let info = v2::Info::from_json(
        r#"{
            "_songName": "Name", "_levelAuthorName": "Mapper", "_beatsPerMinute": 120,
            "_colorSchemes": [{"useOverride": true, "colorScheme": {
                "colorSchemeId": "Id",
                "saberAColor": {"r": 0.5},
                "environmentColor0Boost": {"r": 1, "g": 1, "b": 1, "a": 0}
            }}],
            "_difficultyBeatmapSets": [{
                "_beatmapCharacteristicName": "Standard",
                "_customData": {"_characteristicLabel": "Std"},
                "_difficultyBeatmaps": [{
                    "_difficulty": "Expert+", "_beatmapFilename": "map.dat",
                    "_noteJumpStartBeatOffset": -0.5, "_beatmapColorSchemeIdx": -1,
                    "_customData": {"_colorLeft": {"r": 0.5}, "_oneSaber": true,
                        "_difficultyLabel": "L", "_requirements": ["Chroma"]}
                }]
            }],
            "_customData": {"_contributors": [{"_name": "A", "_iconPath": "a.png"}]}
        }"#,
    )
    .unwrap();
    assert_eq!((&*info.song_name, &*info.level_author_name), ("Name", "Mapper"));
    assert_eq!(info.beats_per_minute, 120.0);
    let scheme = &info.color_schemes[0].color_scheme;
    assert_eq!(scheme.color_scheme_id, "Id");
    let opaque = v2::Color { r: 0.5, g: 0.0, b: 0.0, a: 1.0 };
    assert_eq!(scheme.saber_a_color, Some(opaque));
    assert_eq!(scheme.environment_color0_boost.unwrap().a, 0.0);
    assert_eq!(scheme.saber_b_color, None);
    let set = &info.difficulty_beatmap_sets[0];
    assert_eq!(set.custom_data.characteristic_label.as_deref(), Some("Std"));
    let map = &set.difficulty_beatmaps[0];
    assert_eq!(map.difficulty, Some(Difficulty::ExpertPlus));
    assert_eq!((map.note_jump_start_beat_offset, map.beatmap_color_scheme_idx), (-0.5, -1));
    let left = CustomColor { r: 0.5, ..CustomColor::default() };
    assert_eq!(map.custom_data.colors.color_left, Some(left));
    assert_eq!(map.custom_data.one_saber, Some(true));
    assert_eq!(map.custom_data.difficulty_label.as_deref(), Some("L"));
    assert_eq!(map.custom_data.requirements, ["Chroma"]);
    assert_eq!(info.custom_data.contributors[0].icon_path, "a.png");
}

#[test]
fn reads_v4() {
    let info = v4::Info::from_json(
        r##"{
            "version": "4.0.1",
            "song": {"title": "Title", "subTitle": "Sub"},
            "audio": {"songFilename": "song.ogg", "bpm": 128.5, "lufs": -9},
            "colorSchemes": [{"overrideNotes": true, "saberAColor": "#F00",
                "environmentColor0": "#0F0", "environmentColor1Boost": "#00F"}],
            "difficultyBeatmaps": [{
                "characteristic": "Lawless", "difficulty": "Hard",
                "beatmapAuthors": {"mappers": ["M"]},
                "lightshowDataFilename": "lights",
                "customData": {"envColorLeftBoost": {}, "requirements": ["Chroma"]}
            }],
            "customData": {"characteristicData": [{"characteristic": "Lawless", "iconPath": "i.png"}]}
        }"##,
    )
    .unwrap();
    assert_eq!((&*info.version, &*info.song.sub_title), ("4.0.1", "Sub"));
    assert_eq!((info.audio.bpm, info.audio.lufs), (128.5, -9.0));
    let scheme = &info.color_schemes[0];
    assert!(scheme.override_notes && !scheme.override_lights);
    assert_eq!((&*scheme.saber_a_color, &*scheme.environment_color0), ("#F00", "#0F0"));
    assert_eq!(scheme.environment_color1_boost, "#00F");
    let map = &info.difficulty_beatmaps[0];
    assert_eq!((map.difficulty, &*map.lightshow_data_filename), (Some(Difficulty::Hard), "lights"));
    assert_eq!(map.beatmap_authors.mappers, ["M"]);
    assert_eq!(map.custom_data.requirements, ["Chroma"]);
    assert_eq!(map.custom_data.colors.env_color_left_boost, Some(CustomColor::default()));
    assert_eq!(info.custom_data.characteristic_data[0].icon_path.as_deref(), Some("i.png"));
}

#[test]
fn invalid_members_are_defaults() {
    let info = v2::Info::from_json(
        "\u{feff}{
            \"_songName\": null, \"_beatsPerMinute\": {}, \"_environmentNames\": null,
            \"_customData\": [1], \"_songSubName\": \"a\", \"_songSubName\": \"b\",
            \"_difficultyBeatmapSets\": [null, 5, {\"_difficultyBeatmaps\": [null, {
                \"_difficulty\": \"Impossible\", \"_beatmapFilename\": \"map\",
                \"_customData\": {\"_requirements\": [\"A\", 5], \"_warnings\": 1, \"_colorLeft\": 1}
            }]}]
        }",
    )
    .unwrap();
    assert_eq!((&*info.song_name, &*info.song_sub_name), ("", "b"));
    assert_eq!(info.beats_per_minute, 0.0);
    assert!(info.environment_names.is_empty() && info.custom_data.contributors.is_empty());
    let data = r#"{"_difficultyBeatmapSets": [{"_difficultyBeatmaps": [{"_customData": 5}]}],
        "_customData": {"_contributors": [5, {"_name": "A", "_role": 1}]}}"#;
    let other = v2::Info::from_json(data).unwrap();
    let map = &other.difficulty_beatmap_sets[0].difficulty_beatmaps[0];
    assert_eq!(map.custom_data, v4::DifficultyCustomData::default());
    let contributor = v4::Contributor { name: "A".into(), ..v4::Contributor::default() };
    assert_eq!(other.custom_data.contributors, [contributor]);
    let [set] = &info.difficulty_beatmap_sets[..] else {
        panic!("{:?}", info.difficulty_beatmap_sets);
    };
    let [map] = &set.difficulty_beatmaps[..] else {
        panic!("{:?}", set.difficulty_beatmaps);
    };
    assert_eq!((map.difficulty, &*map.beatmap_filename), (None, "map"));
    assert_eq!(map.custom_data.requirements, ["A"]);
    assert!(map.custom_data.warnings.is_empty() && map.custom_data.colors.color_left.is_none());
}

#[test]
fn only_json_objects_are_valid() {
    for json in ["", "{", "5", "null"] {
        assert!(v2::Info::from_json(json).is_err(), "{json}");
        assert!(v4::Info::from_json(json).is_err(), "{json}");
    }
}
