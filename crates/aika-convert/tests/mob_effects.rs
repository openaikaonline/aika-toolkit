//! Exercise the MobEffect audit and export without client assets.
use aika_convert::{ConvertError, ProfileRegistry, audit_client_effects, export_effect_samples};
use serde_json::{Value, json};
use std::fs;

#[test]
fn mob_effects_keep_row_ids_and_audit_only_positive_skill_links() {
    // 16 * 52 == 13 * 64. Row 1 crosses the old boundary at byte 64.
    let mut mobs = vec![0u8; 16 * 52];
    mobs[52] = 9;
    mobs[52 + 24] = 2;
    mobs[52 + 26] = 2; // The same target in two slots counts twice.
    mobs[5 * 52 + 24] = 1; // Empty skill row.
    mobs[5 * 52 + 26..5 * 52 + 28].copy_from_slice(&(-1i16).to_le_bytes());
    mobs[15 * 52 + 26] = 3; // Beyond the skill table.

    let root = std::env::temp_dir().join(format!("aika-mob-{}", std::process::id()));
    let effects = root.join("Effect");
    let out = root.join("out");
    fs::create_dir(&root).unwrap();
    fs::create_dir(&effects).unwrap();
    fs::write(effects.join("MobEffect.bin"), &mobs).unwrap();
    let missing = audit_client_effects(&root);

    let mut skills = [0u8; 3 * 88];
    skills[2 * 88 + 6] = b'P';
    skills[2 * 88 + 22] = 1;
    fs::write(effects.join("SkillEffect.bin"), skills).unwrap();
    let audit = audit_client_effects(&root);
    let registry = ProfileRegistry::load_builtins().unwrap();
    let profile = registry.get("header12_suffix6_sl304").unwrap();
    export_effect_samples(&root, profile, &out, 0).unwrap();
    let export = fs::read(out.join("mob_effects.json"));
    let manifest = fs::read(out.join("manifest.json"));

    mobs.pop();
    fs::write(effects.join("MobEffect.bin"), mobs).unwrap();
    let invalid = audit_client_effects(&root);
    let invalid_export = export_effect_samples(&root, profile, &root.join("invalid"), 0);
    fs::remove_dir_all(&root).unwrap();

    assert_eq!(missing.mob_effect_links_total, 4);
    assert_eq!(missing.mob_effect_links_resolved, 0);
    let table = audit
        .tables
        .iter()
        .find(|t| t.file == "MobEffect.bin")
        .unwrap();
    assert_eq!((table.total_slots, table.active_records), (16, 3));
    assert_eq!((audit.tables_ok, audit.tables_failed), (2, 0));
    assert_eq!(audit.mob_effect_links_total, 4);
    assert_eq!(audit.mob_effect_links_resolved, 2);
    assert_eq!(audit.skill_effect_links_total, 1);
    let rows: Value = serde_json::from_slice(&export.unwrap()).unwrap();
    assert_eq!(rows.as_array().unwrap().len(), 3);
    assert_eq!(rows[0]["id"], 1);
    assert_eq!(rows[0]["visual_effect_ids"], json!([2, 2]));
    assert_eq!(rows[1]["visual_effect_ids"], json!([1, -1]));
    assert_eq!(rows[2]["id"], 15);
    assert_eq!(rows[2]["visual_effect_ids"], json!([0, 3]));
    let manifest: Value = serde_json::from_slice(&manifest.unwrap()).unwrap();
    let entry = &manifest["entries"][0];
    assert_eq!(entry["original_name"], "MobEffect.bin");
    assert_eq!(entry["exported_name"], "mob_effects.json");
    assert_eq!(entry["kind"], "effect");
    assert_eq!(invalid.tables_failed, 1);
    assert!(
        matches!(invalid_export, Err(ConvertError::InvalidArgument(msg)) if msg.contains("MobEffect.bin"))
    );
}
