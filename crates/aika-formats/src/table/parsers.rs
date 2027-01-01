//! Pure-Rust parsers for Aika Online static `.bin` data tables.
//!
//! All record sizes, header lengths, ciphers, and checksums are driven by `VersionProfile`
//! where they vary across client generations. Unknown fields use stable `unk_0x<offset>`
//! names matching their byte offset within the binary record.

use crate::table::cipher::{
    ChecksumKind, ChecksumPolicy, CipherKind, TableContainerSpec, unwrap_table_container,
    unwrap_table_container_with_policy,
};
use crate::table::{TableError, decode_cp1252_cstr, decode_cstr_with_profile};
use aika_profile::VersionProfile;
use serde::Serialize;
use std::collections::BTreeMap;

fn rd_u16(buf: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([buf[off], buf[off + 1]])
}

fn rd_u32(buf: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}

fn rd_i32(buf: &[u8], off: usize) -> i32 {
    i32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}

fn rd_u8(buf: &[u8], off: usize) -> u8 {
    buf[off]
}

/// Reads a `u16` that is only present in longer record variants; shorter records yield `0`.
fn rd_u16_opt(buf: &[u8], off: usize) -> u16 {
    buf.get(off..off + 2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .unwrap_or(0)
}

/// Reads a `u32` that is only present in longer record variants; shorter records yield `0`.
fn rd_u32_opt(buf: &[u8], off: usize) -> u32 {
    buf.get(off..off + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .unwrap_or(0)
}

/// Summary metadata shared by exported JSON tables.
#[derive(Debug, Clone, Default, Serialize)]
pub struct TableMeta {
    /// Name of the source table.
    pub table: String,
    /// Number of record slots, including unused slots.
    pub total_slots: usize,
    /// Number of records retained by the table parser.
    pub active_records: usize,
    /// Size of each source record in bytes.
    pub record_size: usize,
    /// Container header encoded as hexadecimal text.
    pub header_hex: String,
    /// Stored checksum encoded as hexadecimal text, when present.
    pub checksum_hex: Option<String>,
    /// Checksum comparison result; parsers without a checksum set this to `true`.
    pub checksum_ok: bool,
    /// Round-trip result; parsers without a container round-trip set this to `true`.
    pub roundtrip_ok: bool,
    /// Counts of strings decoded with each selected encoding.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub encoding_counts: BTreeMap<String, usize>,
}

fn encode_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02X}");
    }
    out
}

// ---------------------------------------------------------------------------
// 1. ItemList<N>.bin
// ---------------------------------------------------------------------------

/// Decoded fields of a nonempty item-list record.
#[derive(Debug, Clone, Serialize)]
pub struct ItemRecord {
    /// Original slot index in the item table.
    pub id: usize,
    /// Primary item name decoded using the selected profile.
    pub name: String,
    /// Alternate item name decoded using the selected profile.
    pub name_alt: String,
    /// Item description decoded using the selected profile.
    pub description: String,
    /// Raw `u16` at 0x100: `CanAgroup` (low byte) and `Unknow` (high byte) in the server struct.
    pub is_stackable: u16,
    /// Item type value stored in the source record.
    pub item_type: u16,
    /// Purpose not identified in the inspected client paths; ten
    /// faction-ore items carry values in `919..=930`, all other items `0`.
    pub use_flag_0x104: u32,
    /// Material type index at 0x108, shown by the client as
    /// "Tipo de Material" followed by the indexed material text.
    pub subtype_0x108: i32,
    /// Low 16 bits of `effect_group_0x10c` (`UseEffect` in the server
    /// struct); the client reads the full 32-bit value at 0x10C.
    pub use_effect: u16,
    /// Full client use parameter at 0x10C: a use-effect index for regular
    /// items or a direct amount for coupon/currency items (e.g. gold value).
    pub effect_group_0x10c: u32,
    /// Stored item-use delay.
    pub delay_use: u32,
    /// Stored honor price.
    pub price_honor: u32,
    /// Stored medal price.
    pub price_medal: u32,
    /// Stored gold price field.
    pub price_gold: u32,
    /// Gold buy price confirmed in the client UI (server struct name: `SellPrince`).
    pub buy_price: u32,
    /// Gold sell price confirmed in the client UI (server struct name: `Null_0`).
    pub sell_price: u32,
    /// Server `Classe` composite at 0x12C (class tens plus rank units), not a
    /// bitmask; the client compares `value / 10` with the player's class.
    pub class_requirement: u16,
    /// Client `SkinIndex` at 0x12E (1-based; the client stores
    /// `value - 1` as the actor skin index). It is not a
    /// `Objects/MeshList.bin` id.
    pub skin_index: u16,
    /// First of four equipment mesh ids at 0x130..0x137.
    pub mesh_id_variant: u16,
    /// Remaining equipment mesh ids at offsets 0x132, 0x134, 0x136.
    pub mesh_variants_extra: [u16; 3],
    /// First of four equipment texture ids at 0x138..0x13F.
    pub texture_id: u16,
    /// Remaining equipment texture ids at offsets 0x13A, 0x13C, 0x13E.
    pub texture_variants_extra: [u16; 3],
    /// Identifier used to locate the item's icon.
    pub icon_id: u16,
    /// Stored maximum stack size.
    pub max_stack: u16,
    /// `Conjunto`/appearance group at 0x144 (0..255), read by the client
    /// as an equipment color/tint byte. It is not the stat-set id
    /// indexed by `UI/SetItem.bin`.
    pub tint_id: u16,
    /// Whether the stored expiration flag is nonzero.
    pub expires: bool,
    /// Stored minimum level.
    pub min_level: u16,
    /// Stored equipment slot mask at `0x14C`. The traced client lookup maps
    /// bits `2..=15` to slots `2..=15`, and real tables also contain
    /// single-bit masks for bits 0, 1, and 16. All 32 bits are preserved.
    pub equipment_slot_mask: u32,
    /// Stored duration value; its unit and interpretation are not established here.
    pub duration: u32,
    /// Stored physical attack value.
    pub atk_fis: u16,
    /// Stored physical defense value.
    pub def_fis: u16,
    /// Stored magical attack value.
    pub mag_atk: u16,
    /// Stored magical defense value.
    pub def_mag: u16,
    /// Stored health value.
    pub hp: u16,
    /// Stored mana value.
    pub mp: u16,
    /// Stored rarity value.
    pub rarity: u8,
    /// Stored trade restriction type.
    pub trade_type: u8,
    /// Stored durability value.
    pub durability: u16,
    /// Three stored effect identifiers.
    pub effects: [u16; 3],
    /// Values corresponding to the three effect slots.
    pub effect_values: [u16; 3],
    /// Whether the stored change flag is nonzero.
    pub change: bool,
    /// Whether the stored reduction flag is nonzero.
    pub reduction: bool,
    /// Whether the stored fortification flag is nonzero.
    pub fortification: bool,
    /// Stored item rank.
    pub rank: u8,
    /// Stored maximum level.
    pub max_level: u16,
    /// Stored alternate price item type.
    pub type_price_item: u16,
    /// Stored alternate price item value.
    pub type_price_item_value: u16,
    /// Stored sealing eligibility value.
    pub can_sealed: u16,
}

/// Parsed item-list records and their source table metadata.
#[derive(Debug, Clone, Serialize)]
pub struct ItemListTable {
    /// Container and decoding summary.
    pub meta: TableMeta,
    /// Nonempty item records in source order.
    pub records: Vec<ItemRecord>,
}

pub fn parse_item_list(raw: &[u8], profile: &VersionProfile) -> Result<ItemListTable, TableError> {
    parse_item_list_with_policy(raw, profile, ChecksumPolicy::Required)
}

