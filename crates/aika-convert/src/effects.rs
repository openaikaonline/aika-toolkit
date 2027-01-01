//! Visual effects conversion and auditing (`Effect/*` -> JSON + glTF 2.0 `.glb`).

use crate::glb::{classify_texture_alpha, write_static_mesh_glb};
use crate::maps::build_objects_index_public;
use crate::meshes::{ms3_to_static_ir, TextureResolver};
use crate::{write_manifest_json, ConvertError};
use aika_formats::effects::{
    count_fixed_records, parse_bill_effects, parse_contain_effects, parse_decal_effects,
    parse_effect_mesh_list, parse_effect_texture_list, parse_mesh_effects, parse_mob_effects,
    parse_part_effects, parse_skill_effects, parse_tail_effects, BillEffectRecord, EffectError,
    MeshEffectRecord, CONTAIN_EFFECT_RECORD, DECAL_EFFECT_RECORD, MOB_EFFECT_RECORD,
    SKIN_EFFECT_RECORD, SKIN_EFFECT_ROWS, TAIL_EFFECT_RECORD,
};
use aika_formats::jit::decode_jit;
use aika_formats::ms3::parse_ms3_with_profile;
use aika_formats::naming::NameRegistry;
use aika_ir::{AlphaModeIr, MaterialIr, MeshPrimitiveIr, StaticMeshIr, TextureIr};
use aika_profile::VersionProfile;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

/// Structural audit result for one effect table.
#[derive(Debug, Clone, Serialize)]
pub struct EffectTableAudit {
    /// Source table filename.
    pub file: String,
    /// Source table size in bytes.
    pub bytes: usize,
    /// Number of fixed-size slots in the table.
    pub total_slots: usize,
    /// Number of nonempty records found by the table parser.
    pub active_records: usize,
    /// Whether the table passed its structural audit.
    pub ok: bool,
    /// Details of the audit or the encountered parse error.
    pub note: String,
}

/// Structural and reference audit of a client effect directory.
#[derive(Debug, Default, Clone, Serialize)]
pub struct ClientEffectAuditReport {
    /// Number of effect tables read for auditing.
    pub tables_total: usize,
    /// Number of tables that passed their structural audit.
    pub tables_ok: usize,
    /// Number of tables that failed their structural audit.
    pub tables_failed: usize,
    /// Per-table structural audit results.
    pub tables: Vec<EffectTableAudit>,
    /// Number of active mesh-effect records.
    pub mesh_effects_active: usize,
    /// Number of mesh effects whose mesh reference resolved.
    pub mesh_effects_mesh_resolved: usize,
    /// Number of mesh effects whose texture reference resolved.
    pub mesh_effects_tex_resolved: usize,
    /// Number of active billboard-effect records.
    pub bill_effects_active: usize,
    /// Number of billboard effects whose texture reference resolved.
    pub bill_effects_tex_resolved: usize,
    /// Number of active particle-effect records.
    pub part_effects_active: usize,
    /// Number of particle effects whose texture reference resolved.
    pub part_effects_tex_resolved: usize,
    /// Number of particle effects with decoded curves.
    pub part_effects_with_curves: usize,
    /// Number of active skill-effect records.
    pub skill_effects_active: usize,
    /// Number of positive child effect references in skill-effect slots.
    pub skill_effect_links_total: usize,
    /// Number of skill-effect references targeting a nonempty row of the tagged table.
    pub skill_effect_links_resolved: usize,
    /// Number of positive skill-effect references with an unrecognized type.
    pub skill_effect_links_unknown_type: usize,
    /// Number of positive visual references in mob-effect slots, including repeats.
    pub mob_effect_links_total: usize,
    /// Number of mob-effect references targeting nonempty skill-effect records.
    pub mob_effect_links_resolved: usize,
    /// Number of child references counted in container-effect records.
    pub contain_effect_links_total: usize,
    /// Number of container child references resolved during the audit.
    pub contain_effect_links_resolved: usize,
    /// Number of container children with an unrecognized effect type.
    pub contain_effect_links_unknown_type: usize,
    /// Number of JT30 BC7 textures successfully decoded.
    pub jt30_bc7_decoded: usize,
    /// Number of textures with the corrupt `JT3\0` header.
    pub jt3_null_corrupt: usize,
}

/// One effect keyframe in a JSON export.
#[derive(Debug, Clone, Serialize)]
pub struct ExportedEffectKeyframe {
    /// Source curve time value.
    pub time: f32,
    /// Color in normalized red, green, blue, alpha order.
    pub color_rgba: [f32; 4],
    /// Remaining decoded floating-point curve values.
    pub channels: Vec<f32>,
}

