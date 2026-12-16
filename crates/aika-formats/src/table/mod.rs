//! Static `.bin` data table ciphers, checksums, and binary parsers.

pub mod cipher;
pub mod parsers;

pub use cipher::{
    compute_sum32, decrypt_bytes, encrypt_bytes, unwrap_table_container,
    unwrap_table_container_with_policy, ChecksumKind, ChecksumPolicy, CipherKind,
    DecryptedContainer, TableContainerSpec, BIN_KEY_1, BIN_KEY_2, BIN_KEY_3,
};
pub use parsers::{
    parse_an2_info, parse_ani_table, parse_bone_ani_list, parse_item_list,
    parse_item_list_with_policy, parse_mesh_list, parse_mesh_texture_list, parse_mob_pos,
    parse_npc_pos, parse_skill_data, parse_skill_data_with_policy, parse_sl, parse_valid_index,
    An2InfoRecord, An2InfoTable, AniTable, AniTableEntry, BoneAniListTable, BoneAniRecord, Coord2D,
    ItemListTable, ItemRecord, MeshListEntry, MeshListTable, MeshTextureEntry,
    MeshTextureListTable, MobPosRecord, MobPosTable, NpcPosRecord, NpcPosTable, SkillDataTable,
    SkillRecord, SlRecord, SlTable, TableMeta, ValidIndexSkeleton, ValidIndexTable,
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

fn resolve_encoding(name: &str) -> (&'static str, &'static encoding_rs::Encoding) {
    match name.trim().to_ascii_lowercase().as_str() {
        "cp949" | "euc-kr" | "euc_kr" | "windows-949" => ("cp949", encoding_rs::EUC_KR),
        "shift_jis" | "shift-jis" | "cp932" => ("shift_jis", encoding_rs::SHIFT_JIS),
        "gbk" | "cp936" => ("gbk", encoding_rs::GBK),
        "utf-8" | "utf8" => ("utf-8", encoding_rs::UTF_8),
        _ => ("cp1252", encoding_rs::WINDOWS_1252),
    }
}

/// Decodes raw bytes using a profile's `string_encoding` and optional
/// `string_encoding_fallback`, returning `(decoded_utf8, encoding_used)`.
///
/// Policy:
/// 1. Pure ASCII (`all bytes < 0x80`) -> `"ascii"` directly.
/// 2. Decode with `primary` (`encoding_rs`); if zero replacement errors occurred,
///    return `(decoded, primary_label)`.
/// 3. If `primary` had replacement errors and `fallback` is set, decode with
///    `fallback` and return `(decoded, fallback_label)`.
/// 4. Otherwise return the `primary` result with `U+FFFD` preserved (never silent).
pub fn decode_bytes_with_profile(
    bytes: &[u8],
    primary: &str,
    fallback: Option<&str>,
) -> (String, &'static str) {
    if bytes.is_empty() || bytes.iter().all(|&b| b < 0x80) {
        let s = String::from_utf8_lossy(bytes).trim_end().to_string();
        return (s, "ascii");
    }
    let (prim_label, prim_enc) = resolve_encoding(primary);
    let (cow, _, had_errors) = prim_enc.decode(bytes);
    if !had_errors {
        return (cow.trim_end().to_string(), prim_label);
    }
    if let Some(fb) = fallback.filter(|s| !s.trim().is_empty()) {
        let (fb_label, fb_enc) = resolve_encoding(fb);
        let (fb_cow, _, _) = fb_enc.decode(bytes);
        return (fb_cow.trim_end().to_string(), fb_label);
    }
    (cow.trim_end().to_string(), prim_label)
}

/// Decodes a NUL-terminated fixed-width C string slice using a profile's primary
/// and optional fallback encoding, returning `(decoded_utf8, encoding_used)`.
pub fn decode_cstr_with_profile(
    slice: &[u8],
    primary: &str,
    fallback: Option<&str>,
) -> (String, &'static str) {
    let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
    decode_bytes_with_profile(&slice[..end], primary, fallback)
}

/// Decodes a NUL-terminated fixed-width C string slice using a single encoding name.
pub fn decode_cstr_with_encoding(slice: &[u8], encoding: &str) -> String {
    decode_cstr_with_profile(slice, encoding, None).0
}

/// Decodes a NUL-terminated Windows-1252 (CP1252) fixed-width C string slice into UTF-8.
pub fn decode_cp1252_cstr(slice: &[u8]) -> String {
    decode_cstr_with_profile(slice, "cp1252", None).0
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

        // The same stale trailer is accepted (and reported) under Warn.
        let lenient = parse_item_list_with_policy(&file, prof, ChecksumPolicy::Warn)
            .expect("warn policy keeps a mismatching trailer");
        assert!(!lenient.meta.checksum_ok);
        assert!(lenient.meta.roundtrip_ok);
        assert_eq!(lenient.records.len(), 1);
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

    #[test]
    fn decodes_profile_encodings_ascii_cp1252_cp949_and_fallback() {
        // Pure ASCII
        let (s_asc, enc_asc) = decode_cstr_with_profile(b"Iron Sword\0", "cp949", Some("cp1252"));
        assert_eq!(s_asc, "Iron Sword");
        assert_eq!(enc_asc, "ascii");

        // CP1252 Portuguese (without CP949 fallback -> no false-positive Hangul)
        let pt_bytes = [0xC1u8, b'g', b'u', b'a', 0x00]; // "Água"
        let (s_pt, enc_pt) = decode_cstr_with_profile(&pt_bytes, "cp1252", None);
        assert_eq!(s_pt, "Água");
        assert_eq!(enc_pt, "cp1252");

        // CP949 Hangul ("라홈칼")
        let kr_bytes = [0xB6u8, 0xF3, 0xC8, 0xA8, 0xC4, 0xAE, 0x00];
        let (s_kr, enc_kr) = decode_cstr_with_profile(&kr_bytes, "cp949", Some("cp1252"));
        assert_eq!(s_kr, "라홈칼");
        assert_eq!(enc_kr, "cp949");

        // CP949 punctuation ("Avenger’s": 0xA1 0xAF -> U+2019)
        let punct_bytes = [
            b'A', b'v', b'e', b'n', b'g', b'e', b'r', 0xA1, 0xAF, b's', 0x00,
        ];
        let (s_pu, enc_pu) = decode_cstr_with_profile(&punct_bytes, "cp949", Some("cp1252"));
        assert_eq!(s_pu, "Avenger\u{2019}s");
        assert_eq!(enc_pu, "cp949");

        // Invalid CP949 sequence falls back to CP1252 when configured
        let bad_kr = [0xFFu8, b'X', 0x00];
        let (s_fb, enc_fb) = decode_cstr_with_profile(&bad_kr, "cp949", Some("cp1252"));
        assert_eq!(s_fb, "ÿX");
        assert_eq!(enc_fb, "cp1252");
    }
}
