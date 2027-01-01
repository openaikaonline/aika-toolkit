//! Table conversion (`aika-convert table`), JSON serialization, and cross-reference validation.

use crate::ConvertError;
use aika_formats::table::parsers::{
    parse_map_att, parse_pack_item_records, parse_rand_item_records, parse_set_item_records,
    parse_setitem_effect_records, parse_zone_connect,
};
use aika_formats::table::{
    ChecksumKind, CipherKind, TableContainerSpec, unwrap_table_container_with_policy,
};
use aika_formats::table::{
    ChecksumPolicy, ItemListTable, ItemRecord, TableMeta, parse_an2_info, parse_ani_table,
    parse_bone_ani_list, parse_item_list, parse_item_list_with_policy, parse_mesh_list,
    parse_mesh_texture_list, parse_mob_pos, parse_npc_pos, parse_skill_data,
    parse_skill_data_with_policy, parse_sl, parse_valid_index,
};
use aika_profile::VersionProfile;
use serde::Serialize;
use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

/// Supported static binary tables.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TableKind {
    /// Item list table.
    ItemList,
    /// Bone animation list.
    BoneAniList,
    /// Animation table.
    AniTable,
    /// Valid animation indices.
    ValidIndex,
    /// Object mesh list.
    MeshList,
    /// Level-of-detail mesh list.
    LodList,
    /// Mesh texture list.
    MeshTextureList,
    /// Skill data table.
    SkillData,
    /// Server list table.
    Sl,
    /// Mob position table.
    MobPos,
    /// NPC position table.
    NpcPos,
    /// Animation information table.
    An2Info,
    /// Pack item table.
    PackItem,
    /// Random item table.
    RandItem,
    /// Map attributes.
    MapAtt,
    /// Zone connection cells.
    ZoneConnect,
    /// Set item visual effects.
    SetitemEffect,
    /// Item set bonuses.
    SetItem,
}

impl TableKind {
    /// Whether this table may be absent from a client during `table all`.
    pub fn is_optional(self) -> bool {
        matches!(
            self,
            Self::PackItem
                | Self::RandItem
                | Self::MapAtt
                | Self::ZoneConnect
                | Self::SetitemEffect
                | Self::SetItem
        )
    }

