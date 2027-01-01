//! Additional table exports preserve slot indices and reject truncated input.
use aika_convert::{export_table_json, ProfileRegistry, TableKind};
use aika_formats::table::{compute_sum32, encrypt_bytes, CipherKind};
use serde_json::Value;
use std::path::Path;

#[test]
fn exports_additional_tables_and_rejects_truncation() {
    let registry = ProfileRegistry::load_builtins().unwrap();
    let profile = registry.get("header12_suffix11_sl72").unwrap();
    for (kind, stride, slots) in [
        (TableKind::PackItem, 90, 2),
        (TableKind::RandItem, 180, 2),
        (TableKind::SetitemEffect, 84, 2),
        (TableKind::MapAtt, 16, 256),
        (TableKind::ZoneConnect, 1, 256),
    ] {
        let mut raw = vec![0; stride * slots];
        raw[stride] = 1;
        let (meta, json) =
            export_table_json(kind, &raw, profile, Path::new("synthetic.bin")).unwrap();
        assert_eq!(meta.total_slots, slots);
        let data: Value = serde_json::from_slice(&json).unwrap();
        assert_eq!(data["meta"]["total_slots"], slots);
        if matches!(
            kind,
            TableKind::PackItem | TableKind::RandItem | TableKind::SetitemEffect
        ) {
            assert_eq!(data["records"][0]["id"], 1);
        }
        raw.pop();
        assert!(export_table_json(kind, &raw, profile, Path::new("synthetic.bin")).is_err());
        assert_eq!(TableKind::from_name(kind.canonical_name()), Some(kind));
        assert!(TableKind::ALL.contains(&kind));
    }
}

#[test]
fn exports_set_item_with_checksum() {
    let registry = ProfileRegistry::load_builtins().unwrap();
    let profile = registry.get("header12_suffix11_sl72").unwrap();
    let mut body = vec![0; 216 * 2];
    body[216] = b'A';
    body[216 + 0x80] = 3;
    let checksum = compute_sum32(&body, 2, 216, 64);
    let mut raw = encrypt_bytes(&body, CipherKind::BinKey1);
    raw.extend_from_slice(&checksum.to_le_bytes());
    let (meta, json) =
        export_table_json(TableKind::SetItem, &raw, profile, Path::new("set.bin")).unwrap();
    assert_eq!(meta.total_slots, 2);
    let data: Value = serde_json::from_slice(&json).unwrap();
    assert_eq!(data["records"][0]["id"], 1);
    assert_eq!(data["records"][0]["piece_count"], 3);
    raw.pop();
    assert!(export_table_json(TableKind::SetItem, &raw, profile, Path::new("set.bin")).is_err());
}
