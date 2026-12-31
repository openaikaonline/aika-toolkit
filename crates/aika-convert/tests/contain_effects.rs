//! Exercise the effects command's audit and exporter with synthetic tables.
use aika_convert::{audit_client_effects, export_effect_samples, ConvertError, ProfileRegistry};
use serde_json::Value;
use std::fs;

#[test]
fn contain_effects_audit_and_export_use_the_same_slots() {
    // 80 * 516 is also 129 * 320. File length alone cannot detect the old stride.
    let mut data = vec![0u8; 80 * 516];
    let row = &mut data[79 * 516..];
    row[13] = 8;
    row[164..172].copy_from_slice(b"MB?DTPBB");
    for slot in 0..6 {
        row[196 + 4 * slot] = 1;
    }

    row[196 + 4 * 6] = 2; // The last B slot has a zero ID.

    let root = std::env::temp_dir().join(format!("aika-contain-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let effects = root.join("Effect");
    let out = root.join("out");
    fs::create_dir(&effects).unwrap();
    fs::write(effects.join("ContainEffect.bin"), &data).unwrap();
    // M, P, D and T have ID 1. Only ID 2 exists in B.
    for (name, stride, id) in [
        ("MeshEffects", 624, 1),
        ("PartEffect", 6820, 1),
        ("BillEffect", 352, 2),
        ("DecalEffect", 256, 1),
        ("TailEffect", 932, 1),
    ] {
        let mut table = vec![0u8; (id + 1) * stride];
        table[id * stride] = 1;
        fs::write(effects.join(format!("{name}.bin")), table).unwrap();
    }

    let audit = audit_client_effects(&root);
    let registry = ProfileRegistry::load_builtins().unwrap();
    let profile = registry.get("header12_suffix6_sl304").unwrap();
    export_effect_samples(&root, profile, &out, 0).unwrap();
    let export = fs::read(out.join("contain_effects.json"));
    let manifest = fs::read(out.join("manifest.json"));

    // A directory at the manifest path forces a write error even with elevated privileges.
    let blocked = root.join("blocked");
    fs::create_dir_all(blocked.join("manifest.json")).unwrap();
    let blocked_export = export_effect_samples(&root, profile, &blocked, 0);

    data[79 * 516 + 13] = 17;
    fs::write(effects.join("ContainEffect.bin"), data).unwrap();
    let invalid = audit_client_effects(&root);
    let invalid_export = export_effect_samples(&root, profile, &root.join("invalid"), 0);
    fs::remove_dir_all(&root).unwrap();

    let table = audit
        .tables
        .iter()
        .find(|t| t.file == "ContainEffect.bin")
        .unwrap();
    assert_eq!((table.total_slots, table.active_records), (80, 1));
    assert_eq!((audit.tables_ok, audit.tables_failed), (6, 0));
    assert_eq!(audit.contain_effect_links_total, 7);
    assert_eq!(audit.contain_effect_links_resolved, 5);
    assert_eq!(audit.contain_effect_links_unknown_type, 1);
    let rows: Value = serde_json::from_slice(&export.unwrap()).unwrap();
    let manifest: Value = serde_json::from_slice(&manifest.unwrap()).unwrap();
    let entry = &manifest["entries"][0];
    assert_eq!(entry["original_name"], "ContainEffect.bin");
    assert_eq!(entry["exported_name"], "contain_effects.json");
    assert_eq!(entry["kind"], "effect");
    assert_eq!(rows[0]["id"], 79);
    assert_eq!(rows[0]["children"][2]["effect_type"], b'?');
    assert_eq!(rows[0]["children"][4]["effect_id"], 1);
    assert!(matches!(
        blocked_export,
        Err(ConvertError::Io { path, .. }) if path == blocked.join("manifest.json")
    ));
    assert_eq!(invalid.tables_failed, 1);
    assert!(invalid_export.is_err());
}
