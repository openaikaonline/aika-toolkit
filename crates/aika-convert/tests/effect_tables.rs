//! Full-table effect exports must not depend on the sample limit.
use aika_convert::{ConvertError, ProfileRegistry, export_effect_samples};
use serde_json::Value;
use std::fs;

#[test]
fn full_tables_are_exported_and_failures_are_reported_in_both_layouts() {
    let root = std::env::temp_dir().join(format!("aika-effect-tables-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let registry = ProfileRegistry::load_builtins().unwrap();
    let profile = registry.get("header12_suffix6_sl304").unwrap();
    let tables = [
        ("MeshEffects.bin", "mesh_effects.json", 624),
        ("BillEffect.bin", "bill_effects.json", 352),
        ("DecalEffect.bin", "decal_effects.json", 256),
        ("TailEffect.bin", "tail_effects.json", 932),
        ("PartEffect.bin", "part_effects.json", 6820),
        ("SkillEffect.bin", "skill_effects.json", 88),
    ];
    for (layout, folder) in [("original", "Effect"), ("alternative", "Assets/Effects")] {
        let client = root.join(layout);
        let effects = client.join(folder);
        let out = root.join(format!("{layout}-out"));
        fs::create_dir_all(&effects).unwrap();
        for (source, _, stride) in tables {
            let mut bytes = vec![0u8; stride * 2];
            bytes[stride] = 1;
            if source == "MeshEffects.bin" {
                bytes[stride + 0x10] = 42;
            }
            fs::write(effects.join(source), bytes).unwrap();
        }
        let samples = export_effect_samples(&client, profile, &out, 0).unwrap();
        assert!(samples.is_empty());
        let manifest: Value =
            serde_json::from_slice(&fs::read(out.join("manifest.json")).unwrap()).unwrap();
        let entries = manifest["entries"].as_array().unwrap();
        for (source, output, _) in tables {
            let rows: Value = serde_json::from_slice(&fs::read(out.join(output)).unwrap()).unwrap();
            assert_eq!(rows.as_array().unwrap().len(), 1, "{source}");
            assert_eq!(rows[0]["id"], 1, "{source}");
            if source == "MeshEffects.bin" {
                assert_eq!(rows[0]["use_direction"], 42);
                assert_eq!(rows[0]["blend_mode"], 42);
            }
            assert!(
                entries.iter().any(|entry| entry["original_name"] == source
                    && entry["exported_name"] == output
                    && entry["kind"] == "effect"),
                "{source}"
            );
        }
        let blocked = root.join(format!("{layout}-blocked"));
        fs::create_dir_all(blocked.join("decal_effects.json")).unwrap();
        assert!(
            matches!(export_effect_samples(&client, profile, &blocked, 0), Err(ConvertError::Io { path, .. }) if path == blocked.join("decal_effects.json"))
        );
        fs::write(effects.join("SkillEffect.bin"), [1u8]).unwrap();
        assert!(
            matches!(export_effect_samples(&client, profile, &root.join(format!("{layout}-invalid")), 0), Err(ConvertError::InvalidArgument(message)) if message.contains("SkillEffect.bin"))
        );
    }
    fs::remove_dir_all(root).unwrap();
}
