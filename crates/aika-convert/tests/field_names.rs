//! Canonical item names retain legacy JSON aliases for existing consumers.
use aika_convert::{
    export_table_json, export_table_json_with_policy, ProfileRegistry, TableKind, VersionProfile,
};
use aika_formats::table::ChecksumPolicy;
use serde_json::Value;
use std::path::Path;

fn item_profile() -> VersionProfile {
    let registry = ProfileRegistry::load_builtins().unwrap();
    let mut profile = registry.get("header12_suffix6_sl304").unwrap().clone();
    profile.table_container.header_len = 0;
    profile.tables.item_list.cipher = "none".into();
    profile.tables.item_list.checksum = "none".into();
    profile
}

#[test]
fn item_json_exposes_correct_names_and_legacy_aliases() {
    let mut profile = item_profile();
    profile.tables.item_list.record_size = 464;
    let mut bytes = vec![0u8; 464];
    bytes[0] = b'A';
    bytes[0x12c..0x12e].copy_from_slice(&23u16.to_le_bytes());
    bytes[0x12e..0x130].copy_from_slice(&5u16.to_le_bytes());
    bytes[0x144..0x146].copy_from_slice(&17u16.to_le_bytes());
    bytes[0x14c..0x150].copy_from_slice(&0x12345678u32.to_le_bytes());
    for json in [
        export_table_json(TableKind::ItemList, &bytes, &profile, Path::new("item.bin"))
            .unwrap()
            .1,
        export_table_json_with_policy(
            TableKind::ItemList,
            &bytes,
            &profile,
            Path::new("item.bin"),
            ChecksumPolicy::Warn,
        )
        .unwrap()
        .1,
    ] {
        let document: Value = serde_json::from_slice(&json).unwrap();
        let item = &document["records"][0];
        assert_eq!(item["class_requirement"], 23);
        assert_eq!(item["class_mask"], 23);
        assert_eq!(item["equipment_slot_mask"], 0x12345678u32);
        assert_eq!(item["class_bitmask"], item["equipment_slot_mask"]);
        assert_eq!(item["skin_index"], 5);
        assert_eq!(item["mesh_id_equip"], 5);
        assert_eq!(item["tint_id"], 17);
        assert_eq!(item["set_id"], 17);
    }
}

#[test]
fn item_json_preserves_stored_slot_masks_across_layouts() {
    let mut profile = item_profile();

    // (item type, class requirement, skin index, stored slot mask)
    let cases: [(u16, u16, u16, u32); 13] = [
        (2, 1, 0, 4),
        (2, 11, 0, 4),
        (3, 1, 0, 8),
        (2, 0, 0, 4),
        // Three variants of one model all occupy slot zero.
        (0, 0, 17, 1),
        (1, 0, 17, 1),
        (2, 0, 17, 1),
        // The same type can select different slots, and different types can share one.
        (1001, 0, 0, 0x0040),
        (1001, 0, 0, 0x0080),
        (50, 0, 0, 0x8000),
        (52, 0, 0, 0x8000),
        (2, 1, 0, 0),
        (2, 1, 0, 0x8000_0004),
    ];
    for stride in [448, 464] {
        profile.tables.item_list.record_size = stride;
        let mut bytes = vec![0u8; stride * (cases.len() + 1)];
        for (row, (kind, class, skin, mask)) in bytes.chunks_exact_mut(stride).skip(1).zip(cases) {
            row[0] = b'A';
            row[0x102..0x104].copy_from_slice(&kind.to_le_bytes());
            row[0x12c..0x12e].copy_from_slice(&class.to_le_bytes());
            row[0x12e..0x130].copy_from_slice(&skin.to_le_bytes());
            row[0x14c..0x150].copy_from_slice(&mask.to_le_bytes());
        }
        let (_, json) =
            export_table_json(TableKind::ItemList, &bytes, &profile, Path::new("item.bin"))
                .unwrap();
        let document: Value = serde_json::from_slice(&json).unwrap();
        let rows = document["records"].as_array().unwrap();
        assert_eq!(rows.len(), cases.len());
        for (i, (kind, class, skin, mask)) in cases.into_iter().enumerate() {
            let item = &rows[i];
            assert_eq!(item["id"], i + 1);
            assert_eq!(item["item_type"], kind);
            assert_eq!(item["class_requirement"], class);
            assert_eq!(item["class_mask"], class);
            assert_eq!(item["skin_index"], skin);
            assert_eq!(item["equipment_slot_mask"], mask);
            assert_eq!(item["class_bitmask"], mask);
        }
    }
}