pub fn parse_item_list_with_policy(
    raw: &[u8],
    profile: &VersionProfile,
    policy: ChecksumPolicy,
) -> Result<ItemListTable, TableError> {
    let spec = &profile.tables.item_list;
    let cipher = CipherKind::from_name(&spec.cipher)?;
    let checksum = ChecksumKind::from_name(&spec.checksum)?;
    let dec = unwrap_table_container_with_policy(
        raw,
        TableContainerSpec::new(
            profile.table_container.header_len,
            spec.record_size,
            cipher,
            checksum,
            spec.checksum_start_k,
        )
        .with_policy(policy),
    )?;
    if dec.record_size < 440 {
        return Err(TableError::InvalidRecordSize(dec.record_size));
    }

    let mut records = Vec::new();
    let mut encoding_counts: BTreeMap<String, usize> = BTreeMap::new();
    let enc = &profile.table_container.string_encoding;
    let fb = profile.table_container.string_encoding_fallback.as_deref();
    for id in 0..dec.record_count {
        let rec = &dec.plain_body[id * dec.record_size..(id + 1) * dec.record_size];
        let (name, enc_n) = decode_cstr_with_profile(&rec[0..64], enc, fb);
        let (name_alt, enc_a) = decode_cstr_with_profile(&rec[64..128], enc, fb);
        if name.is_empty() && name_alt.is_empty() {
            continue;
        }
        let (description, enc_d) = decode_cstr_with_profile(&rec[128..256], enc, fb);
        if !name.is_empty() {
            *encoding_counts.entry(enc_n.to_string()).or_insert(0) += 1;
        }
        if !name_alt.is_empty() {
            *encoding_counts.entry(enc_a.to_string()).or_insert(0) += 1;
        }
        if !description.is_empty() {
            *encoding_counts.entry(enc_d.to_string()).or_insert(0) += 1;
        }
        records.push(ItemRecord {
            id,
            name,
            name_alt,
            description,
            is_stackable: rd_u16(rec, 0x100),
            item_type: rd_u16(rec, 0x102),
            use_flag_0x104: rd_u32(rec, 0x104),
            subtype_0x108: rd_i32(rec, 0x108),
            use_effect: rd_u16(rec, 0x10C),
            effect_group_0x10c: rd_u32(rec, 0x10C),
            delay_use: rd_u32(rec, 0x114),
            price_honor: rd_u32(rec, 0x118),
            price_medal: rd_u32(rec, 0x11C),
            price_gold: rd_u32(rec, 0x120),
            buy_price: rd_u32(rec, 0x124),
            sell_price: rd_u32(rec, 0x128),
            class_requirement: rd_u16(rec, 0x12C),
            skin_index: rd_u16(rec, 0x12E),
            mesh_id_variant: rd_u16(rec, 0x130),
            mesh_variants_extra: [rd_u16(rec, 0x132), rd_u16(rec, 0x134), rd_u16(rec, 0x136)],
            texture_id: rd_u16(rec, 0x138),
            texture_variants_extra: [rd_u16(rec, 0x13A), rd_u16(rec, 0x13C), rd_u16(rec, 0x13E)],
            icon_id: rd_u16(rec, 0x140),
            max_stack: rd_u16(rec, 0x142),
            tint_id: rd_u16(rec, 0x144),
            expires: rd_u8(rec, 0x148) != 0,
            min_level: rd_u16(rec, 0x14A),
            equipment_slot_mask: rd_u32(rec, 0x14C),
            duration: rd_u32(rec, 0x150),
            atk_fis: rd_u16(rec, 0x166),
            def_fis: rd_u16(rec, 0x168),
            mag_atk: rd_u16(rec, 0x16A),
            def_mag: rd_u16(rec, 0x16C),
            hp: rd_u16(rec, 0x174),
            mp: rd_u16(rec, 0x176),
            rarity: rd_u8(rec, 0x186),
            trade_type: rd_u8(rec, 0x189),
            durability: rd_u16(rec, 0x196),
            effects: [rd_u16(rec, 0x19C), rd_u16(rec, 0x19E), rd_u16(rec, 0x1A0)],
            effect_values: [rd_u16(rec, 0x1A2), rd_u16(rec, 0x1A4), rd_u16(rec, 0x1A6)],
            change: rd_u8(rec, 0x1A8) != 0,
            reduction: rd_u8(rec, 0x1A9) != 0,
            fortification: rd_u8(rec, 0x1AA) != 0,
            rank: rd_u8(rec, 0x1AB),
            max_level: rd_u16(rec, 0x1B0),
            type_price_item: rd_u16_opt(rec, 0x1B8),
            type_price_item_value: rd_u16_opt(rec, 0x1BA),
            can_sealed: rd_u16_opt(rec, 0x1CC),
        });
    }

    Ok(ItemListTable {
        meta: TableMeta {
            table: "item_list".into(),
            total_slots: dec.record_count,
            active_records: records.len(),
            record_size: dec.record_size,
            header_hex: encode_hex(&dec.header),
            checksum_hex: dec.stored_checksum.map(|c| format!("0x{c:08X}")),
            checksum_ok: dec.stored_checksum == dec.computed_checksum,
            roundtrip_ok: dec.roundtrip_ok,
            encoding_counts,
        },
        records,
    })
}

// ---------------------------------------------------------------------------
// 2. SkillData<N>.bin
// ---------------------------------------------------------------------------

/// Decoded fields of a nonempty skill-data record.
#[derive(Debug, Clone, Serialize)]
pub struct SkillRecord {
    /// Original slot index in the skill table.
    pub id: usize,
    /// `Index` in the server struct; the buff group shared by skill ranks.
    pub buff_group: u32,
    /// Stored required character level.
    pub required_level: u32,
    /// Stored maximum skill level.
    pub max_level: u32,
    /// Stored skill level.
    pub level: u32,
    /// `Classification` in the server struct.
    pub skill_group_0x10: u32,
    /// Primary skill name.
    pub name: String,
    /// Alternate skill name.
    pub name_alt: String,
    /// Stored skill point cost to learn the skill.
    pub learn_skill_point: i32,
    /// Stored price to learn the skill.
    pub learn_price: i32,
    /// Stored class identifier.
    pub class_id: i32,
    /// ItemList index shown in the skill tooltip (0 = none, 0xA0).
    pub item_id: u32,
    /// Numeric argument paired with the tooltip item reference (0xA4).
    pub item_value: u32,
    /// Client skill behavior selector: 4 = channeled/repeated attack packet,
    /// 5 = timed event skill (0xA8).
    pub skill_mode: u32,
    /// Stored mana cost.
    pub mp_cost: i32,
    /// Stored faction cost value.
    pub facion_cost: u32,
    /// Stored pre-cooldown value.
    pub pre_cooldown: u32,
    /// Stored cooldown duration in milliseconds.
    pub cooldown_ms: i32,
    /// Stored cooldown type.
    pub cooldown_type: u32,
    /// Stored target type.
    pub target_type: u32,
    /// Stored uniqueness type.
    pub unique_type: u32,
    /// Stored maximum number of targets.
    pub max_targets: u32,
    /// Stored cast distance (0xCC), before any weapon or target-specific adjustment.
    pub cast_range: u32,
    /// Legacy name for `cast_range`.
    pub unknown_0xcc: u32,
    /// Area radius (CSV `damageRange`, 0xD0), distinct from the cast distance.
    pub area_radius: u32,
    /// Legacy name for `area_radius`.
    pub range: u32,
    /// CSV `Success Rate` (0xD4). Values include 255, so keep the full word.
    pub raw_success_rate: u32,
    /// Legacy name for `raw_success_rate`.
    pub damage_range: u32,
    /// CSV `aggressive` (0xD8). Observed values are 0 and 1.
    pub aggressive_flag: u32,
    /// Legacy name for `aggressive_flag`.
    pub success_rate: u32,
    /// Historical key at 0xDC. This word matches the CSV `attribute` column.
    pub aggressive: u32,
    /// Stored buff/debuff selector.
    pub buff_debuff: u32,
    /// Historical key at 0xE4. This word matches the signed CSV `Aggro Value`.
    pub attribute: i32,
    /// Three instant effect types (0xEC..0xF8), in source slot order.
    pub instant_effect_ids: [u32; 3],
    /// Parallel raw values (0xF8..0x104). Keep values even when the type is zero.
    pub instant_effect_values: [u32; 3],
    /// Legacy name for `instant_effect_ids[0]`, also used in skill eligibility checks.
    pub condition_effect_id: u32,
    /// Legacy name for `instant_effect_values[0]`.
    pub damage: u32,
    /// Legacy name for `instant_effect_values[1]`.
    pub additional_damage: u32,
    /// Four stored effect identifiers.
    pub effect_ids: [i32; 4],
    /// Values associated with the four effect slots.
    pub effect_values: [i32; 4],
    /// Stored duration value; its unit is not established here.
    pub duration: u32,
    /// Three stored passive effect identifiers.
    pub passive_effect_ids: [u32; 3],
    /// Values associated with the three passive effect slots.
    pub passive_effect_values: [i32; 3],
    /// Stored cast time in milliseconds.
    pub cast_time_ms: i32,
    /// Stored impact delay in milliseconds.
    pub impact_delay_ms: i32,
    /// Stored projectile speed.
    pub projectile_speed: i32,
    /// Caster action/motion id played when the skill starts (0x14C).
    pub action_id: u32,
    /// Client action mode checked for 0/3/4/5/6 (0x150).
    pub action_mode: u32,
    /// Secondary caster action/motion id, e.g. 5 on every basic attack (0x154).
    pub action_id_2: u32,
    /// Stored caster animation value.
    pub self_animation: u32,
    /// Stored target animation value.
    pub target_animation: u32,
    /// Visual effect id played on skill start and stopped on cancellation (0x160).
    pub cast_effect_id: u32,
    /// `Anim` in the server struct (animation id at 0x164).
    pub effect_id: i32,
    /// Visual effect id resolved for the hit / delayed hit (0x168).
    pub target_effect_id: i32,
    /// Visual effect id used by the special target-type paths (0x16C).
    pub effect_id_2: u32,
    /// Visual effect id played by the skill handler final branch (0x170).
    pub effect_id_3: u32,
    /// Cast/use sound id (FSOUND, 0x174).
    pub sound_id: u32,
    /// Sound id played with the effect_id hit (0x178).
    pub sound_id_2: u32,
    /// Sound id played with the target_effect_id hit (0x17C).
    pub sound_id_3: u32,
    /// Sound mode: 0 = a random sound variant is played, 1 = single sound,
    /// 2 = other client-defined mode (0x180).
    pub sound_mode: u32,
    /// Four random sound variant ids, chosen when sound_mode is 0 (0x184..0x190).
    pub sound_variant_ids: [u32; 4],
    /// Model state id written by the client actor helper (0x194).
    pub model_state_id: u32,
    /// Persistent/buff visual effect id played and stopped by the effect system (0x198).
    pub buff_effect_id: i32,
    /// Cursor index into EffectTextureList.bin (0x19C). Zero means no explicit cursor.
    pub cursor_texture_id: u32,
    /// Legacy name for `cursor_texture_id`.
    pub special_effect_id: u32,
    /// Camera shake amplitude encoded as two decimal digits: units = X,
    /// tens = Y (0x1A4; 0 = no shake).
    pub camera_shake: u32,
    /// Camera shake duration in milliseconds (0x1A8; client defaults to 200).
    pub camera_shake_duration_ms: u32,
    /// Decoded skill description.
    pub description: String,
    /// Only set (1) on the 16 Last Stand skills; checked by the client
    /// skill-usable gate (0x2CC).
    pub last_stand: u32,
}