    /// Supported tables in priority order.
    pub const ALL: &'static [TableKind] = &[
        TableKind::ItemList,
        TableKind::BoneAniList,
        TableKind::AniTable,
        TableKind::ValidIndex,
        TableKind::MeshList,
        TableKind::LodList,
        TableKind::MeshTextureList,
        TableKind::SkillData,
        TableKind::Sl,
        TableKind::MobPos,
        TableKind::NpcPos,
        TableKind::An2Info,
        TableKind::PackItem,
        TableKind::RandItem,
        TableKind::MapAtt,
        TableKind::ZoneConnect,
        TableKind::SetitemEffect,
        TableKind::SetItem,
    ];

    pub fn canonical_name(self) -> &'static str {
        match self {
            TableKind::ItemList => "item_list",
            TableKind::BoneAniList => "bone_ani_list",
            TableKind::AniTable => "ani_table",
            TableKind::ValidIndex => "valid_index",
            TableKind::MeshList => "mesh_list",
            TableKind::LodList => "lod_list",
            TableKind::MeshTextureList => "mesh_texture_list",
            TableKind::SkillData => "skill_data",
            TableKind::Sl => "sl",
            TableKind::MobPos => "mob_pos",
            TableKind::NpcPos => "npc_pos",
            TableKind::An2Info => "an2_info",
            TableKind::PackItem => "pack_item",
            TableKind::RandItem => "rand_item",
            TableKind::MapAtt => "map_att",
            TableKind::ZoneConnect => "zone_connect",
            TableKind::SetitemEffect => "setitem_effect",
            TableKind::SetItem => "set_item",
        }
    }

    /// Resolves a canonical `snake_case` CLI table name into a [`TableKind`].
    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim() {
            "item_list" => Some(TableKind::ItemList),
            "skill_data" => Some(TableKind::SkillData),
            "sl" => Some(TableKind::Sl),
            "bone_ani_list" => Some(TableKind::BoneAniList),
            "ani_table" => Some(TableKind::AniTable),
            "valid_index" => Some(TableKind::ValidIndex),
            "mesh_list" => Some(TableKind::MeshList),
            "lod_list" => Some(TableKind::LodList),
            "mesh_texture_list" => Some(TableKind::MeshTextureList),
            "mob_pos" => Some(TableKind::MobPos),
            "npc_pos" => Some(TableKind::NpcPos),
            "an2_info" => Some(TableKind::An2Info),
            "pack_item" => Some(TableKind::PackItem),
            "rand_item" => Some(TableKind::RandItem),
            "map_att" => Some(TableKind::MapAtt),
            "zone_connect" => Some(TableKind::ZoneConnect),
            "setitem_effect" => Some(TableKind::SetitemEffect),
            "set_item" => Some(TableKind::SetItem),
            _ => None,
        }
    }

    /// Resolves the relative file path inside `<client>` using the active [`VersionProfile`].
    pub fn relative_path(self, profile: &VersionProfile) -> PathBuf {
        let suffix = &profile.table_container.filename_suffix;
        match self {
            TableKind::ItemList => PathBuf::from(format!("ItemList{suffix}.bin")),
            TableKind::SkillData => PathBuf::from(format!("SkillData{suffix}.bin")),
            TableKind::Sl => PathBuf::from(&profile.tables.sl.file),
            TableKind::BoneAniList => PathBuf::from(&profile.tables.bone_ani_list.file),
            TableKind::AniTable => PathBuf::from(&profile.tables.ani_table.file),
            TableKind::ValidIndex => PathBuf::from("Ani/ValidIndex.bin"),
            TableKind::MeshList => PathBuf::from("Objects/MeshList.bin"),
            TableKind::LodList => PathBuf::from("Objects/LODList.bin"),
            TableKind::MeshTextureList => PathBuf::from("Texture/MeshTextureList.bin"),
            TableKind::MobPos => PathBuf::from("UI/MobPos.bin"),
            TableKind::NpcPos => PathBuf::from("UI/npcpos.bin"),
            TableKind::An2Info => PathBuf::from("Effect/An2Info.bin"),
            TableKind::PackItem => PathBuf::from("UI/PackItem.bin"),
            TableKind::RandItem => PathBuf::from("UI/RandItem.bin"),
            TableKind::MapAtt => PathBuf::from("Env/MapAtt01.bin"),
            TableKind::ZoneConnect => PathBuf::from("Env/ZoneConnect01.bin"),
            TableKind::SetitemEffect => PathBuf::from("Effect/SetitemEffect.bin"),
            TableKind::SetItem => PathBuf::from("UI/SetItem.bin"),
        }
    }

    /// Resolves a table on disk: the profile's exact file name when it exists,
    /// otherwise the profile glob (`ItemList*.bin`, `SkillData*.bin`). Hybrid
    /// clients can use a different numeric suffix than the detected profile.
    pub fn resolve_path(self, client_dir: &Path, profile: &VersionProfile) -> PathBuf {
        let exact = self.relative_path(profile);
        if aika_profile::asset_layout::resolve(client_dir, &exact.to_string_lossy()).is_file() {
            return exact;
        }

        let raw_glob = match self {
            TableKind::ItemList => profile.tables.item_list.file_glob.as_str(),
            TableKind::SkillData => profile.tables.skill_data.file_glob.as_str(),
            _ => return exact,
        };
        let glob: String = if raw_glob.contains('*') {
            raw_glob.to_owned()
        } else {
            let stem_end = raw_glob
                .find(|c: char| c.is_ascii_digit())
                .unwrap_or(raw_glob.len());
            let ext_start = raw_glob.rfind('.').unwrap_or(raw_glob.len());
            format!("{}*{}", &raw_glob[..stem_end], &raw_glob[ext_start..])
        };
        let prefix = glob.split('*').next().unwrap_or("");
        let suffix = glob.rsplit('*').next().unwrap_or("");

        let Ok(entries) = fs::read_dir(client_dir) else {
            return exact;
        };
        let mut candidates: Vec<String> = entries
            .flatten()
            .filter_map(|entry| {
                let path = entry.path();
                if !path.is_file() {
                    return None;
                }
                let name = path.file_name()?.to_string_lossy().into_owned();
                let middle = name.strip_prefix(prefix)?.strip_suffix(suffix)?;
                if middle.is_empty() || !middle.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                Some(name)
            })
            .collect();
        candidates.sort();
        candidates
            .into_iter()
            .next()
            .map(PathBuf::from)
            .unwrap_or(exact)
    }
}