fn argb_u32_to_rgba_f32(argb: u32) -> [f32; 4] {
    let a = ((argb >> 24) & 0xFF) as f32 / 255.0;
    let r = ((argb >> 16) & 0xFF) as f32 / 255.0;
    let g = ((argb >> 8) & 0xFF) as f32 / 255.0;
    let b = (argb & 0xFF) as f32 / 255.0;
    [r, g, b, a]
}

/// Serialized metadata and curves for an exported effect.
#[derive(Debug, Clone, Serialize)]
pub struct ExportedEffectJson {
    /// Effect category represented by this export.
    pub kind: String,
    /// Original effect-table row index.
    pub id: usize,
    /// Referenced mesh identifier, when the effect uses a mesh.
    pub mesh_id: Option<u32>,
    /// Resolved mesh path, if available.
    pub mesh_path: Option<String>,
    /// Referenced texture identifier, if present.
    pub texture_id: Option<u32>,
    /// Resolved texture path, if available.
    pub texture_path: Option<String>,
    /// Historical raw value; for mesh effects this is the direction selector.
    pub blend_mode: u32,
    /// Mesh direction selector, absent for billboard effects.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_direction: Option<u32>,
    /// Visibility cull distance stored in the source effect.
    pub cull_distance: f32,
    /// Keyframe count stored in the source effect.
    pub keyframe_count: u32,
    /// Lifetime, cycle time and texture cycle time, in milliseconds.
    pub timing_ms: [u32; 3],
    /// Decoded keyframes included in the export.
    pub keyframes: Vec<ExportedEffectKeyframe>,
    /// Explanation of approximations made by the exporter.
    pub approximation_note: String,
}

