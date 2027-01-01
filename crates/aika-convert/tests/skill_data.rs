//! Exercise the SkillData JSON contract with synthetic, checksummed tables.
use aika_convert::{export_table_json, ProfileRegistry, TableKind, VersionProfile};
use aika_formats::table::{compute_sum32, encrypt_bytes, CipherKind};
use serde_json::{json, Value};
use std::path::Path;

fn export(profile: &VersionProfile, plain: &[u8]) -> Value {
    let spec = &profile.tables.skill_data;
    let count = plain.len() / spec.record_size;
    let mut file = vec![0u8; profile.table_container.header_len];
    file.extend(encrypt_bytes(plain, CipherKind::BinKey2));
    file.extend(compute_sum32(plain, count, spec.record_size, spec.checksum_start_k).to_le_bytes());
    let (meta, data) = export_table_json(
        TableKind::SkillData,
        &file,
        profile,
        Path::new("SkillData.bin"),
    )
    .unwrap();
    assert!(meta.checksum_ok && meta.roundtrip_ok);
    assert_eq!(meta.total_slots, count);
    serde_json::from_slice(&data).unwrap()
}

#[test]
fn instant_slots_preserve_gaps_repeats_and_unpaired_values() {
    let registry = ProfileRegistry::load_builtins().unwrap();
    let profile = registry.get("header12_suffix6_sl304").unwrap();
    let mut plain = [0u8; 2 * 720];
    let row = &mut plain[720..];
    row[20..24].copy_from_slice(b"Demo");
    // Surround the six words with distinct values to catch one-word shifts.
    for (i, word) in [99u32, 7, 0, 7, 100, 25, 300, 11].into_iter().enumerate() {
        let start = 232 + i * 4;
        row[start..start + 4].copy_from_slice(&word.to_le_bytes());
    }
    let table = export(profile, &plain);
    let records = table["records"].as_array().unwrap();
    assert_eq!(records.len(), 1);
    let r = &records[0];
    assert_eq!(r["id"], 1);
    assert_eq!(r["instant_effect_ids"], json!([7, 0, 7]));
    assert_eq!(r["instant_effect_values"], json!([100, 25, 300]));
    assert_eq!(r["condition_effect_id"], 7);
    assert_eq!(r["damage"], 100);
    assert_eq!(r["additional_damage"], 25);
    assert_eq!(r["effect_ids"], json!([11, 0, 0, 0]));
}

#[test]
fn cast_range_and_cursor_texture_keep_their_legacy_keys() {
    let registry = ProfileRegistry::load_builtins().unwrap();
    let profile = registry.get("header12_suffix11_sl72").unwrap();
    let mut row = [0u8; 720];
    row[84..88].copy_from_slice(b"Demo");
    for (offset, value) in [
        (204, 12u32),
        (208, 4),
        (212, 3),
        (408, 77),
        (412, 513),
        (416, 88),
    ] {
        row[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    let table = export(profile, &row);
    let r = &table["records"][0];
    assert_eq!(r["cast_range"], 12);
    assert_eq!(r["unknown_0xcc"], 12);
    assert_eq!(r["range"], 4);
    assert_eq!(r["damage_range"], 3);
    assert_eq!(r["buff_effect_id"], 77);
    assert_eq!(r["cursor_texture_id"], 513);
    assert_eq!(r["special_effect_id"], 513);
    assert_eq!(r["instant_effect_ids"], json!([0, 0, 0]));
    assert_eq!(r["instant_effect_values"], json!([0, 0, 0]));
}

#[test]
fn instant_fields_use_the_same_offsets_across_supported_record_sizes() {
    let registry = ProfileRegistry::load_builtins().unwrap();
    for (profile_id, size) in [
        ("noheader_item448_skel160", 672),
        ("noheader_item448_skel160", 684),
        ("header12_skel160_sl72", 716),
        ("header12_suffix6_sl304", 720),
    ] {
        let mut profile = registry.get(profile_id).unwrap().clone();
        profile.tables.skill_data.record_size = size;
        let mut row = vec![0u8; size];
        row[20..24].copy_from_slice(b"Demo");
        row[204] = 18;
        row[208] = 6;
        row[212] = 255;
        row[216] = 1;
        row[412] = 42;
        for (i, word) in [5u32, 257, 401, 90_000, 700, u32::MAX]
            .into_iter()
            .enumerate()
        {
            let start = 236 + i * 4;
            row[start..start + 4].copy_from_slice(&word.to_le_bytes());
        }
        let table = export(&profile, &row);
        let r = &table["records"][0];
        assert_eq!(r["instant_effect_ids"], json!([5, 257, 401]));
        assert_eq!(r["instant_effect_values"], json!([90_000, 700, u32::MAX]));
        assert_eq!(r["cast_range"], 18);
        assert_eq!(r["area_radius"], 6);
        assert_eq!(r["raw_success_rate"], 255);
        assert_eq!(r["aggressive_flag"], 1);
        assert_eq!(r["cursor_texture_id"], 42);
    }
}

#[test]
fn area_radius_success_rate_and_aggression_are_independent() {
    let registry = ProfileRegistry::load_builtins().unwrap();
    let profile = registry.get("header12_suffix6_sl304").unwrap();
    // An area support skill, a single-target attack and an area attack.
    let cases = [(6u32, 0u32, 0u32), (0, 255, 1), (4, 73, 1)];
    let mut plain = [0u8; 3 * 720];
    for (row, (radius, rate, flag)) in plain.as_chunks_mut::<720>().0.iter_mut().zip(cases) {
        row[20..24].copy_from_slice(b"Demo");
        row[204..208].copy_from_slice(&12u32.to_le_bytes());
        row[208..212].copy_from_slice(&radius.to_le_bytes());
        row[212..216].copy_from_slice(&rate.to_le_bytes());
        row[216..220].copy_from_slice(&flag.to_le_bytes());
        row[220..224].copy_from_slice(&7u32.to_le_bytes());
    }
    let table = export(profile, &plain);
    let records = table["records"].as_array().unwrap();
    assert_eq!(records.len(), cases.len());
    for (r, (radius, rate, flag)) in records.iter().zip(cases) {
        assert_eq!(r["cast_range"], 12);
        assert_eq!(r["area_radius"], radius);
        assert_eq!(r["raw_success_rate"], rate);
        assert_eq!(r["aggressive_flag"], flag);
        // Keep the historical keys at their original offsets.
        assert_eq!(r["range"], radius);
        assert_eq!(r["damage_range"], rate);
        assert_eq!(r["success_rate"], flag);
        assert_eq!(r["aggressive"], 7);
    }
}
