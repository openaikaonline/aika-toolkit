//! Static `.bin` data table ciphers, checksums, and binary parsers.

pub mod cipher;
pub mod constants;
pub mod parsers;

pub use cipher::{
    BIN_KEY_1, BIN_KEY_2, BIN_KEY_3, ChecksumKind, ChecksumPolicy, CipherKind, DecryptedContainer,
    TableContainerSpec, compute_sum32, decrypt_bytes, encrypt_bytes, unwrap_table_container,
    unwrap_table_container_with_policy,
};
pub use constants::*;
pub use parsers::{
    An2InfoRecord, An2InfoTable, AniTable, AniTableEntry, BoneAniListTable, BoneAniRecord, Coord2D,
    ItemListTable, ItemRecord, MeshListEntry, MeshListTable, MeshTextureEntry,
    MeshTextureListTable, MobPosRecord, MobPosTable, NpcPosRecord, NpcPosTable, SkillDataTable,
    SkillRecord, SlRecord, SlTable, TableMeta, ValidIndexSkeleton, ValidIndexTable, parse_an2_info,
    parse_ani_table, parse_bone_ani_list, parse_item_list, parse_item_list_with_policy,
    parse_mesh_list, parse_mesh_texture_list, parse_mob_pos, parse_npc_pos, parse_skill_data,
    parse_skill_data_with_policy, parse_sl, parse_valid_index,
};

use thiserror::Error;

/// Errors encountered while parsing table data.
#[derive(Debug, Error)]
pub enum TableError {
    /// A profile names a table algorithm that the toolkit does not recognize.
    #[error("unknown {kind} algorithm identifier: `{name}`")]
    UnknownAlgorithm {
        /// Category of algorithm being selected.
        kind: &'static str,
        /// Unrecognized algorithm identifier.
        name: String,
    },

    /// Error message: `invalid record size: {0}`.
    #[error("invalid record size: {0}")]
    InvalidRecordSize(
        /// Invalid record size in bytes.
        usize,
    ),

    /// Error message: `truncated table file: expected >= {expected} B, got {actual} B`.
    #[error("truncated table file: expected >= {expected} B, got {actual} B")]
    Truncated {
        /// Expected value.
        expected: usize,
        /// Actual value encountered.
        actual: usize,
    },

    /// Error message: `table body length ({body_len} B) is not a multiple of record size ({record_size} B)`.
    #[error("table body length ({body_len} B) is not a multiple of record size ({record_size} B)")]
    SizeMismatch {
        /// Body length in bytes.
        body_len: usize,
        /// Required record size in bytes.
        record_size: usize,
    },