/// Decodes a binary table and serializes it to canonical pretty-printed JSON bytes.
pub fn export_table_json(
    kind: TableKind,
    raw: &[u8],
    profile: &VersionProfile,
    source_path: &Path,
) -> Result<(TableMeta, Vec<u8>), ConvertError> {
    let wrap_err = |source| ConvertError::Table {
        path: source_path.to_path_buf(),
        source,
    };

    match kind {
        TableKind::ItemList => {
            let t = parse_item_list(raw, profile).map_err(wrap_err)?;
            let meta = t.meta.clone();
            Ok((meta, serialize_item_table(&t)))
        }
        TableKind::SkillData => {
            let t = parse_skill_data(raw, profile).map_err(wrap_err)?;
            let meta = t.meta.clone();
            Ok((meta, serialize_json(&t)))
        }
        TableKind::Sl => {
            let t = parse_sl(raw, profile).map_err(wrap_err)?;
            let meta = t.meta.clone();
            Ok((meta, serialize_json(&t)))
        }
        TableKind::BoneAniList => {
            let t = parse_bone_ani_list(raw, profile).map_err(wrap_err)?;
            let meta = t.meta.clone();
            Ok((meta, serialize_json(&t)))
        }
        TableKind::AniTable => {
            let t = parse_ani_table(raw, profile).map_err(wrap_err)?;
            let meta = t.meta.clone();
            Ok((meta, serialize_json(&t)))
        }
        TableKind::ValidIndex => {
            let t = parse_valid_index(raw, profile).map_err(wrap_err)?;
            let meta = t.meta.clone();
            Ok((meta, serialize_json(&t)))
        }
        TableKind::MeshList => {
            let t = parse_mesh_list(raw, "mesh_list").map_err(wrap_err)?;
            let meta = t.meta.clone();
            Ok((meta, serialize_json(&t)))
        }
        TableKind::LodList => {
            let t = parse_mesh_list(raw, "lod_list").map_err(wrap_err)?;
            let meta = t.meta.clone();
            Ok((meta, serialize_json(&t)))
        }
        TableKind::MeshTextureList => {
            let t = parse_mesh_texture_list(raw).map_err(wrap_err)?;
            let meta = t.meta.clone();
            Ok((meta, serialize_json(&t)))
        }
        TableKind::MobPos => {
            let t = parse_mob_pos(raw).map_err(wrap_err)?;
            let meta = t.meta.clone();
            Ok((meta, serialize_json(&t)))
        }
        TableKind::NpcPos => {
            let t = parse_npc_pos(raw).map_err(wrap_err)?;
            let meta = t.meta.clone();
            Ok((meta, serialize_json(&t)))
        }
        TableKind::An2Info => {
            let t = parse_an2_info(raw).map_err(wrap_err)?;
            let meta = t.meta.clone();
            Ok((meta, serialize_json(&t)))
        }
        TableKind::PackItem => export_fixed(kind, raw, 90, parse_pack_item_records),
        TableKind::RandItem => export_fixed(kind, raw, 180, parse_rand_item_records),
        TableKind::MapAtt => export_fixed(kind, raw, 16, parse_map_att),
        TableKind::ZoneConnect => export_fixed(kind, raw, 1, parse_zone_connect),
        TableKind::SetitemEffect => export_fixed(kind, raw, 84, parse_setitem_effect_records),
        TableKind::SetItem => export_set_item(raw, source_path, ChecksumPolicy::Required),
    }
}

#[derive(Serialize)]
struct FixedTable<T> {
    meta: TableMeta,
    records: Vec<T>,
}