/// Parsed skill-data records and their source table metadata.
#[derive(Debug, Clone, Serialize)]
pub struct SkillDataTable {
    /// Container and decoding summary.
    pub meta: TableMeta,
    /// Nonempty skill records in source order.
    pub records: Vec<SkillRecord>,
}

pub fn parse_skill_data(
    raw: &[u8],
    profile: &VersionProfile,
) -> Result<SkillDataTable, TableError> {
    parse_skill_data_with_policy(raw, profile, ChecksumPolicy::Required)
}

pub fn parse_skill_data_with_policy(
    raw: &[u8],
    profile: &VersionProfile,
    policy: ChecksumPolicy,
) -> Result<SkillDataTable, TableError> {
    let spec = &profile.tables.skill_data;
    let cipher = CipherKind::from_name(&spec.cipher)?;
    let checksum = ChecksumKind::from_name(&spec.checksum)?;
    let dec = unwrap_table_container_with_policy(
        raw,
        TableContainerSpec::new(
            profile.table_container.header_len,
            spec.record_size,
            cipher,
            checksum,
            spec.checksum_start_k,
        )
        .with_policy(policy),
    )?;
    if dec.record_size < 672 {
        return Err(TableError::InvalidRecordSize(dec.record_size));
    }

    let mut records = Vec::new();
    let mut encoding_counts: BTreeMap<String, usize> = BTreeMap::new();
    let enc = &profile.table_container.string_encoding;
    let fb = profile.table_container.string_encoding_fallback.as_deref();
    for id in 0..dec.record_count {
        let rec = &dec.plain_body[id * dec.record_size..(id + 1) * dec.record_size];
        let (name, enc_n) = decode_cstr_with_profile(&rec[20..84], enc, fb);
        let (name_alt, enc_a) = decode_cstr_with_profile(&rec[84..148], enc, fb);
        if name.is_empty() && name_alt.is_empty() {
            continue;
        }
        let description_end = rec.len().min(716);
        let (description, enc_d) = decode_cstr_with_profile(&rec[428..description_end], enc, fb);
        if !name.is_empty() {
            *encoding_counts.entry(enc_n.to_string()).or_insert(0) += 1;
        }
        if !name_alt.is_empty() {
            *encoding_counts.entry(enc_a.to_string()).or_insert(0) += 1;
        }
        if !description.is_empty() {
            *encoding_counts.entry(enc_d.to_string()).or_insert(0) += 1;
        }
        let cast_range = rd_u32(rec, 204);
        let area_radius = rd_u32(rec, 208);
        let raw_success_rate = rd_u32(rec, 212);
        let aggressive_flag = rd_u32(rec, 216);
        let instant_effect_ids = std::array::from_fn(|i| rd_u32(rec, 236 + 4 * i));
        let instant_effect_values = std::array::from_fn(|i| rd_u32(rec, 248 + 4 * i));
        let cursor_texture_id = rd_u32(rec, 412);
        records.push(SkillRecord {
            id,
            buff_group: rd_u32(rec, 0),
            required_level: rd_u32(rec, 4),
            max_level: rd_u32(rec, 8),
            level: rd_u32(rec, 12),
            skill_group_0x10: rd_u32(rec, 16),
            name,
            name_alt,
            learn_skill_point: rd_i32(rec, 148),
            learn_price: rd_i32(rec, 152),
            class_id: rd_i32(rec, 156),
            item_id: rd_u32(rec, 160),
            item_value: rd_u32(rec, 164),
            skill_mode: rd_u32(rec, 168),
            mp_cost: rd_i32(rec, 172),
            facion_cost: rd_u32(rec, 176),
            pre_cooldown: rd_u32(rec, 180),
            cooldown_ms: rd_i32(rec, 184),
            cooldown_type: rd_u32(rec, 188),
            target_type: rd_u32(rec, 192),
            unique_type: rd_u32(rec, 196),
            max_targets: rd_u32(rec, 200),
            cast_range,
            unknown_0xcc: cast_range,
            area_radius,
            range: area_radius,
            raw_success_rate,
            damage_range: raw_success_rate,
            aggressive_flag,
            success_rate: aggressive_flag,
            aggressive: rd_u32(rec, 220),
            buff_debuff: rd_u32(rec, 224),
            attribute: rd_i32(rec, 228),
            instant_effect_ids,
            instant_effect_values,
            condition_effect_id: instant_effect_ids[0],
            damage: instant_effect_values[0],
            additional_damage: instant_effect_values[1],
            effect_ids: [
                rd_i32(rec, 260),
                rd_i32(rec, 264),
                rd_i32(rec, 268),
                rd_i32(rec, 272),
            ],
            effect_values: [
                rd_i32(rec, 276),
                rd_i32(rec, 280),
                rd_i32(rec, 284),
                rd_i32(rec, 288),
            ],
            duration: rd_u32(rec, 292),
            passive_effect_ids: [rd_u32(rec, 296), rd_u32(rec, 300), rd_u32(rec, 304)],
            passive_effect_values: [rd_i32(rec, 308), rd_i32(rec, 312), rd_i32(rec, 316)],
            cast_time_ms: rd_i32(rec, 320),
            impact_delay_ms: rd_i32(rec, 324),
            projectile_speed: rd_i32(rec, 328),
            action_id: rd_u32(rec, 332),
            action_mode: rd_u32(rec, 336),
            action_id_2: rd_u32(rec, 340),
            self_animation: rd_u32(rec, 344),
            target_animation: rd_u32(rec, 348),
            cast_effect_id: rd_u32(rec, 352),
            effect_id: rd_i32(rec, 356),
            target_effect_id: rd_i32(rec, 360),
            effect_id_2: rd_u32(rec, 364),
            effect_id_3: rd_u32(rec, 368),
            sound_id: rd_u32(rec, 372),
            sound_id_2: rd_u32(rec, 376),
            sound_id_3: rd_u32(rec, 380),
            sound_mode: rd_u32(rec, 384),
            sound_variant_ids: [
                rd_u32(rec, 388),
                rd_u32(rec, 392),
                rd_u32(rec, 396),
                rd_u32(rec, 400),
            ],
            model_state_id: rd_u32(rec, 404),
            buff_effect_id: rd_i32(rec, 408),
            cursor_texture_id,
            special_effect_id: cursor_texture_id,
            camera_shake: rd_u32(rec, 420),
            camera_shake_duration_ms: rd_u32(rec, 424),
            description,
            last_stand: rd_u32_opt(rec, 716),
        });
    }

    Ok(SkillDataTable {
        meta: TableMeta {
            table: "skill_data".into(),
            total_slots: dec.record_count,
            active_records: records.len(),
            record_size: dec.record_size,
            header_hex: encode_hex(&dec.header),
            checksum_hex: dec.stored_checksum.map(|c| format!("0x{c:08X}")),
            checksum_ok: dec.stored_checksum == dec.computed_checksum,
            roundtrip_ok: dec.roundtrip_ok,
            encoding_counts,
        },
        records,
    })
}

// ---------------------------------------------------------------------------
// 3. SL.bin
// ---------------------------------------------------------------------------

