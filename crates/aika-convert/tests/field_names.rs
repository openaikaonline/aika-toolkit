//! Canonical item names retain legacy JSON aliases for existing consumers.
use aika_convert::{export_table_json, export_table_json_with_policy, ProfileRegistry, TableKind};
use aika_formats::table::ChecksumPolicy;
use serde_json::Value;
use std::path::Path;

#[test]
fn item_json_exposes_correct_names_and_legacy_aliases() {
    let registry = ProfileRegistry::load_builtins().unwrap();
    let mut profile = registry.get("header12_suffix6_sl304").unwrap().clone();
    profile.table_container.header_len = 0;
    profile.tables.item_list.cipher = "none".into();
    profile.tables.item_list.checksum = "none".into();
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
        assert_eq!(item["class_bitmask"], 0x12345678u32);
        assert_eq!(item["skin_index"], 5);
        assert_eq!(item["mesh_id_equip"], 5);
        assert_eq!(item["tint_id"], 17);
        assert_eq!(item["set_id"], 17);
    }
}