fn find_effect_texture(client_dir: &Path, raw_path: &str) -> Option<PathBuf> {
    let norm = raw_path.replace('\\', "/");
    let direct = aika_profile::asset_layout::resolve(client_dir, &norm);
    if direct.is_file() {
        return Some(direct);
    }
    let fname = Path::new(&norm).file_name()?.to_string_lossy();
    for sub in ["Effect", "Effect/STextures", "Texture"] {
        let cand = aika_profile::asset_layout::resolve(client_dir, &format!("{sub}/{fname}"));
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

/// Runs a 100% structural and cross-reference audit of `Effect/*.bin` and special `.jit` files.
pub fn audit_client_effects(client_dir: &Path) -> ClientEffectAuditReport {
    let mut rep = ClientEffectAuditReport::default();
    let eff = aika_profile::asset_layout::dir(client_dir, "Effect");
    let obj_idx = build_objects_index_public(client_dir);

    let mut mesh_list: HashMap<usize, String> = HashMap::new();
    let mut tex_list: HashMap<usize, String> = HashMap::new();

    if let Ok(raw) = fs::read(eff.join("EffectMeshList.bin")) {
        rep.tables_total += 1;
        match parse_effect_mesh_list(&raw) {
            Ok(v) => {
                rep.tables_ok += 1;
                for e in &v {
                    mesh_list.insert(e.id, e.path.clone());
                }
                if let Ok(obj_raw) = fs::read(
                    aika_profile::asset_layout::dir(client_dir, "Objects").join("MeshList.bin"),
                ) {
                    if let Ok(tbl) = aika_formats::table::parse_mesh_list(&obj_raw, "MeshList") {
                        for e in tbl.records {
                            mesh_list.entry(e.id).or_insert(e.path);
                        }
                    }
                }
                rep.tables.push(EffectTableAudit {
                    file: "EffectMeshList.bin".into(),
                    bytes: raw.len(),
                    total_slots: raw.len() / 100,
                    active_records: v.len(),
                    ok: true,
                    note: "100 B/rec".into(),
                });
            }
            Err(e) => {
                rep.tables_failed += 1;
                rep.tables.push(EffectTableAudit {
                    file: "EffectMeshList.bin".into(),
                    bytes: raw.len(),
                    total_slots: 0,
                    active_records: 0,
                    ok: false,
                    note: e.to_string(),
                });
            }
        }
    }

    for tname in ["EffectTextureList.bin", "EffectSTextureList.bin"] {
        if let Ok(raw) = fs::read(eff.join(tname)) {
            rep.tables_total += 1;
            match parse_effect_texture_list(&raw, tname) {
                Ok(v) => {
                    rep.tables_ok += 1;
                    if tname == "EffectTextureList.bin" {
                        for e in &v {
                            tex_list.insert(e.id, e.path.clone());
                        }
                    }
                    rep.tables.push(EffectTableAudit {
                        file: tname.into(),
                        bytes: raw.len(),
                        total_slots: raw.len() / 260,
                        active_records: v.len(),
                        ok: true,
                        note: "260 B/rec MAX_PATH".into(),
                    });
                }
                Err(e) => {
                    rep.tables_failed += 1;
                    rep.tables.push(EffectTableAudit {
                        file: tname.into(),
                        bytes: raw.len(),
                        total_slots: 0,
                        active_records: 0,
                        ok: false,
                        note: e.to_string(),
                    });
                }
            }
        }
    }

    let mut valid_effect_ids = HashSet::new();

    if let Ok(raw) = fs::read(eff.join("MeshEffects.bin")) {
        rep.tables_total += 1;
        match parse_mesh_effects(&raw) {
            Ok(v) => {
                rep.tables_ok += 1;
                rep.mesh_effects_active = v.len();
                for r in &v {
                    valid_effect_ids.insert((b'M', r.id));
                    if let Some(mp) = mesh_list.get(&(r.mesh_id as usize)) {
                        let key = Path::new(mp)
                            .file_stem()
                            .map(|s| s.to_string_lossy().to_ascii_lowercase())
                            .unwrap_or_default();
                        if obj_idx.contains_key(&key) {
                            rep.mesh_effects_mesh_resolved += 1;
                        }
                    }
                    if let Some(tp) = tex_list.get(&(r.texture_id as usize)) {
                        if find_effect_texture(client_dir, tp).is_some() {
                            rep.mesh_effects_tex_resolved += 1;
                        }
                    }
                }
                rep.tables.push(EffectTableAudit {
                    file: "MeshEffects.bin".into(),
                    bytes: raw.len(),
                    total_slots: raw.len() / 624,
                    active_records: v.len(),
                    ok: true,
                    note: "624 B/rec".into(),
                });
            }
            Err(e) => {
                rep.tables_failed += 1;
                rep.tables.push(EffectTableAudit {
                    file: "MeshEffects.bin".into(),
                    bytes: raw.len(),
                    total_slots: 0,
                    active_records: 0,
                    ok: false,
                    note: e.to_string(),
                });
            }
        }
    }

    if let Ok(raw) = fs::read(eff.join("BillEffect.bin")) {
        rep.tables_total += 1;
        match parse_bill_effects(&raw) {
            Ok(v) => {
                rep.tables_ok += 1;
                rep.bill_effects_active = v.len();
                for r in &v {
                    valid_effect_ids.insert((b'B', r.id));
                    if let Some(tp) = tex_list.get(&(r.texture_id as usize)) {
                        if find_effect_texture(client_dir, tp).is_some() {
                            rep.bill_effects_tex_resolved += 1;
                        }
                    }
                }
                rep.tables.push(EffectTableAudit {
                    file: "BillEffect.bin".into(),
                    bytes: raw.len(),
                    total_slots: raw.len() / 352,
                    active_records: v.len(),
                    ok: true,
                    note: "352 B/rec".into(),
                });
            }
            Err(e) => {
                rep.tables_failed += 1;
                rep.tables.push(EffectTableAudit {
                    file: "BillEffect.bin".into(),
                    bytes: raw.len(),
                    total_slots: 0,
                    active_records: 0,
                    ok: false,
                    note: e.to_string(),
                });
            }
        }
    }

    if let Ok(raw) = fs::read(eff.join("PartEffect.bin")) {
        rep.tables_total += 1;
        match parse_part_effects(&raw) {
            Ok(v) => {
                rep.tables_ok += 1;
                rep.part_effects_active = v.len();
                for r in &v {
                    valid_effect_ids.insert((b'P', r.id));
                    if !r.tracks.is_empty() {
                        rep.part_effects_with_curves += 1;
                    }
                    if let Some(tp) = tex_list.get(&(r.texture_id as usize)) {
                        if find_effect_texture(client_dir, tp).is_some() {
                            rep.part_effects_tex_resolved += 1;
                        }
                    }
                }
                rep.tables.push(EffectTableAudit {
                    file: "PartEffect.bin".into(),
                    bytes: raw.len(),
                    total_slots: raw.len() / 6820,
                    active_records: v.len(),
                    ok: true,
                    note: "6820 B/rec".into(),
                });
            }
            Err(e) => {
                rep.tables_failed += 1;
                rep.tables.push(EffectTableAudit {
                    file: "PartEffect.bin".into(),
                    bytes: raw.len(),
                    total_slots: 0,
                    active_records: 0,
                    ok: false,
                    note: e.to_string(),
                });
            }
        }
    }

    let mut skill_ids = HashSet::new();
    // Decals, tails and containers are indexed later in the audit.
    let mut skill_links = Vec::new();
    if let Ok(raw) = fs::read(eff.join("SkillEffect.bin")) {
        rep.tables_total += 1;
        match parse_skill_effects(&raw) {
            Ok(v) => {
                rep.tables_ok += 1;
                rep.skill_effects_active = v.len();
                for r in &v {
                    skill_ids.insert(r.id);
                    for (tag, id) in r.effect_types.into_iter().zip(r.effect_ids) {
                        if id > 0 {
                            skill_links.push((tag, usize::from(id)));
                        }
                    }
                }
                rep.tables.push(EffectTableAudit {
                    file: "SkillEffect.bin".into(),
                    bytes: raw.len(),
                    total_slots: raw.len() / 88,
                    active_records: v.len(),
                    ok: true,
                    note: "88 B/rec".into(),
                });
            }
            Err(e) => {
                rep.tables_failed += 1;
                rep.tables.push(EffectTableAudit {
                    file: "SkillEffect.bin".into(),
                    bytes: raw.len(),
                    total_slots: 0,
                    active_records: 0,
                    ok: false,
                    note: e.to_string(),
                });
            }
        }
    }

    if let Ok(raw) = fs::read(eff.join("MobEffect.bin")) {
        rep.tables_total += 1;
        let mut table = EffectTableAudit {
            file: "MobEffect.bin".into(),
            bytes: raw.len(),
            total_slots: 0,
            active_records: 0,
            ok: false,
            note: String::new(),
        };
        match parse_mob_effects(&raw) {
            Ok(records) => {
                rep.tables_ok += 1;
                table.ok = true;
                table.total_slots = raw.len() / MOB_EFFECT_RECORD;
                table.active_records = records.len();
                table.note = format!("{MOB_EFFECT_RECORD} B/rec");
                for id in records.iter().flat_map(|r| r.visual_effect_ids) {
                    if id > 0 {
                        rep.mob_effect_links_total += 1;
                        if skill_ids.contains(&(id as usize)) {
                            rep.mob_effect_links_resolved += 1;
                        }
                    }
                }
            }
            Err(e) => {
                rep.tables_failed += 1;
                table.note = e.to_string();
            }
        }
        rep.tables.push(table);
    }

    // Audit remaining fixed-stride Effect/*.bin tables.
    for (fname, stride) in [
        ("DecalEffect.bin", DECAL_EFFECT_RECORD),
        ("TailEffect.bin", TAIL_EFFECT_RECORD),
        ("ObjEffect.bin", 48),
        ("SetitemEffect.bin", 84),
        ("SkinEffect.bin", SKIN_EFFECT_RECORD),
        ("Swing.bin", 24),
        ("WeaponEff.bin", 84),
        ("WeaponEff2.bin", 84),
        ("WeaponEff3.bin", 84),
    ] {
        if let Ok(raw) = fs::read(eff.join(fname)) {
            rep.tables_total += 1;
            match count_fixed_records(&raw, fname, stride) {
                Ok((tot, nz)) => {
                    let tag = match fname {
                        "DecalEffect.bin" => Some(b'D'),
                        "TailEffect.bin" => Some(b'T'),
                        "SkinEffect.bin" => Some(b'S'),
                        _ => None,
                    };
                    if let Some(tag) = tag {
                        let row_limit = if tag == b'S' {
                            SKIN_EFFECT_ROWS
                        } else {
                            usize::MAX
                        };
                        for (id, rec) in raw.chunks_exact(stride).take(row_limit).enumerate() {
                            if rec.iter().any(|&b| b != 0) {
                                valid_effect_ids.insert((tag, id));
                            }
                        }
                    }
                    rep.tables_ok += 1;
                    rep.tables.push(EffectTableAudit {
                        file: fname.into(),
                        bytes: raw.len(),
                        total_slots: tot,
                        active_records: nz,
                        ok: true,
                        note: format!("{stride} B/rec"),
                    });
                }
                Err(e) => {
                    rep.tables_failed += 1;
                    rep.tables.push(EffectTableAudit {
                        file: fname.into(),
                        bytes: raw.len(),
                        total_slots: 0,
                        active_records: 0,
                        ok: false,
                        note: e.to_string(),
                    });
                }
            }
        }
    }

    if let Ok(raw) = fs::read(eff.join("ContainEffect.bin")) {
        rep.tables_total += 1;
        let mut table = EffectTableAudit {
            file: "ContainEffect.bin".into(),
            bytes: raw.len(),
            total_slots: 0,
            active_records: 0,
            ok: false,
            note: String::new(),
        };
        match parse_contain_effects(&raw) {
            Ok(records) => {
                rep.tables_ok += 1;
                table.ok = true;
                table.total_slots = raw.len() / CONTAIN_EFFECT_RECORD;
                table.active_records = records.len();
                table.note = format!("{CONTAIN_EFFECT_RECORD} B/rec");
                valid_effect_ids.extend(records.iter().map(|r| (b'C', r.id)));
                for child in records.iter().flat_map(|r| &r.children) {
                    if child.effect_id == 0 {
                        continue;
                    }
                    rep.contain_effect_links_total += 1;
                    if !b"MBPDTS".contains(&child.effect_type) {
                        rep.contain_effect_links_unknown_type += 1;
                    } else if valid_effect_ids
                        .contains(&(child.effect_type, child.effect_id as usize))
                    {
                        rep.contain_effect_links_resolved += 1;
                    }
                }
            }
            Err(e) => {
                rep.tables_failed += 1;
                table.note = e.to_string();
            }
        }
        rep.tables.push(table);
    }

    rep.skill_effect_links_total = skill_links.len();
    for (tag, id) in skill_links {
        if !b"MBPDTCS".contains(&tag) {
            rep.skill_effect_links_unknown_type += 1;
        } else if valid_effect_ids.contains(&(tag, id)) {
            rep.skill_effect_links_resolved += 1;
        }
    }

    // Check JT30 (BC7) and JT3\0 (corrupt) files under Effect/
    for rel in [
        "Effect/S_DecalValhallaCircle.jit",
        "Effect/STextures/S_DecalValhallaCircle.jit",
        "Effect/STextures/S_AutoFishingBuff01.jit",
    ] {
        let p = aika_profile::asset_layout::resolve(client_dir, rel);
        if let Ok(raw) = fs::read(&p) {
            match decode_jit(&raw) {
                Ok(dec) if dec.header.dxgi_format == Some(98) => rep.jt30_bc7_decoded += 1,
                Err(aika_formats::jit::JitError::CorruptHeader(_)) => rep.jt3_null_corrupt += 1,
                _ => {}
            }
        }
    }

    rep
}

/// Builds a `.glb` + JSON export for one `MeshEffectRecord` (`.MS3` + optional effect texture).
pub fn export_mesh_effect(
    client_dir: &Path,
    profile: &VersionProfile,
    rec: &MeshEffectRecord,
    mesh_list: &HashMap<usize, String>,
    tex_list: &HashMap<usize, String>,
    obj_idx: &HashMap<String, PathBuf>,
    resolver: &TextureResolver,
) -> Result<(ExportedEffectJson, Option<Vec<u8>>), ConvertError> {
    let mesh_path = mesh_list.get(&(rec.mesh_id as usize)).cloned();
    let tex_path = tex_list.get(&(rec.texture_id as usize)).cloned();

    let kfs: Vec<ExportedEffectKeyframe> = rec
        .keyframes
        .iter()
        .take(
            (rec.keyframe_count as usize)
                .max(1)
                .min(rec.keyframes.len()),
        )
        .map(|kf| ExportedEffectKeyframe {
            time: kf.time,
            color_rgba: argb_u32_to_rgba_f32(kf.color_argb),
            channels: kf.channels.to_vec(),
        })
        .collect();
    let first_rgba = kfs
        .first()
        .map(|k| k.color_rgba)
        .unwrap_or([1.0, 1.0, 1.0, 1.0]);
    let json = ExportedEffectJson {
        kind: "mesh_effect".into(),
        id: rec.id,
        mesh_id: Some(rec.mesh_id),
        mesh_path: mesh_path.clone(),
        texture_id: Some(rec.texture_id),
        texture_path: tex_path.clone(),
        blend_mode: rec.use_direction,
        use_direction: Some(rec.use_direction),
        cull_distance: rec.cull_distance,
        keyframe_count: rec.keyframe_count,
        timing_ms: [rec.lifetime_ms, rec.cycle_ms, rec.texture_cycle_ms],
        keyframes: kfs,
        approximation_note: "Static mesh geometry with effect texture override and alpha classification; 14-channel keyframe curves and additive shader pass stored in JSON sidecar.".into(),
    };

    let glb_opt = mesh_path.as_ref().and_then(|mp| {
        let key = Path::new(mp)
            .file_stem()
            .map(|s| s.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        let ms3_p = obj_idx.get(&key)?;
        let raw = fs::read(ms3_p).ok()?;
        let ms3 = parse_ms3_with_profile(&raw, profile).ok()?;
        let (mut ir, _, _) = ms3_to_static_ir(&ms3, &format!("mesh_fx_{:04}", rec.id), resolver);

        // If the effect specifies an explicit texture override, decode and apply it.
        if let Some(tp_str) = &tex_path {
            if let Some(tp) = find_effect_texture(client_dir, tp_str) {
                if let Ok(traw) = fs::read(&tp) {
                    if let Ok(dec) = decode_jit(&traw) {
                        let cls = classify_texture_alpha(&dec.rgba);
                        let ti = ir.textures.len();
                        ir.textures.push(TextureIr {
                            name: tp
                                .file_stem()
                                .map(|s| s.to_string_lossy().into_owned())
                                .unwrap_or_else(|| format!("fx_tex_{}", rec.texture_id)),
                            width: dec.header.width,
                            height: dec.header.height,
                            rgba8: dec.rgba,
                        });
                        for mat in &mut ir.materials {
                            mat.base_color_texture = Some(ti);
                            mat.alpha_mode = cls.mode;
                            mat.double_sided = true;
                            if first_rgba[0] + first_rgba[1] + first_rgba[2] > 0.05 {
                                mat.base_color_factor =
                                    [first_rgba[0], first_rgba[1], first_rgba[2], 1.0];
                            }
                        }
                    }
                }
            }
        }
        write_static_mesh_glb(&ir).ok()
    });

    Ok((json, glb_opt))
}

/// Builds a billboard quad `.glb` + JSON sidecar for one `BillEffectRecord`.
pub fn export_bill_effect(
    client_dir: &Path,
    rec: &BillEffectRecord,
    tex_list: &HashMap<usize, String>,
) -> Result<(ExportedEffectJson, Option<Vec<u8>>), ConvertError> {
    let tex_path = tex_list.get(&(rec.texture_id as usize)).cloned();
    let kfs: Vec<ExportedEffectKeyframe> = rec
        .keyframes
        .iter()
        .take(
            (rec.keyframe_count as usize)
                .max(1)
                .min(rec.keyframes.len()),
        )
        .map(|kf| ExportedEffectKeyframe {
            time: kf.time,
            color_rgba: argb_u32_to_rgba_f32(kf.color_argb),
            channels: kf.channels.to_vec(),
        })
        .collect();
    let first_rgba = kfs
        .first()
        .map(|k| k.color_rgba)
        .unwrap_or([1.0, 1.0, 1.0, 1.0]);
    let json = ExportedEffectJson {
        kind: "billboard_effect".into(),
        id: rec.id,
        mesh_id: None,
        mesh_path: None,
        texture_id: Some(rec.texture_id),
        texture_path: tex_path.clone(),
        blend_mode: rec.blend_mode,
        use_direction: None,
        cull_distance: rec.cull_distance,
        keyframe_count: rec.keyframe_count,
        timing_ms: [rec.lifetime_ms, rec.cycle_ms, rec.texture_cycle_ms],
        keyframes: kfs,
        approximation_note: "Camera-facing billboard approximated as a double-sided textured quad in glTF 2.0; 9-channel keyframe curves and additive/billboard facing behavior stored in JSON sidecar.".into(),
    };

    let glb_opt = tex_path.as_ref().and_then(|tp_str| {
        let tp = find_effect_texture(client_dir, tp_str)?;
        let traw = fs::read(&tp).ok()?;
        let dec = decode_jit(&traw).ok()?;
        let cls = classify_texture_alpha(&dec.rgba);
        let (sx, sy) = rec
            .keyframes
            .first()
            .map(|kf| {
                (
                    kf.channels[3].abs().clamp(0.5, 5.0),
                    kf.channels[4].abs().clamp(0.5, 5.0),
                )
            })
            .unwrap_or((1.0, 1.0));
        let hw = sx * 0.5;
        let hh = sy * 0.5;
        let ir = StaticMeshIr {
            name: format!("bill_fx_{:04}", rec.id),
            primitives: vec![MeshPrimitiveIr {
                positions: vec![
                    [-hw, 0.0, 0.0],
                    [hw, 0.0, 0.0],
                    [hw, sy, 0.0],
                    [-hw, sy, 0.0],
                ],
                normals: vec![[0.0, 0.0, 1.0]; 4],
                uvs: vec![[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
                uvs1: None,
                colors_rgba8: None,
                indices: vec![0, 1, 2, 0, 2, 3],
                material_index: 0,
            }],
            materials: vec![MaterialIr {
                name: format!("bill_fx_{:04}_mat", rec.id),
                base_color_factor: if first_rgba[0] + first_rgba[1] + first_rgba[2] > 0.05 {
                    [first_rgba[0], first_rgba[1], first_rgba[2], 1.0]
                } else {
                    [1.0, 1.0, 1.0, 1.0]
                },
                base_color_texture: Some(0),
                double_sided: true,
                alpha_mode: if matches!(cls.mode, AlphaModeIr::Opaque) {
                    AlphaModeIr::Blend
                } else {
                    cls.mode
                },
                unresolved_texture: None,
            }],
            textures: vec![TextureIr {
                name: tp
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| format!("bill_tex_{}", rec.texture_id)),
                width: dec.header.width,
                height: dec.header.height,
                rgba8: dec.rgba,
            }],
        };
        let _ = hh;
        write_static_mesh_glb(&ir).ok()
    });

    Ok((json, glb_opt))
}

fn load_effect_mesh_map(client_dir: &Path) -> HashMap<usize, String> {
    let mut map: HashMap<usize, String> =
        fs::read(aika_profile::asset_layout::dir(client_dir, "Effect").join("EffectMeshList.bin"))
            .ok()
            .and_then(|r| parse_effect_mesh_list(&r).ok())
            .unwrap_or_default()
            .into_iter()
            .map(|e| (e.id, e.path))
            .collect();
    if let Ok(raw) =
        fs::read(aika_profile::asset_layout::dir(client_dir, "Objects").join("MeshList.bin"))
    {
        if let Ok(tbl) = aika_formats::table::parse_mesh_list(&raw, "MeshList") {
            for e in tbl.records {
                map.entry(e.id).or_insert(e.path);
            }
        }
    }
    map
}

#[derive(Serialize)]
struct CompatibleMeshEffect {
    #[serde(flatten)]
    record: MeshEffectRecord,
    blend_mode: u32,
}

fn parse_compatible_mesh_effects(data: &[u8]) -> Result<Vec<CompatibleMeshEffect>, EffectError> {
    Ok(parse_mesh_effects(data)?
        .into_iter()
        .map(|record| CompatibleMeshEffect {
            blend_mode: record.use_direction,
            record,
        })
        .collect())
}

fn export_effect_table<T: Serialize>(
    eff: &Path,
    out_dir: &Path,
    manifest: &mut NameRegistry,
    source_name: &str,
    output_name: &str,
    parse: fn(&[u8]) -> Result<Vec<T>, EffectError>,
) -> Result<(), ConvertError> {
    let path = eff.join(source_name);
    let raw = match fs::read(&path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(source) => return Err(ConvertError::Io { path, source }),
    };
    let records = parse(&raw).map_err(|e| ConvertError::InvalidArgument(e.to_string()))?;
    let json = serde_json::to_vec_pretty(&records).map_err(|e| {
        ConvertError::InvalidArgument(format!("{source_name} serialization failed: {e}"))
    })?;
    let name = manifest.register_path_as(source_name, output_name, None, "effect");
    let path = out_dir.join(name);
    fs::write(&path, json).map_err(|source| ConvertError::Io { path, source })
}

/// Exports up to `limit` resolved mesh & billboard effects (JSON + `.glb`) into `out_dir`.
pub fn export_effect_samples(
    client_dir: &Path,
    profile: &VersionProfile,
    out_dir: &Path,
    limit: usize,
) -> Result<Vec<ExportedEffectJson>, ConvertError> {
    fs::create_dir_all(out_dir).map_err(|source| ConvertError::Io {
        path: out_dir.to_path_buf(),
        source,
    })?;
    let eff = aika_profile::asset_layout::dir(client_dir, "Effect");
    let obj_idx = build_objects_index_public(client_dir);
    let resolver = TextureResolver::from_client_dir(client_dir);

    let mesh_list: HashMap<usize, String> = load_effect_mesh_map(client_dir);
    let tex_list: HashMap<usize, String> = fs::read(eff.join("EffectTextureList.bin"))
        .ok()
        .and_then(|r| parse_effect_texture_list(&r, "EffectTextureList.bin").ok())
        .unwrap_or_default()
        .into_iter()
        .map(|e| (e.id, e.path))
        .collect();

    let mut exported = Vec::new();
    let mut manifest = NameRegistry::new();
    let mesh_limit = (limit * 2) / 3;
    if let Ok(raw) = fs::read(eff.join("MeshEffects.bin")) {
        if let Ok(recs) = parse_mesh_effects(&raw) {
            for r in recs {
                if exported.len() >= mesh_limit {
                    break;
                }
                let (j, glb_opt) = export_mesh_effect(
                    client_dir, profile, &r, &mesh_list, &tex_list, &obj_idx, &resolver,
                )?;
                if let Some(glb) = glb_opt {
                    let stem = format!("mesh_fx_{:04}", r.id);
                    manifest.register_path(
                        &format!("mesh_fx_{:04}.glb", r.id),
                        Some("glb"),
                        "effect",
                    );
                    fs::write(out_dir.join(format!("{stem}.glb")), glb).map_err(|source| {
                        ConvertError::Io {
                            path: out_dir.join(format!("{stem}.glb")),
                            source,
                        }
                    })?;
                    let jt = serde_json::to_string_pretty(&j).unwrap_or_default();
                    fs::write(out_dir.join(format!("{stem}.json")), jt).map_err(|source| {
                        ConvertError::Io {
                            path: out_dir.join(format!("{stem}.json")),
                            source,
                        }
                    })?;
                    exported.push(j);
                }
            }
        }
    }

    if let Ok(raw) = fs::read(eff.join("BillEffect.bin")) {
        if let Ok(recs) = parse_bill_effects(&raw) {
            for r in recs {
                if exported.len() >= limit {
                    break;
                }
                let (j, glb_opt) = export_bill_effect(client_dir, &r, &tex_list)?;
                if let Some(glb) = glb_opt {
                    let stem = format!("bill_fx_{:04}", r.id);
                    manifest.register_path(
                        &format!("bill_fx_{:04}.glb", r.id),
                        Some("glb"),
                        "effect",
                    );
                    fs::write(out_dir.join(format!("{stem}.glb")), glb).map_err(|source| {
                        ConvertError::Io {
                            path: out_dir.join(format!("{stem}.glb")),
                            source,
                        }
                    })?;
                    let jt = serde_json::to_string_pretty(&j).unwrap_or_default();
                    fs::write(out_dir.join(format!("{stem}.json")), jt).map_err(|source| {
                        ConvertError::Io {
                            path: out_dir.join(format!("{stem}.json")),
                            source,
                        }
                    })?;
                    exported.push(j);
                }
            }
        }
    }

    export_effect_table(
        &eff,
        out_dir,
        &mut manifest,
        "ContainEffect.bin",
        "contain_effects.json",
        parse_contain_effects,
    )?;
    export_effect_table(
        &eff,
        out_dir,
        &mut manifest,
        "MobEffect.bin",
        "mob_effects.json",
        parse_mob_effects,
    )?;
    export_effect_table(
        &eff,
        out_dir,
        &mut manifest,
        "MeshEffects.bin",
        "mesh_effects.json",
        parse_compatible_mesh_effects,
    )?;
    export_effect_table(
        &eff,
        out_dir,
        &mut manifest,
        "BillEffect.bin",
        "bill_effects.json",
        parse_bill_effects,
    )?;
    export_effect_table(
        &eff,
        out_dir,
        &mut manifest,
        "DecalEffect.bin",
        "decal_effects.json",
        parse_decal_effects,
    )?;
    export_effect_table(
        &eff,
        out_dir,
        &mut manifest,
        "TailEffect.bin",
        "tail_effects.json",
        parse_tail_effects,
    )?;
    export_effect_table(
        &eff,
        out_dir,
        &mut manifest,
        "PartEffect.bin",
        "part_effects.json",
        parse_part_effects,
    )?;
    export_effect_table(
        &eff,
        out_dir,
        &mut manifest,
        "SkillEffect.bin",
        "skill_effects.json",
        parse_skill_effects,
    )?;

    if !manifest.entries().is_empty() {
        write_manifest_json(&manifest, out_dir)?;
    }

    Ok(exported)
}