/// One nonempty server-list slot.
#[derive(Debug, Clone, Serialize)]
pub struct SlRecord {
    /// Original slot index in the source table.
    pub slot: usize,
    /// Group index derived from the slot index.
    pub group: usize,
    /// Slot index within its group of 32.
    pub slot_in_group: usize,
    /// Decoded textual address.
    pub ip: String,
    /// Four stored binary address bytes.
    pub ip_bin: [u8; 4],
    /// Decoded primary name.
    pub name: String,
    /// Stored server status value.
    pub status: i32,
    /// Stored nation identifier.
    pub nation_id: i32,
    /// Channel selector printed by the client's SLInfo as "Channel". Values are
    /// variant-specific: the 304-byte Brazilian table stores `1` on both PvE
    /// rows, while the 72-byte table stores `0` on every active row (including PvE).
    pub channel_type: i32,
}

/// Parsed server-list records and metadata.
#[derive(Debug, Clone, Serialize)]
pub struct SlTable {
    /// Source table and parsing metadata.
    pub meta: TableMeta,
    /// Records retained by the parser in source order.
    pub records: Vec<SlRecord>,
}

pub fn parse_sl(raw: &[u8], profile: &VersionProfile) -> Result<SlTable, TableError> {
    let spec = &profile.tables.sl;
    let cipher = CipherKind::from_name(&spec.cipher)?;
    let checksum = ChecksumKind::from_name(&spec.checksum)?;
    let dec = unwrap_table_container(raw, 0, spec.record_size, cipher, checksum, 0)?;
    if dec.record_size < 48 {
        return Err(TableError::InvalidRecordSize(dec.record_size));
    }
    let name_len = dec.record_size - 48;

    let mut records = Vec::new();
    let mut encoding_counts: BTreeMap<String, usize> = BTreeMap::new();
    let enc = &profile.table_container.string_encoding;
    let fb = profile.table_container.string_encoding_fallback.as_deref();
    for slot in 0..dec.record_count {
        let rec = &dec.plain_body[slot * dec.record_size..(slot + 1) * dec.record_size];
        if rec.iter().all(|&b| b == 0) {
            continue;
        }
        let (ip, enc_i) = decode_cstr_with_profile(&rec[0..32], enc, fb);
        let ip_bin = [rec[32], rec[33], rec[34], rec[35]];
        let (name, enc_n) = decode_cstr_with_profile(&rec[36..36 + name_len], enc, fb);
        if !ip.is_empty() {
            *encoding_counts.entry(enc_i.to_string()).or_insert(0) += 1;
        }
        if !name.is_empty() {
            *encoding_counts.entry(enc_n.to_string()).or_insert(0) += 1;
        }
        let tail_off = 36 + name_len;
        records.push(SlRecord {
            slot,
            group: slot / 32,
            slot_in_group: slot % 32,
            ip,
            ip_bin,
            name,
            status: rd_i32(rec, tail_off),
            nation_id: rd_i32(rec, tail_off + 4),
            channel_type: rd_i32(rec, tail_off + 8),
        });
    }

    Ok(SlTable {
        meta: TableMeta {
            table: "sl".into(),
            total_slots: dec.record_count,
            active_records: records.len(),
            record_size: dec.record_size,
            header_hex: String::new(),
            checksum_hex: None,
            checksum_ok: true,
            roundtrip_ok: dec.roundtrip_ok,
            encoding_counts,
        },
        records,
    })
}

// ---------------------------------------------------------------------------
// 4. Ani/BoneAniList.bin
// ---------------------------------------------------------------------------

pub const BONE_ANI_RECORD_SIZE: usize = 22_728;

/// One nonempty skeleton animation-list record.
#[derive(Debug, Clone, Serialize)]
pub struct BoneAniRecord {
    /// Original record index in the source table.
    pub index: usize,
    /// Decoded skeleton name.
    pub skeleton_name: String,
    /// Stored bone count.
    pub bone_count: i32,
    /// Stored part count.
    pub part_count: i32,
    /// Runtime `.bon` buffer pointer slot (overwritten at load time) `[CONFIRMED-UNUSED]`.
    pub reserved_ptr_0x88: i32,
    /// First 8 u32 words at `0x8C`; word 0 is the `.an2` clip count and the
    /// following words are per-animation header data, not per-part counts.
    pub part_counts_preview: [i32; 8],
    /// Metadata dword at `0x4AC`. In the five inspected client builds the
    /// record field is read only as a zero/nonzero action-timing flag:
    /// a nonzero value scales a computed timer by `0.6` for the parameter
    /// range `5..=8`. It is not a numeric `ms_per_subframe` value.
    pub speed_override_0x4ac: u32,
}

/// Parsed skeleton animation list and metadata.
#[derive(Debug, Clone, Serialize)]
pub struct BoneAniListTable {
    /// Source table and parsing metadata.
    pub meta: TableMeta,
    /// Number of source bytes after the fixed-capacity table.
    pub tail_bytes: usize,
    /// Records retained by the parser in source order.
    pub records: Vec<BoneAniRecord>,
}

pub fn parse_bone_ani_list(
    raw: &[u8],
    profile: &VersionProfile,
) -> Result<BoneAniListTable, TableError> {
    let cap = profile.tables.bone_ani_list.skeleton_capacity;
    let main_bytes = cap * BONE_ANI_RECORD_SIZE;
    if raw.len() < main_bytes {
        return Err(TableError::Truncated {
            expected: main_bytes,
            actual: raw.len(),
        });
    }
    let tail_bytes = raw.len() - main_bytes;
    let mut records = Vec::new();
    for idx in 0..cap {
        let rec = &raw[idx * BONE_ANI_RECORD_SIZE..(idx + 1) * BONE_ANI_RECORD_SIZE];
        let skeleton_name = decode_cp1252_cstr(&rec[0..128]);
        let bone_count = rd_i32(rec, 0x80);
        if skeleton_name.is_empty() && bone_count == 0 {
            continue;
        }
        let mut preview = [0i32; 8];
        for (i, slot) in preview.iter_mut().enumerate() {
            *slot = rd_i32(rec, 0x8C + i * 4);
        }
        records.push(BoneAniRecord {
            index: idx,
            skeleton_name,
            bone_count,
            part_count: rd_i32(rec, 0x84),
            reserved_ptr_0x88: rd_i32(rec, 0x88),
            part_counts_preview: preview,
            speed_override_0x4ac: rd_u32(rec, 0x4AC),
        });
    }

    Ok(BoneAniListTable {
        meta: TableMeta {
            table: "bone_ani_list".into(),
            total_slots: cap,
            active_records: records.len(),
            record_size: BONE_ANI_RECORD_SIZE,
            header_hex: String::new(),
            checksum_hex: None,
            checksum_ok: true,
            encoding_counts: BTreeMap::new(),
            roundtrip_ok: true,
        },
        tail_bytes,
        records,
    })
}

// ---------------------------------------------------------------------------
// 5. Ani/AniTable.bin
// ---------------------------------------------------------------------------

pub const ANI_TABLE_RECORD_SIZE: usize = 14;

/// One nonempty animation table slot.
#[derive(Debug, Clone, Serialize)]
pub struct AniTableEntry {
    /// Original skeleton slot index.
    pub skeleton_index: usize,
    /// Original animation slot index within the skeleton.
    pub slot_index: usize,
    /// Stored action identifier.
    pub action_id: u16,
    /// Stored sound identifier.
    pub sound_id: i16,
    /// Client displacement/knockback scalar (real values 0, 20, 30), not a
    /// loop flag; the historical JSON name is `flag`.
    pub flag: u8,
    /// Decoded animation filename.
    pub an2_name: String,
}

/// Parsed animation table and its dimensions.
#[derive(Debug, Clone, Serialize)]
pub struct AniTable {
    /// Source table and parsing metadata.
    pub meta: TableMeta,
    /// Number of skeleton slots in the table.
    pub skeleton_capacity: usize,
    /// Number of animation slots per skeleton, derived from the file size.
    pub slots_per_skeleton: usize,
    /// Records retained by the parser in source order.
    pub records: Vec<AniTableEntry>,
}

