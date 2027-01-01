//! Synthetic SkillEffect link audits and full-table exports.
use aika_convert::{audit_client_effects, export_effect_samples, ProfileRegistry};
use serde_json::Value;
use std::fs;
use std::path::PathBuf;

fn fixture(name: &str, skills: &[u8]) -> PathBuf {
    let root = std::env::temp_dir().join(format!("aika-skill-{name}-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let effects = root.join("Effect");
    fs::create_dir(&effects).unwrap();
    fs::write(effects.join("SkillEffect.bin"), skills).unwrap();
    root
}

#[test]
fn skill_links_use_the_tagged_row_and_count_repeated_slots() {
    let mut row = [0u8; 88];
    row[6..13].copy_from_slice(b"MBPDTCS");
    for i in 0..7 {
        row[22 + 2 * i] = 1 + i as u8;
    }
    row[21] = b'C';
    row[52] = 6;
    let root = fixture("targets", &row);
    let effects = root.join("Effect");
    for (name, stride, id) in [
        ("MeshEffects", 624, 1),
        ("BillEffect", 352, 2),
        ("PartEffect", 6820, 3),
        ("DecalEffect", 256, 4),
        ("TailEffect", 932, 5),
        ("ContainEffect", 516, 6),
    ] {
        let mut table = vec![0u8; (id + 1) * stride];
        table[id * stride] = 1;
        fs::write(effects.join(format!("{name}.bin")), table).unwrap();
    }
    let mut skin = vec![0u8; 50 * 4852];
    skin[7 * 4852] = 1;
    fs::write(effects.join("SkinEffect.bin"), skin).unwrap();
    let audit = audit_client_effects(&root);
    fs::remove_dir_all(&root).unwrap();
    assert_eq!(audit.skill_effect_links_total, 8);
    assert_eq!(audit.skill_effect_links_resolved, 8);
    let skin_table = audit
        .tables
        .iter()
        .find(|table| table.file == "SkinEffect.bin")
        .unwrap();
    assert!(skin_table.ok);
    assert_eq!(skin_table.total_slots, 50);
    assert_eq!(skin_table.active_records, 1);
    assert_eq!(skin_table.note, "4852 B/rec");
}

#[test]
fn skill_links_reject_cross_table_matches_and_separate_unknown_tags() {
    let mut row = [0u8; 88];
    row[6..12].copy_from_slice(b"BPCS\0?");
    row[22..32].copy_from_slice(&[1, 0, 1, 0, 1, 0, 1, 0, 1, 0]); // '?' has a zero ID.
    let root = fixture("collisions", &row);
    let effects = root.join("Effect");
    let mut mesh = [0u8; 2 * 624];
    mesh[624] = 1;
    fs::write(effects.join("MeshEffects.bin"), mesh).unwrap();
    fs::write(effects.join("BillEffect.bin"), [0u8; 2 * 352]).unwrap();
    let missing = audit_client_effects(&root);
    let mut invalid = [0u8; 2 * 516];
    invalid[516 + 13] = 17;
    fs::write(effects.join("ContainEffect.bin"), invalid).unwrap();
    let malformed = audit_client_effects(&root);
    fs::remove_dir_all(&root).unwrap();
    assert_eq!(missing.tables_failed, 0);
    assert_eq!(malformed.tables_failed, 1);
    for audit in [missing, malformed] {
        assert_eq!(audit.skill_effect_links_total, 5);
        assert_eq!(audit.skill_effect_links_resolved, 0);
        assert_eq!(
            serde_json::to_value(audit).unwrap()["skill_effect_links_unknown_type"],
            1
        );
    }
}

#[test]
fn container_targets_are_specific_to_skill_slots() {
    let mut row = [0u8; 88];
    row[6] = b'C';
    row[22..24].copy_from_slice(&257u16.to_le_bytes());
    let root = fixture("container", &row);
    let mut containers = vec![0u8; 258 * 516];
    let container = &mut containers[257 * 516..];
    container[13] = 2;
    container[164] = b'C';
    container[196..200].copy_from_slice(&257u32.to_le_bytes());
    container[165] = b'S';
    container[200..204].copy_from_slice(&14u32.to_le_bytes());
    fs::write(root.join("Effect/ContainEffect.bin"), containers).unwrap();
    let mut skins = vec![0u8; 50 * 4852];
    skins[14 * 4852] = 1;
    fs::write(root.join("Effect/SkinEffect.bin"), skins).unwrap();
    let audit = audit_client_effects(&root);
    fs::remove_dir_all(&root).unwrap();
    assert_eq!(audit.skill_effect_links_resolved, 1);
    assert_eq!(audit.contain_effect_links_total, 2);
    assert_eq!(audit.contain_effect_links_resolved, 1);
    assert_eq!(audit.contain_effect_links_unknown_type, 1);
}

#[test]
fn skill_export_keeps_both_attachment_arrays_in_slot_order() {
    let mut skills = [0u8; 2 * 88];
    let row = &mut skills[88..];
    row[6] = b'C';
    row[21] = b'C';
    row[22] = 7;
    row[52] = 7;
    let primary = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 24];
    row[54..70].copy_from_slice(&primary);
    let secondary = [24, 0, 255, 13, 12, 11, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1];
    row[70..86].copy_from_slice(&secondary);
    row[86..].fill(99);
    let root = fixture("export", &skills);
    let out = root.join("out");
    let registry = ProfileRegistry::load_builtins().unwrap();
    let profile = registry.get("header12_suffix6_sl304").unwrap();
    export_effect_samples(&root, profile, &out, 0).unwrap();
    let json = fs::read(out.join("skill_effects.json")).unwrap();
    fs::remove_dir_all(&root).unwrap();
    let rows: Value = serde_json::from_slice(&json).unwrap();
    assert_eq!(rows.as_array().unwrap().len(), 1);
    assert_eq!(rows[0]["id"], 1);
    assert_eq!(rows[0]["primary_attachments"], serde_json::json!(primary));
    assert_eq!(
        rows[0]["secondary_attachments"],
        serde_json::json!(secondary)
    );
}
