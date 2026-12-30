//! Golden SHA-256 and synthetic unit tests for BC7 JT30, visual effects, and UI exports.

#[cfg(feature = "real-assets")]
fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64) * 8;
    let mut padded = data.to_vec();
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in padded.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (i, word) in chunk.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(*word);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        let delta = [a, b, c, d, e, f, g, hh];
        for i in 0..8 {
            h[i] = h[i].wrapping_add(delta[i]);
        }
    }
    let mut out = String::with_capacity(64);
    for word in h {
        use std::fmt::Write;
        let _ = write!(&mut out, "{word:08x}");
    }
    out
}

#[test]
fn synthetic_batch_kind_and_effects_ui_helpers() {
    use aika_convert::BatchKind;
    for s in [
        "textures",
        "tables",
        "meshes",
        "characters",
        "animations",
        "maps",
        "effects",
        "ui",
    ] {
        assert!(BatchKind::parse(s).is_some(), "expected valid kind {s}");
    }
    assert!(BatchKind::parse("unknown").is_none());
}

#[test]
fn skill_effect_json_pairs_tags_and_ids_by_slot() {
    use aika_formats::effects::{parse_skill_effects, SKILL_EFFECT_RECORD};

    let mut row = [0u8; SKILL_EFFECT_RECORD];
    row[6..22].copy_from_slice(b"MBPDTCMBPDTCMBS?");
    for (pair, id) in row[22..54].as_chunks_mut::<2>().0.iter_mut().zip(1u16..=16) {
        pair.copy_from_slice(&id.to_le_bytes());
    }
    let records = parse_skill_effects(&row).unwrap();
    let json = serde_json::to_value(&records[0]).unwrap();
    assert_eq!(json["effect_types"], serde_json::json!(&row[6..22]));
    assert_eq!(
        json["effect_ids"],
        serde_json::json!((1..=16).collect::<Vec<_>>())
    );
    assert_eq!(json["raw_u32_head"][0], 0);
    assert_eq!(json["id"], 0);
}

#[test]
fn all_json_export_categories_are_strict_utf8_no_bom_lf_and_snake_case() {
    use aika_convert::{
        AttSummaryJson, AudioExportReport, BatchKindReport, ClipEventsSidecar, ExportManifest,
        ExportedEffectJson, ManifestEntry, NameCollision, NavMeshJson, PlacedObjectJson,
        UiExportReport,
    };
    use serde_json::Value;

    fn assert_strict_utf8_json(label: &str, json_bytes: &[u8]) {
        assert!(
            !json_bytes.starts_with(&[0xEF, 0xBB, 0xBF]),
            "{label}: must not contain UTF-8 BOM"
        );
        assert!(
            !json_bytes.contains(&b'\r'),
            "{label}: must use LF line endings only"
        );
        let text = std::str::from_utf8(json_bytes)
            .unwrap_or_else(|e| panic!("{label}: invalid UTF-8: {e}"));
        let val: Value =
            serde_json::from_str(text).unwrap_or_else(|e| panic!("{label}: invalid JSON: {e}"));
        fn check_keys(label: &str, v: &Value) {
            match v {
                Value::Object(map) => {
                    for (k, child) in map {
                        assert!(
                            k.chars()
                                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'),
                            "{label}: non-snake_case JSON key `{k}`"
                        );
                        check_keys(label, child);
                    }
                }
                Value::Array(arr) => {
                    for item in arr {
                        check_keys(label, item);
                    }
                }
                _ => {}
            }
        }
        check_keys(label, &val);
    }

    let samples: Vec<(&str, Vec<u8>)> = vec![
        (
            "manifest",
            serde_json::to_vec_pretty(&ExportManifest {
                entries: vec![ManifestEntry {
                    original_name: "Objects/kahlF0001.MS3".into(),
                    exported_name: "objects/kahl_f_0001.glb".into(),
                    kind: "mesh".into(),
                }],
                collisions: vec![NameCollision {
                    original_name: "Objects/kahlF0001_.MS3".into(),
                    base_name: "objects/kahl_f_0001.glb".into(),
                    resolved_name: "objects/kahl_f_0001_2.glb".into(),
                    kind: "mesh".into(),
                }],
            })
            .expect("manifest"),
        ),
        (
            "clip_events",
            serde_json::to_vec_pretty(&ClipEventsSidecar {
                clip_name: "attack_1_01_mt_030106".into(),
                source_stem: "MT030106".into(),
                source_version: 2,
                fps: 30.0,
                num_frames: 20,
                events: Vec::new(),
                trail_windows: Vec::new(),
            })
            .expect("events"),
        ),
        (
            "placed_object",
            serde_json::to_vec_pretty(&PlacedObjectJson {
                mesh_id: 1,
                mesh_name: Some("objects_rock_ms_3".into()),
                resolved: true,
                translation: [0.0, 0.0, 0.0],
                rotation_xyzw: [0.0, 0.0, 0.0, 1.0],
                scale: [1.0, 1.0, 1.0],
                height_offset_m: 0.0,
            })
            .expect("placed_object"),
        ),
        (
            "att_summary",
            serde_json::to_vec_pretty(&AttSummaryJson {
                sector: "z_010101".into(),
                width: 256,
                height: 256,
                walkable_cells: 65536,
                blocked_cells: 0,
                value_histogram: Default::default(),
                bit_counts: Default::default(),
                bit_names: Default::default(),
            })
            .expect("att"),
        ),
        (
            "navmesh",
            serde_json::to_vec_pretty(&NavMeshJson {
                sector: "z_010101".into(),
                sector_x: 1,
                sector_y: 1,
                vertices: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]],
                triangles: vec![[0, 1, 2]],
            })
            .expect("navmesh"),
        ),
        (
            "effect",
            serde_json::to_vec_pretty(&ExportedEffectJson {
                kind: "mesh_effect".into(),
                id: 1,
                mesh_id: Some(1),
                mesh_path: Some("Objects/fx.MS3".into()),
                texture_id: Some(1),
                texture_path: Some("Effect/fx.jit".into()),
                blend_mode: 1,
                cull_distance: 50.0,
                keyframe_count: 1,
                offset_xyz: [0.0, 0.0, 0.0],
                timing_ms: [0, 0, 0],
                keyframes: vec![],
                approximation_note: "exact".into(),
            })
            .expect("effect"),
        ),
        (
            "ui_report",
            serde_json::to_vec_pretty(&UiExportReport {
                atlases_exported: 12,
                items_total: 100,
                items_with_icon_id: 90,
                items_icon_resolved: 90,
                icon_crops_written: 10,
                strdef_entries: 50,
                ui_textures_listed: 20,
                dat_files_exported: 5,
                scene_layouts_exported: vec![("login_scene_0".into(), 6)],
                encoding_counts: Default::default(),
            })
            .expect("ui"),
        ),
        (
            "audio_report",
            serde_json::to_vec_pretty(&AudioExportReport {
                sound_mp3: 10,
                sound_wav: 2,
                sound_other_skipped: 0,
                bgm_mp3: 5,
                shader_bins_inventoried: 10,
            })
            .expect("audio"),
        ),
        (
            "batch_report",
            serde_json::to_vec_pretty(&BatchKindReport {
                kind: "meshes".into(),
                total: 1,
                converted: 1,
                skipped: 0,
                failed: 0,
                output_bytes: 128,
                elapsed_secs: 0.01,
                collisions: Vec::new(),
                failures: Vec::new(),
            })
            .expect("batch"),
        ),
    ];

    for (label, bytes) in &samples {
        assert_strict_utf8_json(label, bytes);
    }
}