fn export_fixed<T: Serialize>(
    kind: TableKind,
    raw: &[u8],
    stride: usize,
    parse: fn(&[u8]) -> Vec<T>,
) -> Result<(TableMeta, Vec<u8>), ConvertError> {
    if !raw.len().is_multiple_of(stride) {
        return Err(ConvertError::InvalidArgument(format!(
            "{} has {} bytes, not a multiple of {stride}",
            kind.canonical_name(),
            raw.len()
        )));
    }
    if matches!(kind, TableKind::MapAtt | TableKind::ZoneConnect) && raw.len() != stride * 256 {
        return Err(ConvertError::InvalidArgument(format!(
            "{} must contain 256 cells",
            kind.canonical_name()
        )));
    }
    let records = parse(raw);
    let meta = TableMeta {
        table: kind.canonical_name().into(),
        total_slots: raw.len() / stride,
        active_records: records.len(),
        record_size: stride,
        checksum_ok: true,
        roundtrip_ok: true,
        ..Default::default()
    };
    let json = serialize_json(&FixedTable {
        meta: meta.clone(),
        records,
    });
    Ok((meta, json))
}

fn export_set_item(
    raw: &[u8],
    path: &Path,
    policy: ChecksumPolicy,
) -> Result<(TableMeta, Vec<u8>), ConvertError> {
    let spec = TableContainerSpec::new(0, 216, CipherKind::BinKey1, ChecksumKind::Sum32, 64)
        .with_policy(policy);
    let container =
        unwrap_table_container_with_policy(raw, spec).map_err(|source| ConvertError::Table {
            path: path.to_path_buf(),
            source,
        })?;
    let records = parse_set_item_records(&container.plain_body);
    let meta = TableMeta {
        table: "set_item".into(),
        total_slots: container.record_count,
        active_records: records.len(),
        record_size: 216,
        checksum_hex: container.stored_checksum.map(|v| format!("0x{v:08X}")),
        checksum_ok: container.stored_checksum == container.computed_checksum,
        roundtrip_ok: container.roundtrip_ok,
        ..Default::default()
    };
    let json = serialize_json(&FixedTable {
        meta: meta.clone(),
        records,
    });
    Ok((meta, json))
}

/// Like [`export_table_json`] but item/skill tables accept a mismatching
/// checksum trailer under [`ChecksumPolicy::Warn`].
pub fn export_table_json_with_policy(
    kind: TableKind,
    raw: &[u8],
    profile: &VersionProfile,
    source_path: &Path,
    policy: ChecksumPolicy,
) -> Result<(TableMeta, Vec<u8>), ConvertError> {
    let wrap_err = |source| ConvertError::Table {
        path: source_path.to_path_buf(),
        source,
    };
    match kind {
        TableKind::SetItem => export_set_item(raw, source_path, policy),
        TableKind::ItemList => {
            let table = parse_item_list_with_policy(raw, profile, policy).map_err(wrap_err)?;
            let meta = table.meta.clone();
            Ok((meta, serialize_item_table(&table)))
        }
        TableKind::SkillData => {
            let table = parse_skill_data_with_policy(raw, profile, policy).map_err(wrap_err)?;
            let meta = table.meta.clone();
            Ok((meta, serialize_json(&table)))
        }
        _ => export_table_json(kind, raw, profile, source_path),
    }
}
#[derive(Serialize)]
struct CompatibleItemRecord<'a> {
    #[serde(flatten)]
    item: &'a ItemRecord,
    class_mask: u16,
    class_bitmask: u32,
    mesh_id_equip: u16,
    set_id: u16,
}

#[derive(Serialize)]
struct CompatibleItemTable<'a> {
    meta: &'a TableMeta,
    records: Vec<CompatibleItemRecord<'a>>,
}

fn serialize_item_table(table: &ItemListTable) -> Vec<u8> {
    let records = table
        .records
        .iter()
        .map(|item| CompatibleItemRecord {
            item,
            class_mask: item.class_requirement,
            class_bitmask: item.equipment_slot_mask,
            mesh_id_equip: item.skin_index,
            set_id: item.tint_id,
        })
        .collect();
    serialize_json(&CompatibleItemTable {
        meta: &table.meta,
        records,
    })
}