    /// Error message: `table checksum mismatch: stored=0x{stored:08X}, computed=0x{computed:08X}`.
    #[error("table checksum mismatch: stored=0x{stored:08X}, computed=0x{computed:08X}")]
    ChecksumMismatch {
        /// Value stored in the input.
        stored: u32,
        /// Checksum calculated from the decoded body.
        computed: u32,
    },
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
        r1[0x10C..0x10E].copy_from_slice(&57u16.to_le_bytes()); // use_effect
        r1[0x118..0x11C].copy_from_slice(&10u32.to_le_bytes()); // price_honor
        r1[0x11C..0x120].copy_from_slice(&20u32.to_le_bytes()); // price_medal
        r1[0x120..0x124].copy_from_slice(&30u32.to_le_bytes()); // price_gold
        r1[0x124..0x128].copy_from_slice(&200u32.to_le_bytes()); // buy_price
        r1[0x128..0x12C].copy_from_slice(&40u32.to_le_bytes()); // sell_price
        r1[0x12E..0x130].copy_from_slice(&5u16.to_le_bytes()); // skin_index
        r1[0x138..0x13A].copy_from_slice(&3u16.to_le_bytes()); // texture_id
        r1[0x144..0x146].copy_from_slice(&122u16.to_le_bytes()); // tint_id
        r1[0x148] = 1; // expires
        r1[0x14A..0x14C].copy_from_slice(&75u16.to_le_bytes()); // min_level
        r1[0x150..0x154].copy_from_slice(&600u32.to_le_bytes()); // duration
        r1[0x166..0x168].copy_from_slice(&449u16.to_le_bytes()); // atk_fis
        r1[0x168..0x16A].copy_from_slice(&12u16.to_le_bytes()); // def_fis
        r1[0x16A..0x16C].copy_from_slice(&34u16.to_le_bytes()); // mag_atk
        r1[0x16C..0x16E].copy_from_slice(&56u16.to_le_bytes()); // def_mag
        r1[0x174..0x176].copy_from_slice(&789u16.to_le_bytes()); // hp
        r1[0x176..0x178].copy_from_slice(&321u16.to_le_bytes()); // mp
        r1[0x186] = 3; // rarity
        r1[0x189] = 2; // trade_type
        r1[0x1A8] = 1; // change
        r1[0x1A9] = 1; // reduction
        r1[0x1AA] = 1; // fortification
        r1[0x1B8..0x1BA].copy_from_slice(&1u16.to_le_bytes()); // type_price_item
        r1[0x1BA..0x1BC].copy_from_slice(&5u16.to_le_bytes()); // type_price_item_value
        r1[0x1CC..0x1CE].copy_from_slice(&7u16.to_le_bytes()); // can_sealed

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
        assert_eq!(parsed.records[0].skin_index, 5);
        assert_eq!(parsed.records[0].texture_id, 3);
        assert_eq!(parsed.records[0].use_effect, 57);
        assert_eq!(parsed.records[0].price_honor, 10);
        assert_eq!(parsed.records[0].price_medal, 20);
        assert_eq!(parsed.records[0].price_gold, 30);
        assert_eq!(parsed.records[0].buy_price, 200);
        assert_eq!(parsed.records[0].sell_price, 40);
        assert_eq!(parsed.records[0].tint_id, 122);
        assert!(parsed.records[0].expires);
        assert_eq!(parsed.records[0].min_level, 75);
        assert_eq!(parsed.records[0].duration, 600);
        assert_eq!(parsed.records[0].atk_fis, 449);
        assert_eq!(parsed.records[0].def_fis, 12);
        assert_eq!(parsed.records[0].mag_atk, 34);
        assert_eq!(parsed.records[0].def_mag, 56);
        assert_eq!(parsed.records[0].hp, 789);
        assert_eq!(parsed.records[0].mp, 321);
        assert_eq!(parsed.records[0].rarity, 3);
        assert_eq!(parsed.records[0].trade_type, 2);
        assert!(parsed.records[0].change);
        assert!(parsed.records[0].reduction);
        assert!(parsed.records[0].fortification);
        assert_eq!(parsed.records[0].type_price_item, 1);
        assert_eq!(parsed.records[0].type_price_item_value, 5);
        assert_eq!(parsed.records[0].can_sealed, 7);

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
    fn synthetic_skill_data_full_record() {
        let reg = ProfileRegistry::load_builtins().expect("builtins");
        let prof = reg.get("header12_suffix6_sl304").expect("profile");

        let rec_size = prof.tables.skill_data.record_size;
        assert_eq!(rec_size, 720);
        let mut plain = vec![0u8; rec_size];
        plain[20..29].copy_from_slice(b"Berserker");
        plain[84..89].copy_from_slice(b"Furia");
        plain[0..4].copy_from_slice(&5u32.to_le_bytes()); // buff_group
        plain[4..8].copy_from_slice(&10u32.to_le_bytes()); // required_level
        plain[8..12].copy_from_slice(&10u32.to_le_bytes()); // max_level
        plain[12..16].copy_from_slice(&1u32.to_le_bytes()); // level
        plain[16..20].copy_from_slice(&6u32.to_le_bytes()); // skill_group_0x10
        plain[148..152].copy_from_slice(&1i32.to_le_bytes()); // learn_skill_point
        plain[152..156].copy_from_slice(&50i32.to_le_bytes()); // learn_price
        plain[156..160].copy_from_slice(&3i32.to_le_bytes()); // class_id
        plain[172..176].copy_from_slice(&76i32.to_le_bytes()); // mp_cost
        plain[176..180].copy_from_slice(&7u32.to_le_bytes()); // facion_cost
        plain[180..184].copy_from_slice(&100u32.to_le_bytes()); // pre_cooldown
        plain[184..188].copy_from_slice(&6000i32.to_le_bytes()); // cooldown_ms
        plain[188..192].copy_from_slice(&2u32.to_le_bytes()); // cooldown_type
        plain[192..196].copy_from_slice(&1u32.to_le_bytes()); // target_type
        plain[196..200].copy_from_slice(&3u32.to_le_bytes()); // unique_type
        plain[200..204].copy_from_slice(&4u32.to_le_bytes()); // max_targets
        plain[204..208].copy_from_slice(&5u32.to_le_bytes()); // unknown_0xcc
        plain[208..212].copy_from_slice(&4u32.to_le_bytes()); // area_radius
        plain[212..216].copy_from_slice(&73u32.to_le_bytes()); // raw_success_rate
        plain[216..220].copy_from_slice(&1u32.to_le_bytes()); // aggressive_flag
        plain[220..224].copy_from_slice(&7u32.to_le_bytes()); // legacy aggressive (CSV attribute)
        plain[224..228].copy_from_slice(&1u32.to_le_bytes()); // buff_debuff
        plain[228..232].copy_from_slice(&(-1i32).to_le_bytes()); // attribute
        plain[248..252].copy_from_slice(&123u32.to_le_bytes()); // damage
        plain[252..256].copy_from_slice(&45u32.to_le_bytes()); // additional_damage
        for (index, value) in [51i32, 46, 133, 42].iter().enumerate() {
            let off = 260 + index * 4;
            plain[off..off + 4].copy_from_slice(&value.to_le_bytes());
        }
        for (index, value) in [-2i32, 5, 6, 1].iter().enumerate() {
            let off = 276 + index * 4;
            plain[off..off + 4].copy_from_slice(&value.to_le_bytes());
        }
        plain[292..296].copy_from_slice(&600u32.to_le_bytes()); // duration
        plain[296..300].copy_from_slice(&465u32.to_le_bytes()); // passive_effect_ids[0]
        plain[300..304].copy_from_slice(&2u32.to_le_bytes()); // passive_effect_ids[1]
        plain[304..308].copy_from_slice(&7u32.to_le_bytes()); // passive_effect_ids[2]
        plain[308..312].copy_from_slice(&5i32.to_le_bytes()); // passive_effect_values[0]
        plain[312..316].copy_from_slice(&10i32.to_le_bytes()); // passive_effect_values[1]
        plain[316..320].copy_from_slice(&15i32.to_le_bytes()); // passive_effect_values[2]
        plain[320..324].copy_from_slice(&2000i32.to_le_bytes()); // cast_time_ms
        plain[344..348].copy_from_slice(&9u32.to_le_bytes()); // self_animation
        plain[348..352].copy_from_slice(&26u32.to_le_bytes()); // target_animation
        plain[356..360].copy_from_slice(&209i32.to_le_bytes()); // effect_id
        plain[160..164].copy_from_slice(&55u32.to_le_bytes()); // item_id
        plain[164..168].copy_from_slice(&3u32.to_le_bytes()); // item_value
        plain[168..172].copy_from_slice(&4u32.to_le_bytes()); // skill_mode
        plain[236..240].copy_from_slice(&215u32.to_le_bytes()); // condition_effect_id
        plain[332..336].copy_from_slice(&45u32.to_le_bytes()); // action_id
        plain[336..340].copy_from_slice(&2u32.to_le_bytes()); // action_mode
        plain[340..344].copy_from_slice(&48u32.to_le_bytes()); // action_id_2
        plain[352..356].copy_from_slice(&570u32.to_le_bytes()); // cast_effect_id
        plain[364..368].copy_from_slice(&7u32.to_le_bytes()); // effect_id_2
        plain[368..372].copy_from_slice(&8u32.to_le_bytes()); // effect_id_3
        plain[372..376].copy_from_slice(&1603u32.to_le_bytes()); // sound_id
        plain[384..388].copy_from_slice(&1u32.to_le_bytes()); // sound_mode
        for (index, value) in [1226u32, 1227, 1228, 1229].iter().enumerate() {
            let off = 388 + index * 4;
            plain[off..off + 4].copy_from_slice(&value.to_le_bytes());
        }
        plain[404..408].copy_from_slice(&5u32.to_le_bytes()); // model_state_id
        plain[408..412].copy_from_slice(&590u32.to_le_bytes()); // buff_effect_id
        plain[412..416].copy_from_slice(&535u32.to_le_bytes()); // special_effect_id
        plain[420..424].copy_from_slice(&12u32.to_le_bytes()); // camera_shake
        plain[424..428].copy_from_slice(&800u32.to_le_bytes()); // camera_shake_duration_ms
        plain[716..720].copy_from_slice(&1u32.to_le_bytes()); // last_stand
        plain[428..444].copy_from_slice(b"Test description");

        let csum = compute_sum32(&plain, 1, rec_size, prof.tables.skill_data.checksum_start_k);
        let enc = encrypt_bytes(&plain, CipherKind::BinKey2);

        let mut file = Vec::new();
        file.extend_from_slice(b"XX00010S\0\0\0\0");
        file.extend_from_slice(&enc);
        file.extend_from_slice(&csum.to_le_bytes());

        let parsed = parse_skill_data(&file, prof).expect("parse synthetic skill_data");
        assert!(parsed.meta.checksum_ok);
        assert_eq!(parsed.records.len(), 1);
        let record = &parsed.records[0];
        assert_eq!(record.name, "Berserker");
        assert_eq!(record.name_alt, "Furia");
        assert_eq!(record.buff_group, 5);
        assert_eq!(record.required_level, 10);
        assert_eq!(record.max_level, 10);
        assert_eq!(record.level, 1);
        assert_eq!(record.skill_group_0x10, 6);
        assert_eq!(record.learn_skill_point, 1);
        assert_eq!(record.learn_price, 50);
        assert_eq!(record.class_id, 3);
        assert_eq!(record.mp_cost, 76);
        assert_eq!(record.facion_cost, 7);
        assert_eq!(record.pre_cooldown, 100);
        assert_eq!(record.cooldown_ms, 6000);
        assert_eq!(record.cooldown_type, 2);
        assert_eq!(record.target_type, 1);
        assert_eq!(record.unique_type, 3);
        assert_eq!(record.max_targets, 4);
        assert_eq!(record.cast_range, 5);
        assert_eq!(record.unknown_0xcc, record.cast_range);
        assert_eq!(record.area_radius, 4);
        assert_eq!(record.range, record.area_radius);
        assert_eq!(record.raw_success_rate, 73);
        assert_eq!(record.damage_range, record.raw_success_rate);
        assert_eq!(record.aggressive_flag, 1);
        assert_eq!(record.success_rate, record.aggressive_flag);
        assert_eq!(record.aggressive, 7);
        assert_eq!(record.buff_debuff, 1);
        assert_eq!(record.attribute, -1);
        assert_eq!(record.damage, 123);
        assert_eq!(record.additional_damage, 45);
        assert_eq!(record.effect_ids, [51, 46, 133, 42]);
        assert_eq!(record.effect_values, [-2, 5, 6, 1]);
        assert_eq!(record.duration, 600);
        assert_eq!(record.passive_effect_ids, [465, 2, 7]);
        assert_eq!(record.passive_effect_values, [5, 10, 15]);
        assert_eq!(record.cast_time_ms, 2000);
        assert_eq!(record.self_animation, 9);
        assert_eq!(record.target_animation, 26);
        assert_eq!(record.effect_id, 209);
        assert_eq!(record.item_id, 55);
        assert_eq!(record.item_value, 3);
        assert_eq!(record.skill_mode, 4);
        assert_eq!(record.instant_effect_ids, [215, 0, 0]);
        assert_eq!(record.instant_effect_values, [123, 45, 0]);
        assert_eq!(record.condition_effect_id, record.instant_effect_ids[0]);
        assert_eq!(record.action_id, 45);
        assert_eq!(record.action_mode, 2);
        assert_eq!(record.action_id_2, 48);
        assert_eq!(record.cast_effect_id, 570);
        assert_eq!(record.effect_id_2, 7);
        assert_eq!(record.effect_id_3, 8);
        assert_eq!(record.sound_id, 1603);
        assert_eq!(record.sound_mode, 1);
        assert_eq!(record.sound_variant_ids, [1226, 1227, 1228, 1229]);
        assert_eq!(record.model_state_id, 5);
        assert_eq!(record.buff_effect_id, 590);
        assert_eq!(record.cursor_texture_id, 535);
        assert_eq!(record.special_effect_id, record.cursor_texture_id);
        assert_eq!(record.camera_shake, 12);
        assert_eq!(record.camera_shake_duration_ms, 800);
        assert_eq!(record.last_stand, 1);
        assert_eq!(record.description, "Test description");
    }