pub fn parse_ani_table(raw: &[u8], profile: &VersionProfile) -> Result<AniTable, TableError> {
    let skels = profile.tables.bone_ani_list.skeleton_capacity;
    let per_skeleton = skels * ANI_TABLE_RECORD_SIZE;
    if per_skeleton == 0 || !raw.len().is_multiple_of(per_skeleton) {
        return Err(TableError::SizeMismatch {
            body_len: raw.len(),
            record_size: per_skeleton.max(1),
        });
    }
    // The record grid is self-describing by file size; the profile value is a
    // hint and hybrid clients can ship a different slot count.
    let slots = raw.len() / per_skeleton;

    let mut records = Vec::new();
    for s in 0..skels {
        for slot in 0..slots {
            let off = (s * slots + slot) * ANI_TABLE_RECORD_SIZE;
            let rec = &raw[off..off + ANI_TABLE_RECORD_SIZE];
            let an2_name = decode_cp1252_cstr(&rec[5..14]);
            if an2_name.is_empty() {
                continue;
            }
            records.push(AniTableEntry {
                skeleton_index: s,
                slot_index: slot,
                action_id: rd_u16(rec, 0),
                sound_id: rd_u16(rec, 2) as i16,
                flag: rec[4],
                an2_name,
            });
        }
    }

    Ok(AniTable {
        meta: TableMeta {
            table: "ani_table".into(),
            total_slots: skels * slots,
            active_records: records.len(),
            record_size: ANI_TABLE_RECORD_SIZE,
            header_hex: String::new(),
            checksum_hex: None,
            checksum_ok: true,
            encoding_counts: BTreeMap::new(),
            roundtrip_ok: true,
        },
        skeleton_capacity: skels,
        slots_per_skeleton: slots,
        records,
    })
}

// ---------------------------------------------------------------------------
// 6. Ani/ValidIndex.bin
// ---------------------------------------------------------------------------

pub const VALID_INDEX_SLOTS_PER_SKELETON: usize = 256;

/// Nonzero valid-index entries for a skeleton.
#[derive(Debug, Clone, Serialize)]
pub struct ValidIndexSkeleton {
    /// Original skeleton slot index.
    pub skeleton_index: usize,
    /// Nonzero index values retained in source order.
    pub valid_indices: Vec<i32>,
}

/// Parsed valid-index table and metadata.
#[derive(Debug, Clone, Serialize)]
pub struct ValidIndexTable {
    /// Source table and parsing metadata.
    pub meta: TableMeta,
    /// Records retained by the parser in source order.
    pub records: Vec<ValidIndexSkeleton>,
}

pub fn parse_valid_index(
    raw: &[u8],
    profile: &VersionProfile,
) -> Result<ValidIndexTable, TableError> {
    let skels = profile.tables.bone_ani_list.skeleton_capacity;
    let expected = skels * VALID_INDEX_SLOTS_PER_SKELETON * 4;
    if raw.len() != expected {
        return Err(TableError::SizeMismatch {
            body_len: raw.len(),
            record_size: VALID_INDEX_SLOTS_PER_SKELETON * 4,
        });
    }

    let mut records = Vec::new();
    for s in 0..skels {
        let mut vals = Vec::new();
        for i in 0..VALID_INDEX_SLOTS_PER_SKELETON {
            let v = rd_i32(raw, (s * VALID_INDEX_SLOTS_PER_SKELETON + i) * 4);
            if v != 0 {
                vals.push(v);
            }
        }
        if !vals.is_empty() {
            records.push(ValidIndexSkeleton {
                skeleton_index: s,
                valid_indices: vals,
            });
        }
    }

    Ok(ValidIndexTable {
        meta: TableMeta {
            table: "valid_index".into(),
            total_slots: skels * VALID_INDEX_SLOTS_PER_SKELETON,
            active_records: records.len(),
            record_size: 4,
            header_hex: String::new(),
            checksum_hex: None,
            checksum_ok: true,
            encoding_counts: BTreeMap::new(),
            roundtrip_ok: true,
        },
        records,
    })
}

// ---------------------------------------------------------------------------
// 7 & 8. Objects/MeshList.bin & Objects/LODList.bin
// ---------------------------------------------------------------------------

pub const MESH_LIST_RECORD_SIZE: usize = 96;

/// One nonempty mesh-list entry.
#[derive(Debug, Clone, Serialize)]
pub struct MeshListEntry {
    /// Original record index in the source table.
    pub id: usize,
    /// Stored object type.
    pub object_type: u32,
    /// Decoded source asset path.
    pub path: String,
}

/// Parsed mesh list and metadata.
#[derive(Debug, Clone, Serialize)]
pub struct MeshListTable {
    /// Source table and parsing metadata.
    pub meta: TableMeta,
    /// Records retained by the parser in source order.
    pub records: Vec<MeshListEntry>,
}

pub fn parse_mesh_list(raw: &[u8], table_name: &str) -> Result<MeshListTable, TableError> {
    if !raw.len().is_multiple_of(MESH_LIST_RECORD_SIZE) {
        return Err(TableError::SizeMismatch {
            body_len: raw.len(),
            record_size: MESH_LIST_RECORD_SIZE,
        });
    }
    let count = raw.len() / MESH_LIST_RECORD_SIZE;
    let mut records = Vec::new();
    for id in 0..count {
        let rec = &raw[id * MESH_LIST_RECORD_SIZE..(id + 1) * MESH_LIST_RECORD_SIZE];
        let path = decode_cp1252_cstr(&rec[4..68]);
        if path.is_empty() {
            continue;
        }
        records.push(MeshListEntry {
            id,
            object_type: rd_u32(rec, 0),
            path,
        });
    }

    Ok(MeshListTable {
        meta: TableMeta {
            table: table_name.into(),
            total_slots: count,
            active_records: records.len(),
            record_size: MESH_LIST_RECORD_SIZE,
            header_hex: String::new(),
            checksum_hex: None,
            checksum_ok: true,
            encoding_counts: BTreeMap::new(),
            roundtrip_ok: true,
        },
        records,
    })
}

// ---------------------------------------------------------------------------
// 9. Texture/MeshTextureList.bin
// ---------------------------------------------------------------------------

pub const MESH_TEXTURE_LIST_RECORD_SIZE: usize = 260;

/// One nonempty mesh-texture list entry.
#[derive(Debug, Clone, Serialize)]
pub struct MeshTextureEntry {
    /// Original record index in the source table.
    pub id: usize,
    /// Decoded source asset path.
    pub path: String,
}

/// Parsed mesh-texture list and metadata.
#[derive(Debug, Clone, Serialize)]
pub struct MeshTextureListTable {
    /// Source table and parsing metadata.
    pub meta: TableMeta,
    /// Records retained by the parser in source order.
    pub records: Vec<MeshTextureEntry>,
}

pub fn parse_mesh_texture_list(raw: &[u8]) -> Result<MeshTextureListTable, TableError> {
    if !raw.len().is_multiple_of(MESH_TEXTURE_LIST_RECORD_SIZE) {
        return Err(TableError::SizeMismatch {
            body_len: raw.len(),
            record_size: MESH_TEXTURE_LIST_RECORD_SIZE,
        });
    }
    let count = raw.len() / MESH_TEXTURE_LIST_RECORD_SIZE;
    let mut records = Vec::new();
    for id in 0..count {
        let rec =
            &raw[id * MESH_TEXTURE_LIST_RECORD_SIZE..(id + 1) * MESH_TEXTURE_LIST_RECORD_SIZE];
        let path = decode_cp1252_cstr(rec);
        if path.is_empty() {
            continue;
        }
        records.push(MeshTextureEntry { id, path });
    }

    Ok(MeshTextureListTable {
        meta: TableMeta {
            table: "mesh_texture_list".into(),
            total_slots: count,
            active_records: records.len(),
            record_size: MESH_TEXTURE_LIST_RECORD_SIZE,
            header_hex: String::new(),
            checksum_hex: None,
            checksum_ok: true,
            encoding_counts: BTreeMap::new(),
            roundtrip_ok: true,
        },
        records,
    })
}

// ---------------------------------------------------------------------------
// 10. UI/MobPos.bin
// ---------------------------------------------------------------------------

pub const MOB_POS_RECORD_SIZE: usize = 416;

/// A pair of stored two-dimensional coordinates.
#[derive(Debug, Clone, Serialize)]
pub struct Coord2D {
    /// Stored X coordinate.
    pub x: u32,
    /// Stored Y coordinate.
    pub y: u32,
}

/// One nonempty mob position record.
#[derive(Debug, Clone, Serialize)]
pub struct MobPosRecord {
    /// Original slot index in the source table.
    pub slot: usize,
    /// Stored mob identifier.
    pub mob_id: u32,
    /// Decoded mob code.
    pub code: String,
    /// Nonzero coordinate pairs retained in source order.
    pub positions: Vec<Coord2D>,
}

/// Parsed mob position records and metadata.
#[derive(Debug, Clone, Serialize)]
pub struct MobPosTable {
    /// Source table and parsing metadata.
    pub meta: TableMeta,
    /// Records retained by the parser in source order.
    pub records: Vec<MobPosRecord>,
}