fn serialize_json<T: Serialize>(value: &T) -> Vec<u8> {
    let mut s = serde_json::to_string_pretty(value).expect("serialize table JSON");
    s.push('\n');
    s.into_bytes()
}

/// Summary of a single cross-reference check.
#[derive(Debug, Clone, Serialize)]
pub struct RefCheckSummary {
    /// Name of the reference check.
    pub check: String,
    /// Number of references checked.
    pub total_refs: usize,
    /// Number of resolved references.
    pub resolved: usize,
    /// Number of unresolved references.
    pub unresolved: usize,
    /// Sample of unresolved references.
    pub sample_orphans: Vec<String>,
}

/// Cross-reference audit across tables and asset files in a client directory.
pub fn validate_cross_references(
    client_root: &Path,
    profile: &VersionProfile,
) -> Result<Vec<RefCheckSummary>, ConvertError> {
    validate_cross_references_with_policy(client_root, profile, ChecksumPolicy::Required)
}

/// Cross-reference audit with an explicit [`ChecksumPolicy`] for `ItemList`.
pub fn validate_cross_references_with_policy(
    client_root: &Path,
    profile: &VersionProfile,
    policy: ChecksumPolicy,
) -> Result<Vec<RefCheckSummary>, ConvertError> {
    let read_file = |rel: PathBuf| -> Result<Vec<u8>, ConvertError> {
        let full = aika_profile::asset_layout::resolve(client_root, &rel.to_string_lossy());
        fs::read(&full).map_err(|source| ConvertError::Io { path: full, source })
    };

    let item_path = TableKind::ItemList.resolve_path(client_root, profile);
    let item_list = parse_item_list_with_policy(&read_file(item_path.clone())?, profile, policy)
        .map_err(|source| ConvertError::Table {
            path: aika_profile::asset_layout::resolve(client_root, &item_path.to_string_lossy()),
            source,
        })?;

    let mesh_list_path = TableKind::MeshList.resolve_path(client_root, profile);
    let mesh_list =
        parse_mesh_list(&read_file(mesh_list_path.clone())?, "mesh_list").map_err(|source| {
            ConvertError::Table {
                path: aika_profile::asset_layout::resolve(
                    client_root,
                    &mesh_list_path.to_string_lossy(),
                ),
                source,
            }
        })?;

    let tex_list_path = TableKind::MeshTextureList.resolve_path(client_root, profile);
    let tex_list =
        parse_mesh_texture_list(&read_file(tex_list_path.clone())?).map_err(|source| {
            ConvertError::Table {
                path: aika_profile::asset_layout::resolve(
                    client_root,
                    &tex_list_path.to_string_lossy(),
                ),
                source,
            }
        })?;

    let ani_path = TableKind::AniTable.resolve_path(client_root, profile);
    let ani_table = parse_ani_table(&read_file(ani_path.clone())?, profile).map_err(|source| {
        ConvertError::Table {
            path: aika_profile::asset_layout::resolve(client_root, &ani_path.to_string_lossy()),
            source,
        }
    })?;

    let tex_ids: HashSet<usize> = tex_list.records.iter().map(|r| r.id).collect();

    let mut checks = Vec::new();

    // Item skin indices reference character skins, not static MeshList IDs.
    let mut item_tex_refs = BTreeSet::new();
    for item in &item_list.records {
        if item.texture_id > 0 {
            item_tex_refs.insert(item.texture_id as usize);
        }
    }

    // 2. ItemList texture_id -> Texture/MeshTextureList.bin index
    let tex_orphans: Vec<String> = item_tex_refs
        .iter()
        .filter(|id| !tex_ids.contains(id))
        .map(|id| id.to_string())
        .collect();
    checks.push(RefCheckSummary {
        check: "ItemList.texture_id -> Texture/MeshTextureList.bin".into(),
        total_refs: item_tex_refs.len(),
        resolved: item_tex_refs.len() - tex_orphans.len(),
        unresolved: tex_orphans.len(),
        sample_orphans: tex_orphans.into_iter().take(10).collect(),
    });

    // 3. Objects/MeshList.bin paths -> files on disk
    let mut ml_unresolved = Vec::new();
    for entry in &mesh_list.records {
        let rel = entry.path.replace("\\\\", "/").replace('\\', "/");
        if !aika_profile::asset_layout::resolve(client_root, &rel).is_file() {
            ml_unresolved.push(format!("[{}] {}", entry.id, entry.path));
        }
    }
    checks.push(RefCheckSummary {
        check: "Objects/MeshList.bin -> <client>/*.MS3 on disk".into(),
        total_refs: mesh_list.records.len(),
        resolved: mesh_list.records.len() - ml_unresolved.len(),
        unresolved: ml_unresolved.len(),
        sample_orphans: ml_unresolved.into_iter().take(10).collect(),
    });

    // 4. Texture/MeshTextureList.bin paths -> files on disk
    let mut tl_unresolved = Vec::new();
    for entry in &tex_list.records {
        let rel = entry.path.replace("\\\\", "/").replace('\\', "/");
        if !aika_profile::asset_layout::resolve(client_root, &rel).is_file() {
            tl_unresolved.push(format!("[{}] {}", entry.id, entry.path));
        }
    }
    checks.push(RefCheckSummary {
        check: "Texture/MeshTextureList.bin -> <client>/*.jit on disk".into(),
        total_refs: tex_list.records.len(),
        resolved: tex_list.records.len() - tl_unresolved.len(),
        unresolved: tl_unresolved.len(),
        sample_orphans: tl_unresolved.into_iter().take(10).collect(),
    });

    // 5. Ani/AniTable.bin unique an2_name -> <client>/Ani/<name>.an2 on disk
    let unique_an2: BTreeSet<&str> = ani_table
        .records
        .iter()
        .map(|r| r.an2_name.as_str())
        .collect();
    let mut an2_unresolved = Vec::new();
    for name in &unique_an2 {
        let rel = format!("Ani/{name}.an2");
        if !aika_profile::asset_layout::resolve(client_root, &rel).is_file() {
            an2_unresolved.push((*name).to_string());
        }
    }
    checks.push(RefCheckSummary {
        check: "Ani/AniTable.bin (unique an2) -> <client>/Ani/*.an2 on disk".into(),
        total_refs: unique_an2.len(),
        resolved: unique_an2.len() - an2_unresolved.len(),
        unresolved: an2_unresolved.len(),
        sample_orphans: an2_unresolved.into_iter().take(10).collect(),
    });

    Ok(checks)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use aika_formats::table::parse_ani_table;
    use aika_profile::{ProfileRegistry, VersionProfile};

    use super::TableKind;

    fn profile() -> VersionProfile {
        ProfileRegistry::load_builtins()
            .expect("builtin profiles")
            .get("header12_suffix11_sl72")
            .expect("known profile")
            .clone()
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aika-convert-table-{tag}-{unique}"));
        fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    #[test]
    fn table_path_falls_back_to_the_glob_suffix() {
        let dir = temp_dir("glob");
        let profile = profile();
        assert_eq!(
            TableKind::ItemList.resolve_path(&dir, &profile),
            PathBuf::from("ItemList11.bin")
        );

        fs::write(dir.join("ItemList4.bin"), b"x").expect("write");
        assert_eq!(
            TableKind::ItemList.resolve_path(&dir, &profile),
            PathBuf::from("ItemList4.bin")
        );

        fs::write(dir.join("ItemList4 EN.bin"), b"x").expect("write");
        assert_eq!(
            TableKind::ItemList.resolve_path(&dir, &profile),
            PathBuf::from("ItemList4.bin"),
            "localized variants are not numeric suffixes"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ani_table_slots_are_derived_from_file_size() {
        let mut profile = profile();
        profile.tables.bone_ani_list.skeleton_capacity = 1;
        profile.tables.ani_table.slots = 1520;

        let raw = vec![0_u8; 1540 * 14];
        let table = parse_ani_table(&raw, &profile).expect("parse");

        assert_eq!(table.slots_per_skeleton, 1540);
        assert_eq!(table.meta.total_slots, 1540);
    }
}