    #[test]
    fn shorter_skill_records_parse_without_last_stand() {
        let reg = ProfileRegistry::load_builtins().expect("builtins");
        for (profile_id, record_size) in [
            ("noheader_item448_skel160", 672usize),
            ("header12_skel160_sl72", 716usize),
        ] {
            let prof = reg.get(profile_id).expect("profile");
            assert_eq!(prof.tables.skill_data.record_size, record_size);

            let mut plain = vec![0u8; record_size];
            plain[20..25].copy_from_slice(b"Olden");
            plain[84..90].copy_from_slice(b"Antigo");
            plain[168..172].copy_from_slice(&1u32.to_le_bytes()); // skill_mode
            plain[428..433].copy_from_slice(b"Short");

            let csum = compute_sum32(
                &plain,
                1,
                record_size,
                prof.tables.skill_data.checksum_start_k,
            );
            let enc = encrypt_bytes(&plain, CipherKind::BinKey2);
            let mut file = Vec::new();
            if prof.table_container.header_len == 12 {
                file.extend_from_slice(b"XX00010S\0\0\0\0");
            }
            file.extend_from_slice(&enc);
            file.extend_from_slice(&csum.to_le_bytes());

            let parsed = parse_skill_data(&file, prof).expect("parse short skill record");
            assert!(parsed.meta.checksum_ok);
            assert_eq!(parsed.records.len(), 1);
            let record = &parsed.records[0];
            assert_eq!(record.name, "Olden");
            assert_eq!(record.name_alt, "Antigo");
            assert_eq!(record.skill_mode, 1);
            assert_eq!(record.description, "Short");
            assert_eq!(record.last_stand, 0);
        }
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
        plain[64..68].copy_from_slice(&SL_NATION_ELSINORE.to_le_bytes());
        plain[68..72].copy_from_slice(&SL_CHANNEL_TYPE_PVE_1.to_le_bytes());
        let enc = encrypt_bytes(&plain, CipherKind::Mod5);
        let sl = parse_sl(&enc, prof).expect("parse sl");
        assert_eq!(sl.records.len(), 1);
        assert_eq!(sl.records[0].ip, "127.0.0.1");
        assert_eq!(sl.records[0].name, "Alpha");
        assert_eq!(sl.records[0].status, SL_STATUS_NO_DATA);
        assert_eq!(sl.records[0].nation_id, SL_NATION_ELSINORE);
        assert_eq!(sl.records[0].channel_type, SL_CHANNEL_TYPE_PVE_1);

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