pub fn parse_mob_pos(raw: &[u8]) -> Result<MobPosTable, TableError> {
    if !raw.len().is_multiple_of(MOB_POS_RECORD_SIZE) {
        return Err(TableError::SizeMismatch {
            body_len: raw.len(),
            record_size: MOB_POS_RECORD_SIZE,
        });
    }
    let count = raw.len() / MOB_POS_RECORD_SIZE;
    let mut records = Vec::new();
    for slot in 0..count {
        let rec = &raw[slot * MOB_POS_RECORD_SIZE..(slot + 1) * MOB_POS_RECORD_SIZE];
        let mob_id = rd_u32(rec, 0);
        let code = decode_cp1252_cstr(&rec[4..16]);
        if mob_id == 0 && code.is_empty() {
            continue;
        }
        let mut positions = Vec::new();
        for p in 0..50 {
            let x = rd_u32(rec, 16 + p * 8);
            let y = rd_u32(rec, 20 + p * 8);
            if x > 0 || y > 0 {
                positions.push(Coord2D { x, y });
            }
        }
        records.push(MobPosRecord {
            slot,
            mob_id,
            code,
            positions,
        });
    }

    Ok(MobPosTable {
        meta: TableMeta {
            table: "mob_pos".into(),
            total_slots: count,
            active_records: records.len(),
            record_size: MOB_POS_RECORD_SIZE,
            header_hex: String::new(),
            checksum_hex: None,
            checksum_ok: true,
            encoding_counts: BTreeMap::new(),
            roundtrip_ok: true,
        },
        records,
    })
}

// ---------------------------------------------------------------------------
// 11. UI/npcpos.bin
// ---------------------------------------------------------------------------

pub const NPC_POS_RECORD_SIZE: usize = 12;

/// One nonempty NPC position record.
#[derive(Debug, Clone, Serialize)]
pub struct NpcPosRecord {
    /// Original slot index in the source table.
    pub slot: usize,
    /// Stored NPC identifier.
    pub npc_id: u32,
    /// Stored X coordinate.
    pub x: u32,
    /// Stored Y coordinate.
    pub y: u32,
}

/// Parsed NPC position records and metadata.
#[derive(Debug, Clone, Serialize)]
pub struct NpcPosTable {
    /// Source table and parsing metadata.
    pub meta: TableMeta,
    /// Record count declared by the source header.
    pub declared_count: u32,
    /// Records retained by the parser in source order.
    pub records: Vec<NpcPosRecord>,
}

pub fn parse_npc_pos(raw: &[u8]) -> Result<NpcPosTable, TableError> {
    if raw.len() < 4 {
        return Err(TableError::Truncated {
            expected: 4,
            actual: raw.len(),
        });
    }
    let declared_count = rd_u32(raw, 0);
    let body = &raw[4..];
    if !body.len().is_multiple_of(NPC_POS_RECORD_SIZE) {
        return Err(TableError::SizeMismatch {
            body_len: body.len(),
            record_size: NPC_POS_RECORD_SIZE,
        });
    }
    let total_slots = body.len() / NPC_POS_RECORD_SIZE;
    let mut records = Vec::new();
    for slot in 0..total_slots {
        let rec = &body[slot * NPC_POS_RECORD_SIZE..(slot + 1) * NPC_POS_RECORD_SIZE];
        let npc_id = rd_u32(rec, 0);
        let x = rd_u32(rec, 4);
        let y = rd_u32(rec, 8);
        if npc_id == 0 && x == 0 && y == 0 {
            continue;
        }
        records.push(NpcPosRecord { slot, npc_id, x, y });
    }

    Ok(NpcPosTable {
        meta: TableMeta {
            table: "npc_pos".into(),
            total_slots,
            active_records: records.len(),
            record_size: NPC_POS_RECORD_SIZE,
            header_hex: String::new(),
            checksum_hex: None,
            checksum_ok: true,
            encoding_counts: BTreeMap::new(),
            roundtrip_ok: true,
        },
        declared_count,
        records,
    })
}

// ---------------------------------------------------------------------------
// 12. Effect/An2Info.bin
// ---------------------------------------------------------------------------

/// One nonempty animation information record.
#[derive(Debug, Clone, Serialize)]
pub struct An2InfoRecord {
    /// Original record index in the source table.
    pub index: usize,
    /// Decoded animation path.
    pub an2_path: String,
    /// First four stored trigger parameters.
    pub trigger_params_preview: [i32; 4],
}

/// Parsed animation information records and metadata.
#[derive(Debug, Clone, Serialize)]
pub struct An2InfoTable {
    /// Source table and parsing metadata.
    pub meta: TableMeta,
    /// Records retained by the parser in source order.
    pub records: Vec<An2InfoRecord>,
}

pub fn parse_an2_info(raw: &[u8]) -> Result<An2InfoTable, TableError> {
    if raw.len() < 4 {
        return Err(TableError::Truncated {
            expected: 4,
            actual: raw.len(),
        });
    }
    let count = rd_u32(raw, 0) as usize;
    let body = &raw[4..];
    if count == 0 || !body.len().is_multiple_of(count) {
        return Err(TableError::SizeMismatch {
            body_len: body.len(),
            record_size: count.max(1),
        });
    }
    let record_size = body.len() / count;
    if record_size < 80 {
        return Err(TableError::InvalidRecordSize(record_size));
    }

    let mut records = Vec::with_capacity(count);
    for index in 0..count {
        let rec = &body[index * record_size..(index + 1) * record_size];
        let an2_path = decode_cp1252_cstr(&rec[0..64]);
        let trigger_params_preview = [
            rd_i32(rec, 64),
            rd_i32(rec, 68),
            rd_i32(rec, 72),
            rd_i32(rec, 76),
        ];
        records.push(An2InfoRecord {
            index,
            an2_path,
            trigger_params_preview,
        });
    }

    Ok(An2InfoTable {
        meta: TableMeta {
            table: "an2_info".into(),
            total_slots: count,
            active_records: records.len(),
            record_size,
            header_hex: String::new(),
            checksum_hex: None,
            checksum_ok: true,
            encoding_counts: BTreeMap::new(),
            roundtrip_ok: true,
        },
        records,
    })
}

// ---------------------------------------------------------------------------
// 13. UI/Mapname0601.bin, Ani/TreeScale.bin, bgm/bgmlist.bin
// ---------------------------------------------------------------------------

/// Parses `UI/Mapname0601.bin` (256 slots × 64 B CP1252) into `(sector_x, sector_y, name)`.
pub fn parse_map_names(raw: &[u8]) -> Vec<(u8, u8, String)> {
    let mut out = Vec::new();
    for (i, chunk) in raw.as_chunks::<64>().0.iter().enumerate() {
        let name = decode_cp1252_cstr(chunk);
        if !name.is_empty() && !name.to_ascii_lowercase().starts_with("zone") {
            out.push(((i % 16) as u8, (i / 16) as u8, name));
        }
    }
    out
}

/// Parses `Ani/TreeScale.bin` (140 slots × 32 B: `char[16]` code + `[f32; 4]` params).
pub fn parse_tree_scales(raw: &[u8]) -> Vec<(String, [f32; 4])> {
    let mut out = Vec::new();
    for chunk in raw.as_chunks::<32>().0 {
        let code = decode_cp1252_cstr(&chunk[0..16]);
        if code.is_empty() {
            continue;
        }
        let params = [
            f32::from_le_bytes([chunk[16], chunk[17], chunk[18], chunk[19]]),
            f32::from_le_bytes([chunk[20], chunk[21], chunk[22], chunk[23]]),
            f32::from_le_bytes([chunk[24], chunk[25], chunk[26], chunk[27]]),
            f32::from_le_bytes([chunk[28], chunk[29], chunk[30], chunk[31]]),
        ];
        out.push((code, params));
    }
    out
}

/// Parses `bgm/bgmlist.bin` (fixed 64-byte ASCII/CP1252 track paths).
pub fn parse_bgm_list(raw: &[u8]) -> Vec<String> {
    raw.as_chunks::<64>()
        .0
        .iter()
        .map(|c| decode_cp1252_cstr(c))
        .filter(|s| !s.is_empty())
        .collect()
}

/// Decoded record from `UI\SetItem.bin` (216 B stride, 1024 slots, `BIN_KEY_1` + `Sum32` `start_k = 64`, `header_len = 0`).
#[derive(Debug, Clone, Serialize)]
pub struct SetItemRecord {
    /// Original record index in the source table.
    pub id: usize,
    /// Decoded primary name.
    pub name: String,
    /// Decoded alternate name.
    pub name_alt: String,
    /// Stored number of set pieces.
    pub piece_count: u16,
    /// Stored set effect identifier.
    pub set_effect_id: u16,
    /// Item identifiers in source slot order.
    pub item_ids: [u16; 12],
    /// Required piece counts for the six bonus slots.
    pub bonus_req_pieces: [u16; 6],
    /// Six raw words at `0xA8`; historical name, not a confirmed activation type.
    pub bonus_proc_type: [u16; 6],
    /// Six stored bonus chance values; their exact interpretation is unverified.
    pub bonus_chance: [u16; 6],
    /// Effect identifiers for the six bonus slots.
    pub bonus_effect_ids: [u16; 6],
    /// Values corresponding to the six bonus slots.
    pub bonus_effect_values: [u16; 6],
}

