//! Static `.bin` data table ciphers, checksums, and binary parsers.

pub mod cipher;
pub mod parsers;

pub use cipher::{
    compute_sum32, decrypt_bytes, encrypt_bytes, unwrap_table_container, ChecksumKind, CipherKind,
    DecryptedContainer, BIN_KEY_1, BIN_KEY_2, BIN_KEY_3,
};
pub use parsers::{
    parse_an2_info, parse_ani_table, parse_bone_ani_list, parse_item_list, parse_mesh_list,
    parse_mesh_texture_list, parse_mob_pos, parse_npc_pos, parse_skill_data, parse_sl,
    parse_valid_index, An2InfoRecord, An2InfoTable, AniTable, AniTableEntry, BoneAniListTable,
    BoneAniRecord, Coord2D, ItemListTable, ItemRecord, MeshListEntry, MeshListTable,
    MeshTextureEntry, MeshTextureListTable, MobPosRecord, MobPosTable, NpcPosRecord, NpcPosTable,
    SkillDataTable, SkillRecord, SlRecord, SlTable, TableMeta, ValidIndexSkeleton, ValidIndexTable,
};

use thiserror::Error;

#[derive(Debug, Error)]
pub enum TableError {
    #[error("unknown {kind} algorithm identifier: `{name}`")]
    UnknownAlgorithm { kind: &'static str, name: String },

    #[error("invalid record size: {0}")]
    InvalidRecordSize(usize),

    #[error("truncated table file: expected >= {expected} B, got {actual} B")]
    Truncated { expected: usize, actual: usize },

    #[error("table body length ({body_len} B) is not a multiple of record size ({record_size} B)")]
    SizeMismatch { body_len: usize, record_size: usize },

    #[error("table checksum mismatch: stored=0x{stored:08X}, computed=0x{computed:08X}")]
    ChecksumMismatch { stored: u32, computed: u32 },
}

/// Windows-1252 `0x80..=0x9F` code point mapping table.
const CP1252_80_9F: [char; 32] = [
    '\u{20AC}', '\u{FFFD}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}',
    '\u{02C6}', '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{FFFD}', '\u{017D}', '\u{FFFD}',
    '\u{FFFD}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}',
    '\u{02DC}', '\u{2122}', '\u{0161}', '\u{203A}', '\u{0153}', '\u{FFFD}', '\u{017E}', '\u{0178}',
];

/// Decodes a NUL-terminated fixed-width C string slice using a profile-selected encoding
/// (`"cp1252"` default, `"latin1"`, or `"ascii"`).
pub fn decode_cstr_with_encoding(slice: &[u8], encoding: &str) -> String {
    match encoding.to_ascii_lowercase().as_str() {
        "latin1" | "iso-8859-1" => {
            let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
            slice[..end]
                .iter()
                .map(|&b| b as char)
                .collect::<String>()
                .trim_end()
                .to_string()
        }
        "ascii" => {
            let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
            slice[..end]
                .iter()
                .map(|&b| if b < 0x80 { b as char } else { '\u{FFFD}' })
                .collect::<String>()
                .trim_end()
                .to_string()
        }
        _ => decode_cp1252_cstr(slice),
    }
}

/// Decodes a NUL-terminated Windows-1252 (CP1252) fixed-width C string slice into UTF-8.
pub fn decode_cp1252_cstr(slice: &[u8]) -> String {
    let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
    let mut out = String::with_capacity(end);
    for &b in &slice[..end] {
        let ch = match b {
            0x80..=0x9F => CP1252_80_9F[(b - 0x80) as usize],
            other => other as char,
        };
        out.push(ch);
    }
    out.trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use aika_profile::ProfileRegistry;

    #[test]
    fn cipher_roundtrip_all_variants() {
        let sample: Vec<u8> = (0u8..=255).collect();
        for cipher in [
            CipherKind::None,
            CipherKind::BinKey1,
            CipherKind::BinKey2,
            CipherKind::BinKey3,
            CipherKind::Mod5,
            CipherKind::Mn,
            CipherKind::Curse,
        ] {
            let enc = encrypt_bytes(&sample, cipher);
            let dec = decrypt_bytes(&enc, cipher);
            assert_eq!(dec, sample, "round-trip failed for {cipher:?}");
        }
    }

    #[test]
    fn synthetic_item_list_decrypt_and_checksum() {
        let reg = ProfileRegistry::load_builtins().expect("builtins");
        let prof = reg.get("header12_suffix6_sl304").expect("profile");

        let rec_size = prof.tables.item_list.record_size;
        let count = 2usize;
        let mut plain = vec![0u8; count * rec_size];
        // Record 1: name + visual IDs
        let r1 = &mut plain[rec_size..2 * rec_size];
        r1[0..10].copy_from_slice(b"Iron Sword");
        r1[0x102..0x104].copy_from_slice(&11u16.to_le_bytes()); // item_type
        r1[0x12E..0x130].copy_from_slice(&5u16.to_le_bytes()); // mesh_id_equip
        r1[0x138..0x13A].copy_from_slice(&3u16.to_le_bytes()); // texture_id

        let csum = compute_sum32(
            &plain,
            count,
            rec_size,
            prof.tables.item_list.checksum_start_k,
        );
        let enc = encrypt_bytes(&plain, CipherKind::BinKey1);

        let mut file = Vec::new();
        file.extend_from_slice(b"XX00001I\0\0\0\0");
        file.extend_from_slice(&enc);
        file.extend_from_slice(&csum.to_le_bytes());

        let parsed = parse_item_list(&file, prof).expect("parse synthetic item_list");
        assert!(parsed.meta.checksum_ok);
        assert!(parsed.meta.roundtrip_ok);
        assert_eq!(parsed.records.len(), 1);
        assert_eq!(parsed.records[0].name, "Iron Sword");
        assert_eq!(parsed.records[0].mesh_id_equip, 5);
        assert_eq!(parsed.records[0].texture_id, 3);

        // Corrupt checksum byte and ensure rejection
        let last = file.len() - 1;
        file[last] ^= 0x01;
        assert!(matches!(
            parse_item_list(&file, prof),
            Err(TableError::ChecksumMismatch { .. })
        ));
    }

    #[test]
    fn synthetic_sl_and_mesh_lists() {
        let reg = ProfileRegistry::load_builtins().expect("builtins");
        let prof = reg.get("header12_suffix11_sl72").expect("profile");

        let mut plain = vec![0u8; 72];
        plain[0..9].copy_from_slice(b"127.0.0.1");
        plain[32..36].copy_from_slice(&[127, 0, 0, 1]);
        plain[36..41].copy_from_slice(b"Alpha");
        plain[60..64].copy_from_slice(&(-1i32).to_le_bytes());
        let enc = encrypt_bytes(&plain, CipherKind::Mod5);
        let sl = parse_sl(&enc, prof).expect("parse sl");
        assert_eq!(sl.records.len(), 1);
        assert_eq!(sl.records[0].ip, "127.0.0.1");
        assert_eq!(sl.records[0].name, "Alpha");
        assert_eq!(sl.records[0].flag, -1);

        let mut ml = vec![0u8; 96 * 2];
        ml[96 + 4..96 + 21].copy_from_slice(b"Objects\\prop1.MS3");
        let parsed_ml = parse_mesh_list(&ml, "mesh_list").expect("mesh_list");
        assert_eq!(parsed_ml.records.len(), 1);
        assert_eq!(parsed_ml.records[0].id, 1);
        assert_eq!(parsed_ml.records[0].path, "Objects\\prop1.MS3");
    }

    #[test]
    fn decodes_cp1252_extended_chars() {
        // 0xE7 = 'ç', 0xE3 = 'ã', 0x80 = '€'
        assert_eq!(
            decode_cp1252_cstr(&[0xE7, 0xE3, 0x20, 0x80, 0x00, b'X']),
            "çã €"
        );
    }
}