#[cfg(feature = "real-assets")]
#[test]
fn verify_golden_effects_ui_hashes_against_configured_client() {
    use aika_convert::{
        audit_client_effects, export_effect_samples, export_ui_assets, DetectionOutcome,
        ProfileRegistry,
    };
    use aika_profile::resolve_client;
    use std::fs;
    use std::path::PathBuf;

    let resolved = match resolve_client(None, None, None) {
        Ok(r) if r.path.is_dir() => r,
        _ => {
            eprintln!(
                "skipping golden effects/UI test: configure AIKA_CLIENT_DIR or aika.toml to run"
            );
            return;
        }
    };

    let reg = ProfileRegistry::load_with_extra_dir(resolved.extra_profiles_dir.as_deref())
        .expect("registry");
    let profile = match reg.detect(&resolved.path).expect("detect").outcome {
        DetectionOutcome::Matched(prof) => *prof,
        other => panic!("expected matched profile, got {other:?}"),
    };

    let eff_audit = audit_client_effects(&resolved.path);
    assert_eq!(eff_audit.tables_failed, 0);
    assert_eq!(eff_audit.jt30_bc7_decoded, 2);
    assert_eq!(eff_audit.jt3_null_corrupt, 1);

    let golden_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("tests")
        .join("golden")
        .join("effects_ui.sha256");
    let content = fs::read_to_string(&golden_path).expect("read tests/golden/effects_ui.sha256");
    let entries: Vec<(String, String, String)> = content
        .lines()
        .filter_map(|l| {
            let s = l.trim();
            if s.is_empty() || s.starts_with('#') {
                return None;
            }
            let p: Vec<&str> = s.split_whitespace().collect();
            if p.len() >= 4 && p[1] == profile.id {
                Some((p[2].to_string(), p[3].to_string(), p[0].to_string()))
            } else {
                None
            }
        })
        .collect();
    if entries.is_empty() {
        eprintln!(
            "skipping golden effects/UI test: no entries for profile '{}'",
            profile.id
        );
        return;
    }

    let tmp_base = std::env::temp_dir().join(format!("aika_effects_ui_golden_{}", profile.id));
    let ui_out = tmp_base.join("ui");
    let eff_out = tmp_base.join("effects");
    let _ = fs::remove_dir_all(&tmp_base);
    export_ui_assets(&resolved.path, &profile, &ui_out, 5).expect("ui export");
    export_effect_samples(&resolved.path, &profile, &eff_out, 30).expect("eff export");

    let update = std::env::var("AIKA_UPDATE_GOLDENS").is_ok();
    let mut new_hashes = std::collections::BTreeMap::new();
    for (kind, fname, expected) in &entries {
        let p = if kind == "ui" {
            ui_out.join(fname)
        } else {
            eff_out.join(fname)
        };
        let bytes = fs::read(&p).unwrap_or_else(|e| panic!("read {}: {e}", p.display()));
        let actual = sha256_hex(&bytes);
        if update {
            new_hashes.insert((kind.clone(), fname.clone()), actual);
        } else {
            assert_eq!(
                actual, *expected,
                "golden effects/UI SHA-256 mismatch for {}/{kind}/{fname}",
                profile.id
            );
        }
    }
    if update && !new_hashes.is_empty() {
        let mut out_lines = Vec::new();
        for line in content.lines() {
            let p: Vec<&str> = line.split_whitespace().collect();
            if p.len() >= 4 && p[1] == profile.id {
                if let Some(h) = new_hashes.get(&(p[2].to_string(), p[3].to_string())) {
                    out_lines.push(format!("{h}  {}  {}  {}", p[1], p[2], p[3]));
                    continue;
                }
            }
            out_lines.push(line.to_string());
        }
        fs::write(&golden_path, format!("{}\n", out_lines.join("\n"))).expect("write golden");
    }
    let _ = fs::remove_dir_all(&tmp_base);
}