/// Parses decrypted `UI\SetItem.bin` payload (or raw encrypted file via `decrypt_set_item_bin`).
pub fn parse_set_item_records(decrypted: &[u8]) -> Vec<SetItemRecord> {
    let mut out = Vec::new();
    for (id, c) in decrypted.as_chunks::<216>().0.iter().enumerate() {
        let piece_count = u16::from_le_bytes([c[0x80], c[0x81]]);
        let name = decode_cp1252_cstr(&c[0x00..0x40]);
        if piece_count == 0 && name.is_empty() {
            continue;
        }
        let mut item_ids = [0u16; 12];
        for i in 0..12 {
            item_ids[i] = u16::from_le_bytes([c[0x84 + i * 2], c[0x85 + i * 2]]);
        }
        let mut bonus_req_pieces = [0u16; 6];
        let mut bonus_proc_type = [0u16; 6];
        let mut bonus_chance = [0u16; 6];
        let mut bonus_effect_ids = [0u16; 6];
        let mut bonus_effect_values = [0u16; 6];
        for i in 0..6 {
            bonus_req_pieces[i] = u16::from_le_bytes([c[0x9C + i * 2], c[0x9D + i * 2]]);
            bonus_proc_type[i] = u16::from_le_bytes([c[0xA8 + i * 2], c[0xA9 + i * 2]]);
            bonus_chance[i] = u16::from_le_bytes([c[0xB4 + i * 2], c[0xB5 + i * 2]]);
            bonus_effect_ids[i] = u16::from_le_bytes([c[0xC0 + i * 2], c[0xC1 + i * 2]]);
            bonus_effect_values[i] = u16::from_le_bytes([c[0xCC + i * 2], c[0xCD + i * 2]]);
        }
        out.push(SetItemRecord {
            id,
            name,
            name_alt: decode_cp1252_cstr(&c[0x40..0x80]),
            piece_count,
            set_effect_id: u16::from_le_bytes([c[0x82], c[0x83]]),
            item_ids,
            bonus_req_pieces,
            bonus_proc_type,
            bonus_chance,
            bonus_effect_ids,
            bonus_effect_values,
        });
    }
    out
}

/// Decoded record from `UI\PackItem.bin` (90 B stride, 5000 slots, raw).
#[derive(Debug, Clone, Serialize)]
pub struct PackItemRecord {
    /// Original record index in the source table.
    pub id: usize,
    /// Item identifiers in source slot order.
    pub item_ids: [u16; 15],
    /// Quantities in source slot order.
    pub quantities: [u16; 15],
    /// Stored minimum enhancement values in source slot order.
    pub enchant_min: [u8; 15],
    /// Stored maximum enhancement values in source slot order.
    pub enchant_max: [u8; 15],
}

pub fn parse_pack_item_records(raw: &[u8]) -> Vec<PackItemRecord> {
    let mut out = Vec::new();
    for (id, c) in raw.as_chunks::<90>().0.iter().enumerate() {
        let mut item_ids = [0u16; 15];
        let mut quantities = [0u16; 15];
        let mut enchant_min = [0u8; 15];
        let mut enchant_max = [0u8; 15];
        for i in 0..15 {
            item_ids[i] = u16::from_le_bytes([c[i * 2], c[i * 2 + 1]]);
            quantities[i] = u16::from_le_bytes([c[0x1E + i * 2], c[0x1F + i * 2]]);
            enchant_min[i] = c[0x3C + i];
            enchant_max[i] = c[0x4B + i];
        }
        if item_ids.iter().all(|&x| x == 0) {
            continue;
        }
        out.push(PackItemRecord {
            id,
            item_ids,
            quantities,
            enchant_min,
            enchant_max,
        });
    }
    out
}

/// Decoded record from `UI\RandItem.bin` (180 B stride, 4000 slots, raw).
#[derive(Debug, Clone, Serialize)]
pub struct RandItemRecord {
    /// Original record index in the source table.
    pub id: usize,
    /// Item identifiers in source slot order.
    pub item_ids: [u32; 15],
    /// Quantities in source slot order.
    pub quantities: [u16; 15],
    /// Stored selection weights in source slot order.
    pub weights: [u16; 15],
    /// Stored minimum enhancement values in source slot order.
    pub enchant_min: [u8; 15],
    /// Stored maximum enhancement values in source slot order.
    pub enchant_max: [u8; 15],
    /// Stored announcement flags in source slot order.
    pub announce_flags: [u16; 15],
}

pub fn parse_rand_item_records(raw: &[u8]) -> Vec<RandItemRecord> {
    let mut out = Vec::new();
    for (id, c) in raw.as_chunks::<180>().0.iter().enumerate() {
        let mut item_ids = [0u32; 15];
        let mut quantities = [0u16; 15];
        let mut weights = [0u16; 15];
        let mut enchant_min = [0u8; 15];
        let mut enchant_max = [0u8; 15];
        let mut announce_flags = [0u16; 15];
        for i in 0..15 {
            item_ids[i] = u32::from_le_bytes([c[i * 4], c[i * 4 + 1], c[i * 4 + 2], c[i * 4 + 3]]);
            quantities[i] = u16::from_le_bytes([c[0x3C + i * 2], c[0x3D + i * 2]]);
            weights[i] = u16::from_le_bytes([c[0x5A + i * 2], c[0x5B + i * 2]]);
            enchant_min[i] = c[0x78 + i];
            enchant_max[i] = c[0x87 + i];
            announce_flags[i] = u16::from_le_bytes([c[0x96 + i * 2], c[0x97 + i * 2]]);
        }
        if item_ids.iter().all(|&x| x == 0) {
            continue;
        }
        out.push(RandItemRecord {
            id,
            item_ids,
            quantities,
            weights,
            enchant_min,
            enchant_max,
            announce_flags,
        });
    }
    out
}

/// Decoded cell from `Env\ZoneConnect01.bin` (16x16 row-major `u8`): four
/// 2-bit direction values, low to high `north`, `south`, `west`, `east`;
/// each is non-zero when that direction is connected.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
pub struct ZoneConnectCell(
    /// Packed two-bit directional connection values from the source cell.
    pub u8,
);

impl ZoneConnectCell {
    pub fn north(self) -> bool {
        (self.0 & 0x03) != 0
    }
    pub fn south(self) -> bool {
        (self.0 & 0x0C) != 0
    }
    pub fn west(self) -> bool {
        (self.0 & 0x30) != 0
    }
    pub fn east(self) -> bool {
        (self.0 & 0xC0) != 0
    }
}

pub fn parse_zone_connect(raw: &[u8]) -> Vec<ZoneConnectCell> {
    raw.iter().take(256).copied().map(ZoneConnectCell).collect()
}

/// Decoded record from `Env\MapAtt01.bin` (16x16 row-major, 16 B/cell).
#[derive(Debug, Clone, Copy, Serialize)]
pub struct MapAttCell {
    /// Raw float at offset `0x00`; its meaning is not established.
    pub unk_f32_0x00: f32,
    /// Raw float at offset `0x04`; its meaning is not established.
    pub unk_f32_0x04: f32,
    /// Raw float at offset `0x08`; view or fog distance is a hypothesis.
    pub view_or_fog_dist: f32,
    /// Raw word at offset `0x0C`; the client reads its low 16 bits as a map/zone selector.
    pub bgm_or_zone_id: u32,
}

pub fn parse_map_att(raw: &[u8]) -> Vec<MapAttCell> {
    raw.as_chunks::<16>()
        .0
        .iter()
        .take(256)
        .map(|c| MapAttCell {
            unk_f32_0x00: f32::from_le_bytes([c[0], c[1], c[2], c[3]]),
            unk_f32_0x04: f32::from_le_bytes([c[4], c[5], c[6], c[7]]),
            view_or_fog_dist: f32::from_le_bytes([c[8], c[9], c[10], c[11]]),
            bgm_or_zone_id: u32::from_le_bytes([c[12], c[13], c[14], c[15]]),
        })
        .collect()
}

/// Decoded record from `Effect\SetitemEffect.bin` (84 B stride, 256 slots, raw).
#[derive(Debug, Clone, Serialize)]
pub struct SetitemEffectRecord {
    /// Original record index in the source table.
    pub id: usize,
    /// Four mesh effect identifiers; `layer0` is a historical name.
    pub layer0_effect_ids: [u16; 4],
    /// Four particle effect identifiers.
    pub part_effect_ids: [u16; 4],
    /// Four container effect identifiers; the historical field name is misleading.
    pub mesh_or_bill_effect_ids: [u16; 4],
    /// Four packed ARGB colors for mesh effects.
    pub layer0_colors_argb: [u32; 4],
    /// Four packed ARGB colors for particle effects.
    pub part_colors_argb: [u32; 4],
    /// Four packed ARGB colors for container effects.
    pub mesh_colors_argb: [u32; 4],
    /// Four stored mesh attachment/effect-type codes, not confirmed bone indices.
    pub layer0_attach_bones: [u8; 4],
    /// Four stored particle attachment codes, not confirmed bone indices.
    pub part_attach_bones: [u8; 4],
    /// Four stored container attachment codes, not confirmed bone indices.
    pub mesh_attach_bones: [u8; 4],
}

