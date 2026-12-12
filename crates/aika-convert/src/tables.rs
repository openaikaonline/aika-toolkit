//! Table conversion (`aika-convert table`), JSON serialization, and cross-reference validation.

use crate::ConvertError;
use aika_formats::table::{
    parse_an2_info, parse_ani_table, parse_bone_ani_list, parse_item_list, parse_mesh_list,
    parse_mesh_texture_list, parse_mob_pos, parse_npc_pos, parse_skill_data, parse_sl,
    parse_valid_index, TableMeta,
};
use aika_profile::VersionProfile;
use serde::Serialize;
use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

/// Supported static binary tables for Phase 1 (`MT`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TableKind {
    ItemList,
    BoneAniList,
    AniTable,
    ValidIndex,
    MeshList,
    LodList,
    MeshTextureList,
    SkillData,
    Sl,
    MobPos,
    NpcPos,
    An2Info,
}

impl TableKind {
    /// All 12 supported tables in priority order.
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
        }
    }

    /// Resolves a CLI table name or filename stem into a [`TableKind`].
    pub fn from_name(name: &str) -> Option<Self> {
        let low = name
            .trim()
            .trim_end_matches(".bin")
            .to_ascii_lowercase()
            .replace('-', "_");
        if low == "item_list" || low.starts_with("itemlist") {
            Some(TableKind::ItemList)
        } else if low == "skill_data" || low.starts_with("skilldata") {
            Some(TableKind::SkillData)
        } else if low == "sl" {
            Some(TableKind::Sl)
        } else if low == "bone_ani_list" || low == "boneanilist" {
            Some(TableKind::BoneAniList)
        } else if low == "ani_table" || low == "anitable" {
            Some(TableKind::AniTable)
        } else if low == "valid_index" || low == "validindex" {
            Some(TableKind::ValidIndex)
        } else if low == "mesh_list" || low == "meshlist" {
            Some(TableKind::MeshList)
        } else if low == "lod_list" || low == "lodlist" {
            Some(TableKind::LodList)
        } else if low == "mesh_texture_list" || low == "meshtexturelist" {
            Some(TableKind::MeshTextureList)
        } else if low == "mob_pos" || low == "mobpos" {
            Some(TableKind::MobPos)
        } else if low == "npc_pos" || low == "npcpos" {
            Some(TableKind::NpcPos)
        } else if low == "an2_info" || low == "an2info" {
            Some(TableKind::An2Info)
        } else {
            None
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
        }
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
            Ok((meta, serialize_json(&t)))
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
    }
}

fn serialize_json<T: Serialize>(value: &T) -> Vec<u8> {
    let mut s = serde_json::to_string_pretty(value).expect("serialize table JSON");
    s.push('\n');
    s.into_bytes()
}

/// Summary of a single cross-reference check.
#[derive(Debug, Clone, Serialize)]
pub struct RefCheckSummary {
    pub check: String,
    pub total_refs: usize,
    pub resolved: usize,
    pub unresolved: usize,
    pub sample_orphans: Vec<String>,
}

/// Cross-reference audit across tables and asset files in a client directory.
pub fn validate_cross_references(
    client_root: &Path,
    profile: &VersionProfile,
) -> Result<Vec<RefCheckSummary>, ConvertError> {
    let read_file = |rel: PathBuf| -> Result<Vec<u8>, ConvertError> {
        let full = client_root.join(&rel);
        fs::read(&full).map_err(|source| ConvertError::Io { path: full, source })
    };

    let item_path = TableKind::ItemList.relative_path(profile);
    let item_list = parse_item_list(&read_file(item_path.clone())?, profile).map_err(|source| {
        ConvertError::Table {
            path: client_root.join(&item_path),
            source,
        }
    })?;

    let mesh_list_path = TableKind::MeshList.relative_path(profile);
    let mesh_list =
        parse_mesh_list(&read_file(mesh_list_path.clone())?, "mesh_list").map_err(|source| {
            ConvertError::Table {
                path: client_root.join(&mesh_list_path),
                source,
            }
        })?;

    let tex_list_path = TableKind::MeshTextureList.relative_path(profile);
    let tex_list =
        parse_mesh_texture_list(&read_file(tex_list_path.clone())?).map_err(|source| {
            ConvertError::Table {
                path: client_root.join(&tex_list_path),
                source,
            }
        })?;

    let ani_path = TableKind::AniTable.relative_path(profile);
    let ani_table = parse_ani_table(&read_file(ani_path.clone())?, profile).map_err(|source| {
        ConvertError::Table {
            path: client_root.join(&ani_path),
            source,
        }
    })?;

    let mesh_ids: HashSet<usize> = mesh_list.records.iter().map(|r| r.id).collect();
    let tex_ids: HashSet<usize> = tex_list.records.iter().map(|r| r.id).collect();

    let mut checks = Vec::new();

    // 1. ItemList mesh_id_equip -> Objects/MeshList.bin index
    let mut item_mesh_refs = BTreeSet::new();
    let mut item_tex_refs = BTreeSet::new();
    for item in &item_list.records {
        if item.mesh_id_equip > 0 {
            item_mesh_refs.insert(item.mesh_id_equip as usize);
        }
        if item.texture_id > 0 {
            item_tex_refs.insert(item.texture_id as usize);
        }
    }
    let mesh_orphans: Vec<String> = item_mesh_refs
        .iter()
        .filter(|id| !mesh_ids.contains(id))
        .map(|id| id.to_string())
        .collect();
    checks.push(RefCheckSummary {
        check: "ItemList.mesh_id_equip -> Objects/MeshList.bin".into(),
        total_refs: item_mesh_refs.len(),
        resolved: item_mesh_refs.len() - mesh_orphans.len(),
        unresolved: mesh_orphans.len(),
        sample_orphans: mesh_orphans.into_iter().take(10).collect(),
    });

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
        if !client_root.join(&rel).is_file() {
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
        if !client_root.join(&rel).is_file() {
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
        if !client_root.join(&rel).is_file() {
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