pub fn parse_setitem_effect_records(raw: &[u8]) -> Vec<SetitemEffectRecord> {
    let mut out = Vec::new();
    for (id, c) in raw.as_chunks::<84>().0.iter().enumerate() {
        let mut layer0_effect_ids = [0u16; 4];
        let mut part_effect_ids = [0u16; 4];
        let mut mesh_or_bill_effect_ids = [0u16; 4];
        let mut layer0_colors_argb = [0u32; 4];
        let mut part_colors_argb = [0u32; 4];
        let mut mesh_colors_argb = [0u32; 4];
        let mut layer0_attach_bones = [0u8; 4];
        let mut part_attach_bones = [0u8; 4];
        let mut mesh_attach_bones = [0u8; 4];
        for i in 0..4 {
            layer0_effect_ids[i] = u16::from_le_bytes([c[i * 2], c[i * 2 + 1]]);
            part_effect_ids[i] = u16::from_le_bytes([c[0x08 + i * 2], c[0x09 + i * 2]]);
            mesh_or_bill_effect_ids[i] = u16::from_le_bytes([c[0x10 + i * 2], c[0x11 + i * 2]]);
            layer0_colors_argb[i] = u32::from_le_bytes([
                c[0x18 + i * 4],
                c[0x19 + i * 4],
                c[0x1A + i * 4],
                c[0x1B + i * 4],
            ]);
            part_colors_argb[i] = u32::from_le_bytes([
                c[0x28 + i * 4],
                c[0x29 + i * 4],
                c[0x2A + i * 4],
                c[0x2B + i * 4],
            ]);
            mesh_colors_argb[i] = u32::from_le_bytes([
                c[0x38 + i * 4],
                c[0x39 + i * 4],
                c[0x3A + i * 4],
                c[0x3B + i * 4],
            ]);
            layer0_attach_bones[i] = c[0x48 + i];
            part_attach_bones[i] = c[0x4C + i];
            mesh_attach_bones[i] = c[0x50 + i];
        }
        if layer0_effect_ids == [0; 4]
            && part_effect_ids == [0; 4]
            && mesh_or_bill_effect_ids == [0; 4]
        {
            continue;
        }
        out.push(SetitemEffectRecord {
            id,
            layer0_effect_ids,
            part_effect_ids,
            mesh_or_bill_effect_ids,
            layer0_colors_argb,
            part_colors_argb,
            mesh_colors_argb,
            layer0_attach_bones,
            part_attach_bones,
            mesh_attach_bones,
        });
    }
    out
}

#[cfg(test)]
mod extra_bin_tests {
    use super::*;

    #[test]
    fn item_equipment_slot_mask_is_distinct_from_class_requirement() {
        let registry = aika_profile::ProfileRegistry::load_builtins().unwrap();
        let mut profile = registry.get("header12_suffix6_sl304").unwrap().clone();
        profile.table_container.header_len = 0;
        profile.tables.item_list.cipher = "none".into();
        profile.tables.item_list.checksum = "none".into();
        for record_size in [448, 464] {
            profile.tables.item_list.record_size = record_size;
            let mut raw = vec![0u8; record_size * 2];
            let rec = &mut raw[record_size..];
            rec[0] = b'A';
            rec[0x12c..0x12e].copy_from_slice(&0x1234u16.to_le_bytes());
            rec[0x14c..0x150].copy_from_slice(&0x8765_4321u32.to_le_bytes());
            let table = parse_item_list(&raw, &profile).unwrap();
            assert_eq!(table.records.len(), 1);
            assert_eq!(table.records[0].id, 1);
            assert_eq!(table.records[0].class_requirement, 0x1234);
            assert_eq!(table.records[0].equipment_slot_mask, 0x8765_4321);
        }
    }

    #[test]
    fn parses_map_names_and_tree_scales() {
        let mut map_buf = vec![0u8; 128];
        map_buf[64..72].copy_from_slice(b"Alcatraz");
        let maps = parse_map_names(&map_buf);
        assert_eq!(maps, vec![(1, 0, "Alcatraz".to_string())]);

        let mut tree_buf = vec![0u8; 32];
        tree_buf[0..10].copy_from_slice(b"FL01010101");
        tree_buf[16..20].copy_from_slice(&3.0f32.to_le_bytes());
        let trees = parse_tree_scales(&tree_buf);
        assert_eq!(trees.len(), 1);
        assert_eq!(trees[0].0, "FL01010101");
        assert!((trees[0].1[0] - 3.0).abs() < 1e-6);

        let zc = parse_zone_connect(&[0x55]);
        assert!(zc[0].north() && zc[0].south() && zc[0].west() && zc[0].east());
        let zc2 = parse_zone_connect(&[0xAA]);
        assert!(zc2[0].north() && zc2[0].south() && zc2[0].west() && zc2[0].east());

        let mut se_buf = vec![0u8; 84];
        se_buf[0x08..0x0A].copy_from_slice(&2547u16.to_le_bytes());
        se_buf[0x4C] = 7;
        let se = parse_setitem_effect_records(&se_buf);
        assert_eq!(se.len(), 1);
        assert_eq!(se[0].part_effect_ids[0], 2547);
        assert_eq!(se[0].part_attach_bones[0], 7);
    }

    #[test]
    fn parses_synthetic_extra_bins_and_skips_empty_slots() {
        let mut bgm = vec![0u8; 128];
        bgm[0..12].copy_from_slice(b"bgm/town.mp3");
        let bgms = parse_bgm_list(&bgm);
        assert_eq!(bgms, vec!["bgm/town.mp3".to_string()]);

        let mut set_buf = vec![0u8; 216 * 2];
        set_buf[0..8].copy_from_slice(b"HeroSet\0");
        set_buf[0x80..0x82].copy_from_slice(&4u16.to_le_bytes());
        set_buf[0x82..0x84].copy_from_slice(&12u16.to_le_bytes());
        set_buf[0x84..0x86].copy_from_slice(&1001u16.to_le_bytes());
        set_buf[0x9C..0x9E].copy_from_slice(&2u16.to_le_bytes());
        set_buf[0xC0..0xC2].copy_from_slice(&300u16.to_le_bytes());
        let sets = parse_set_item_records(&set_buf);
        assert_eq!(sets.len(), 1);
        assert_eq!(sets[0].name, "HeroSet");
        assert_eq!(sets[0].piece_count, 4);
        assert_eq!(sets[0].item_ids[0], 1001);
        assert_eq!(sets[0].bonus_req_pieces[0], 2);
        assert_eq!(sets[0].bonus_effect_ids[0], 300);

        let mut pack_buf = vec![0u8; 90 * 2];
        pack_buf[0..2].copy_from_slice(&500u16.to_le_bytes());
        pack_buf[0x1E..0x20].copy_from_slice(&3u16.to_le_bytes());
        pack_buf[0x3C] = 1;
        pack_buf[0x4B] = 5;
        let packs = parse_pack_item_records(&pack_buf);
        assert_eq!(packs.len(), 1);
        assert_eq!(packs[0].item_ids[0], 500);
        assert_eq!(packs[0].quantities[0], 3);
        assert_eq!(packs[0].enchant_min[0], 1);
        assert_eq!(packs[0].enchant_max[0], 5);

        let mut rand_buf = vec![0u8; 180 * 2];
        rand_buf[0..4].copy_from_slice(&9001u32.to_le_bytes());
        rand_buf[0x3C..0x3E].copy_from_slice(&2u16.to_le_bytes());
        rand_buf[0x5A..0x5C].copy_from_slice(&250u16.to_le_bytes());
        let rands = parse_rand_item_records(&rand_buf);
        assert_eq!(rands.len(), 1);
        assert_eq!(rands[0].item_ids[0], 9001);
        assert_eq!(rands[0].quantities[0], 2);
        assert_eq!(rands[0].weights[0], 250);

        let mut ma_buf = vec![0u8; 16 * 2];
        ma_buf[8..12].copy_from_slice(&120.0f32.to_le_bytes());
        ma_buf[12..16].copy_from_slice(&7u32.to_le_bytes());
        let ma = parse_map_att(&ma_buf);
        assert_eq!(ma.len(), 2);
        assert!((ma[0].view_or_fog_dist - 120.0).abs() < 1e-6);
        assert_eq!(ma[0].bgm_or_zone_id, 7);
    }
}
