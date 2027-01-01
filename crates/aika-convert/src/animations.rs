//! Animation (`.an2` v2 & v3, `Ani/An2Chunk.bin`, `Ani/AniTable.bin`) conversion,
//! LBS frame evaluation, rest-pose & motion-sanity checks, and full-client audit.
//!
//! Coordinate & Rotation Convention (`[CONFIRMED]`):
//! - `.an2` stores local-to-parent bone keyframes in D3D9 LH space:
//!   - v2: `translation[3]`, `rotation_xyzw[4]`
//!   - v3: `scale[3]`, `translation[3]`, `rotation_xyzw[4]`
//! - Converting to glTF 2.0 RH (`S = diag(1, 1, -1)`):
//!   - `translation_gltf = [tx, ty, -tz]`
//!   - `rotation_gltf = normalize([-qx, -qy, qz, qw])` (with hemisphere sign continuity)
//!   - `scale_gltf = [sx, sy, sz]` (unchanged)

use crate::character::{
    compose_trs, mat4_mul, mat4_transform_point, mat4_transform_vec, measure_edge_stretch_ratio,
    MAT4_IDENTITY,
};
use crate::ConvertError;
use aika_formats::an2::{
    parse_an2_chunk_summary, parse_an2_with_profile, An2ChunkSummary, An2File, AN2_DEFAULT_FPS,
};
use aika_formats::table::parse_ani_table;
use aika_ir::{
    AnimationClipIr, AnimationEventIr, AnimationTrailWindowIr, BoneChannelIr, MeshPrimitiveIr,
    SkinnedCharacterIr, StaticMeshIr,
};
use aika_profile::VersionProfile;
use serde::Serialize;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

/// Resolves the playback FPS for a skeleton.
///
/// The legacy numeric `BoneAniList + 0x4AC` heuristic was removed: in the five
/// inspected client builds that field is a zero/nonzero action-timing flag,
/// not a numeric `ms_per_subframe` value. Returns `explicit_fps` when supplied,
/// otherwise [`AN2_DEFAULT_FPS`] (`30.0`).
pub fn resolve_skeleton_fps(
    _client_dir: &Path,
    _profile: &VersionProfile,
    _skeleton_name: &str,
    explicit_fps: Option<f32>,
) -> f32 {
    explicit_fps.unwrap_or(AN2_DEFAULT_FPS)
}

/// Converts a D3D9 LH quaternion `[qx, qy, qz, qw]` into glTF RH `[-qx, -qy, qz, qw]`.
pub fn d3d9_quat_to_gltf(q: [f32; 4]) -> [f32; 4] {
    let mut r = [-q[0], -q[1], q[2], q[3]];
    let len = (r[0] * r[0] + r[1] * r[1] + r[2] * r[2] + r[3] * r[3]).sqrt();
    if len > 1e-6 {
        for c in &mut r {
            *c /= len;
        }
        r
    } else {
        [0.0, 0.0, 0.0, 1.0]
    }
}

/// Maps standard `<SKEL4><STANCE2><ACTION2>` stems to human-readable glTF clip names.
pub fn infer_clip_name(stem: &str) -> String {
    let upper = stem.to_ascii_uppercase();
    if upper.len() >= 8 {
        let stance = &upper[4..6];
        let action = &upper[6..8];
        let label = match action {
            "01" => Some("idle"),
            "02" => Some("idle_fidget"),
            "03" => Some("combat_idle"),
            "04" => Some("walk"),
            "05" => Some("run"),
            "06" => Some("attack_1"),
            "07" => Some("attack_2"),
            "08" => Some("attack_3"),
            "09" => Some("attack_4"),
            "10" => Some("skill_1"),
            "11" => Some("skill_2"),
            "12" => Some("skill_3"),
            "13" => Some("skill_4"),
            "14" => Some("cast_start"),
            "15" => Some("cast_loop"),
            "16" => Some("cast_end"),
            "24" => Some("jump"),
            "26" => Some("block"),
            "27" => Some("hit"),
            "30" => Some("knockdown"),
            "31" => Some("death"),
            "32" => Some("dead"),
            "33" => Some("getup"),
            "35" => Some("stun"),
            _ => None,
        };
        if let Some(cat) = label {
            return aika_formats::naming::to_snake_case(&format!("{cat}_{stance}_{upper}"));
        }
    }
    aika_formats::naming::to_snake_case(&upper)
}

/// Converts a parsed [`An2File`] into a right-handed glTF [`AnimationClipIr`] at `AN2_DEFAULT_FPS`.
pub fn an2_to_clip_ir(
    an2: &An2File,
    clip_name: &str,
    source_stem: &str,
    skeleton_bone_limit: usize,
) -> AnimationClipIr {
    an2_to_clip_ir_with_fps(
        an2,
        clip_name,
        source_stem,
        skeleton_bone_limit,
        AN2_DEFAULT_FPS,
    )
}

/// Converts a parsed [`An2File`] into a right-handed glTF [`AnimationClipIr`] at a custom `fps`.
pub fn an2_to_clip_ir_with_fps(
    an2: &An2File,
    clip_name: &str,
    source_stem: &str,
    skeleton_bone_limit: usize,
    fps: f32,
) -> AnimationClipIr {
    let nframes = an2.header.num_frames as usize;
    let anim_bones = (an2.header.animated_bone_count as usize).min(skeleton_bone_limit);
    let has_scale = an2.header.version == 3;
    let fps = if fps.is_finite() && fps > 0.0 {
        fps
    } else {
        AN2_DEFAULT_FPS
    };

    let timestamps: Vec<f32> = (0..nframes).map(|f| f as f32 / fps).collect();
    let mut channels = Vec::with_capacity(anim_bones);

    for b in 0..anim_bones {
        let mut translations = Vec::with_capacity(nframes);
        let mut rotations_xyzw = Vec::with_capacity(nframes);
        let mut scales = has_scale.then(|| Vec::with_capacity(nframes));
        let mut prev_q: Option<[f32; 4]> = None;

        for f in 0..nframes {
            if let Some(k) = an2.key(f, b) {
                translations.push([k.translation[0], k.translation[1], -k.translation[2]]);
                let mut q = d3d9_quat_to_gltf(k.rotation_xyzw);
                // Enforce quaternion hemisphere continuity for smooth glTF LINEAR interpolation.
                if let Some(pq) = prev_q {
                    let dot = pq[0] * q[0] + pq[1] * q[1] + pq[2] * q[2] + pq[3] * q[3];
                    if dot < 0.0 {
                        q = [-q[0], -q[1], -q[2], -q[3]];
                    }
                }
                prev_q = Some(q);
                rotations_xyzw.push(q);
                if let Some(ref mut sc) = scales {
                    sc.push(k.scale);
                }
            }
        }

        channels.push(BoneChannelIr {
            bone_index: b,
            translations,
            rotations_xyzw,
            scales,
        });
    }

    let events = an2
        .header
        .events
        .iter()
        .map(|ev| AnimationEventIr {
            frame: ev.frame,
            time_sec: ev.frame as f32 / fps,
            flags: ev.flags,
        })
        .collect();

    let trail_windows = an2
        .header
        .trail_windows
        .iter()
        .map(|tw| AnimationTrailWindowIr {
            slot: tw.slot,
            trail0_start: tw.trail0_start,
            trail1_start: tw.trail1_start,
            trail0_end: tw.trail0_end,
            trail1_end: tw.trail1_end,
        })
        .collect();

    AnimationClipIr {
        name: clip_name.to_string(),
        source_stem: source_stem.to_string(),
        source_version: an2.header.version,
        fps,
        timestamps,
        channels,
        events,
        trail_windows,
    }
}

/// Finds loose `.an2` clips belonging to `skel_prefix` (e.g. `CH01`, `MT01`) in `<client>/Ani/`.
pub fn find_skeleton_an2_files(
    client_dir: &Path,
    skel_prefix: &str,
    clip_filter: Option<&[String]>,
    include_all: bool,
) -> Result<Vec<PathBuf>, ConvertError> {
    let ani_dir = aika_profile::asset_layout::dir(client_dir, "Ani");
    let prefix_up = skel_prefix.to_ascii_uppercase();
    let mut paths: Vec<PathBuf> = fs::read_dir(&ani_dir)
        .map_err(|source| ConvertError::Io {
            path: ani_dir.clone(),
            source,
        })?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .is_some_and(|e| e.to_string_lossy().eq_ignore_ascii_case("an2"))
                && p.file_stem().is_some_and(|s| {
                    s.to_string_lossy()
                        .to_ascii_uppercase()
                        .starts_with(&prefix_up)
                })
        })
        .collect();
    paths.sort();

    if let Some(filters) = clip_filter {
        if !filters.is_empty() {
            let wanted: Vec<String> = filters.iter().map(|s| s.to_ascii_uppercase()).collect();
            paths.retain(|p| {
                let stem = p
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_ascii_uppercase())
                    .unwrap_or_default();
                let named = infer_clip_name(&stem).to_ascii_uppercase();
                wanted
                    .iter()
                    .any(|w| stem == *w || stem.contains(w) || named.contains(w))
            });
            return Ok(paths);
        }
    }

    if !include_all && paths.len() > 13 {
        // Group by weapon-set (2 digits before 2-digit action code) and pick the single best set
        let action_codes = [
            "01", "03", "04", "05", "06", "07", "08", "10", "11", "27", "30", "31", "32",
        ];
        let mut by_set: std::collections::BTreeMap<String, Vec<PathBuf>> =
            std::collections::BTreeMap::new();
        for p in &paths {
            let stem = p
                .file_stem()
                .map(|s| s.to_string_lossy().to_ascii_uppercase())
                .unwrap_or_default();
            let set_id = if stem.len() >= 4 {
                stem[..stem.len() - 2].to_string()
            } else {
                stem.clone()
            };
            by_set.entry(set_id).or_default().push(p.clone());
        }
        let mut best_chosen: Vec<PathBuf> = Vec::new();
        for (_set_id, set_paths) in by_set {
            let mut chosen = Vec::new();
            for code in action_codes {
                if let Some(p) = set_paths.iter().find(|p| {
                    p.file_stem()
                        .is_some_and(|s| s.to_string_lossy().to_ascii_uppercase().ends_with(code))
                }) {
                    chosen.push(p.clone());
                }
            }
            if chosen.len() > best_chosen.len() {
                best_chosen = chosen;
            }
        }
        if !best_chosen.is_empty() {
            return Ok(best_chosen);
        }
        paths.truncate(6);
        return Ok(paths);
    }

    Ok(paths)
}

/// Loads and converts `.an2` clips for a character into [`AnimationClipIr`]s at `AN2_DEFAULT_FPS`.
pub fn load_animations_for_character(
    client_dir: &Path,
    skel_prefix: &str,
    profile: &VersionProfile,
    bone_count: usize,
    clip_filter: Option<&[String]>,
    include_all: bool,
) -> Result<Vec<AnimationClipIr>, ConvertError> {
    load_animations_for_character_with_fps(
        client_dir,
        skel_prefix,
        profile,
        bone_count,
        clip_filter,
        include_all,
        AN2_DEFAULT_FPS,
    )
}

/// Loads and converts `.an2` clips for a character into [`AnimationClipIr`]s at a custom `fps`.
pub fn load_animations_for_character_with_fps(
    client_dir: &Path,
    skel_prefix: &str,
    profile: &VersionProfile,
    bone_count: usize,
    clip_filter: Option<&[String]>,
    include_all: bool,
    fps: f32,
) -> Result<Vec<AnimationClipIr>, ConvertError> {
    let paths = find_skeleton_an2_files(client_dir, skel_prefix, clip_filter, include_all)?;
    let mut clips = Vec::with_capacity(paths.len());
    for p in paths {
        let raw = fs::read(&p).map_err(|source| ConvertError::Io {
            path: p.clone(),
            source,
        })?;
        let an2 = parse_an2_with_profile(&raw, profile).map_err(|source| ConvertError::An2 {
            path: p.clone(),
            source,
        })?;
        let stem = p
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "clip".into());
        let name = infer_clip_name(&stem);
        clips.push(an2_to_clip_ir_with_fps(&an2, &name, &stem, bone_count, fps));
    }
    Ok(clips)
}

fn normalize3(v: [f32; 3]) -> [f32; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len > 1e-8 {
        [v[0] / len, v[1] / len, v[2] / len]
    } else {
        [0.0, 1.0, 0.0]
    }
}

fn topo_order(ch: &SkinnedCharacterIr) -> Vec<usize> {
    let n = ch.bones.len();
    let mut visited = vec![false; n];
    let mut order = Vec::with_capacity(n);
    fn visit(i: usize, ch: &SkinnedCharacterIr, visited: &mut [bool], order: &mut Vec<usize>) {
        if visited[i] {
            return;
        }
        if let Some(p) = ch.bones[i].parent_index {
            if !visited[p] {
                visit(p, ch, visited, order);
            }
        }
        visited[i] = true;
        order.push(i);
    }
    for i in 0..n {
        visit(i, ch, &mut visited, &mut order);
    }
    order
}

/// Evaluates `ch` at a specific `frame` of `clip` using linear blend skinning (LBS).
pub fn evaluate_animation_frame(
    ch: &SkinnedCharacterIr,
    clip: &AnimationClipIr,
    frame: usize,
) -> StaticMeshIr {
    let n = ch.bones.len();
    let order = topo_order(ch);
    let f = frame.min(clip.timestamps.len().saturating_sub(1));

    let mut ch_by_bone: Vec<Option<&BoneChannelIr>> = vec![None; n];
    for c in &clip.channels {
        if c.bone_index < n {
            ch_by_bone[c.bone_index] = Some(c);
        }
    }

    let mut globals = vec![MAT4_IDENTITY; n];
    for &i in &order {
        let b = &ch.bones[i];
        let (t, r, s) = if let Some(track) = ch_by_bone[i] {
            let tr = track
                .translations
                .get(f)
                .copied()
                .unwrap_or(b.local_translation);
            let rot = track
                .rotations_xyzw
                .get(f)
                .copied()
                .unwrap_or(b.local_rotation_xyzw);
            let sc = track
                .scales
                .as_ref()
                .and_then(|v| v.get(f).copied())
                .unwrap_or(b.local_scale);
            (tr, rot, sc)
        } else {
            (b.local_translation, b.local_rotation_xyzw, b.local_scale)
        };
        let local = compose_trs(t, r, s);
        globals[i] = if let Some(p) = b.parent_index {
            mat4_mul(&globals[p], &local)
        } else {
            local
        };
    }

    let base_skin_mats: Vec<[f32; 16]> = (0..n)
        .map(|i| mat4_mul(&globals[i], &ch.bones[i].inverse_bind_matrix))
        .collect();

    let mut primitives = Vec::with_capacity(ch.primitives.len());
    for prim in &ch.primitives {
        let part_skin_mats: Option<Vec<[f32; 16]>> = prim
            .inverse_bind_matrices
            .as_ref()
            .map(|ibms| (0..n).map(|i| mat4_mul(&globals[i], &ibms[i])).collect());
        let skin_mats = part_skin_mats.as_deref().unwrap_or(&base_skin_mats);
        let vcount = prim.positions.len();
        let mut positions = Vec::with_capacity(vcount);
        let mut normals = Vec::with_capacity(vcount);
        for i in 0..vcount {
            let p = prim.positions[i];
            let nrm = prim.normals[i];
            let j = prim.joints[i];
            let w = prim.weights[i];
            let mut op = [0.0f32; 3];
            let mut on = [0.0f32; 3];
            for k in 0..4 {
                if w[k] > 0.0 {
                    let sm = &skin_mats[j[k] as usize];
                    let tp = mat4_transform_point(sm, p);
                    let tn = mat4_transform_vec(sm, nrm);
                    for c in 0..3 {
                        op[c] += w[k] * tp[c];
                        on[c] += w[k] * tn[c];
                    }
                }
            }
            positions.push(op);
            normals.push(normalize3(on));
        }
        primitives.push(MeshPrimitiveIr {
            positions,
            normals,
            uvs: prim.uvs.clone(),
            uvs1: None,
            colors_rgba8: None,
            indices: prim.indices.clone(),
            material_index: prim.material_index,
        });
    }

    StaticMeshIr {
        name: format!("{}_{}_f{}", ch.name, clip.name, f),
        primitives,
        materials: ch.materials.clone(),
        textures: ch.textures.clone(),
    }
}

/// Locks root-bone translation (`X`/`Y`/`Z`) to frame 0 across all frames so clips play
/// in-place while preserving frame-0 standing height.
///
/// Targets root bones (`parent_index == None`) and direct children of bone 0 (`Bip01` root).
pub fn lock_root_clip(clip: &mut AnimationClipIr, bones: &[aika_ir::BoneIr]) {
    for ch in &mut clip.channels {
        let is_root = bones
            .get(ch.bone_index)
            .is_some_and(|b| b.parent_index.is_none() || b.parent_index == Some(0));
        if is_root {
            if let Some(&t0) = ch.translations.first() {
                ch.translations.fill(t0);
            }
        }
    }
}

/// Applies [`lock_root_clip`] to every clip in `clips`.
pub fn lock_root_clips(clips: &mut [AnimationClipIr], bones: &[aika_ir::BoneIr]) {
    for clip in clips {
        lock_root_clip(clip, bones);
    }
}

/// Computes the mesh bounding-box diagonal length.
pub fn mesh_bbox_diagonal(mesh: &StaticMeshIr) -> f32 {
    let mut min_p = [f32::INFINITY; 3];
    let mut max_p = [f32::NEG_INFINITY; 3];
    let mut any = false;
    for prim in &mesh.primitives {
        for p in &prim.positions {
            any = true;
            for c in 0..3 {
                min_p[c] = min_p[c].min(p[c]);
                max_p[c] = max_p[c].max(p[c]);
            }
        }
    }
    if !any {
        return 0.0;
    }
    ((max_p[0] - min_p[0]).powi(2) + (max_p[1] - min_p[1]).powi(2) + (max_p[2] - min_p[2]).powi(2))
        .sqrt()
}

/// Measures max edge elongation (`l1 / l0`) ignoring edges shorter than `min_rest_len`.
pub fn measure_filtered_edge_elongation(
    rest: &StaticMeshIr,
    posed: &StaticMeshIr,
    min_rest_len: f32,
) -> f32 {
    let mut max_ratio = 1.0f32;
    let edge_len = |a: [f32; 3], b: [f32; 3]| -> f32 {
        ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
    };
    for (rp, pp) in rest.primitives.iter().zip(posed.primitives.iter()) {
        for tri in rp.indices.as_chunks::<3>().0 {
            let [i0, i1, i2] = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
            for (a, b) in [(i0, i1), (i1, i2), (i2, i0)] {
                let l0 = edge_len(rp.positions[a], rp.positions[b]);
                if l0 < min_rest_len {
                    continue;
                }
                let l1 = edge_len(pp.positions[a], pp.positions[b]);
                let ratio = l1 / l0;
                if ratio > max_ratio {
                    max_ratio = ratio;
                }
            }
        }
    }
    max_ratio
}

/// Motion sanity summary for one animated clip.
#[derive(Debug, Clone, Serialize)]
pub struct ClipMotionSanity {
    /// Name of the evaluated character.
    pub character: String,
    /// Name of the evaluated animation clip.
    pub clip_name: String,
    /// Number of animation frames.
    pub frames: usize,
    /// Mean vertex deviation between the bind pose and frame zero.
    pub rest_pose_mean_dev: f32,
    /// Maximum vertex deviation between the bind pose and frame zero.
    pub rest_pose_max_dev: f32,
    /// Maximum measured edge stretch ratio over sampled frames.
    pub max_stretch_ratio: f32,
    /// Maximum filtered edge elongation over sampled frames.
    pub max_stretch_filtered: f32,
    /// Maximum root-channel displacement from the first frame.
    pub max_root_displacement: f32,
    /// Maximum vertex displacement between sampled frames.
    pub max_frame_jump: f32,
}

/// Evaluates rest-pose consistency (frame 0 vs bind pose) and per-frame motion sanity.
pub fn evaluate_clip_motion_sanity(
    ch: &SkinnedCharacterIr,
    clip: &AnimationClipIr,
) -> ClipMotionSanity {
    let rest = crate::character::evaluate_skinned_pose(ch, &[]);
    let min_edge_len = (0.01 * mesh_bbox_diagonal(&rest)).max(1e-4);
    let nframes = clip.timestamps.len();
    let f0 = evaluate_animation_frame(ch, clip, 0);

    // Frame 0 deviation vs bind pose
    let mut max_dev = 0.0f32;
    let mut sum_dev = 0.0f64;
    let mut nverts = 0usize;
    for (rp, fp) in rest.primitives.iter().zip(f0.primitives.iter()) {
        for (a, b) in rp.positions.iter().zip(fp.positions.iter()) {
            let d = ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt();
            if d > max_dev {
                max_dev = d;
            }
            sum_dev += d as f64;
            nverts += 1;
        }
    }
    let mean_dev = if nverts > 0 {
        (sum_dev / nverts as f64) as f32
    } else {
        0.0
    };

    // Root displacement across frames (bone 0 or bone 1)
    let root_ch = clip
        .channels
        .iter()
        .find(|c| c.bone_index == 1)
        .or_else(|| clip.channels.first());
    let mut max_root_disp = 0.0f32;
    if let Some(rc) = root_ch {
        if let Some(&t0) = rc.translations.first() {
            for &t in &rc.translations {
                let d = ((t[0] - t0[0]).powi(2) + (t[1] - t0[1]).powi(2) + (t[2] - t0[2]).powi(2))
                    .sqrt();
                if d > max_root_disp {
                    max_root_disp = d;
                }
            }
        }
    }

    // Per-frame stretch ratio & frame-to-frame discontinuity
    let mut max_stretch = 1.0f32;
    let mut max_stretch_filtered = measure_filtered_edge_elongation(&rest, &f0, min_edge_len);
    let mut max_jump = 0.0f32;
    let step = (nframes / 12).max(1);
    let mut prev_mesh = f0;
    let mut f = step;
    while f < nframes {
        let cur = evaluate_animation_frame(ch, clip, f);
        let st = measure_edge_stretch_ratio(&rest, &cur);
        if st > max_stretch {
            max_stretch = st;
        }
        let st_flt = measure_filtered_edge_elongation(&rest, &cur, min_edge_len);
        if st_flt > max_stretch_filtered {
            max_stretch_filtered = st_flt;
        }
        for (pp, cp) in prev_mesh.primitives.iter().zip(cur.primitives.iter()) {
            for (a, b) in pp.positions.iter().zip(cp.positions.iter()) {
                let d =
                    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt();
                if d > max_jump {
                    max_jump = d;
                }
            }
        }
        prev_mesh = cur;
        f += step;
    }

    ClipMotionSanity {
        character: ch.name.clone(),
        clip_name: clip.name.clone(),
        frames: nframes,
        rest_pose_mean_dev: mean_dev,
        rest_pose_max_dev: max_dev,
        max_stretch_ratio: max_stretch,
        max_stretch_filtered,
        max_root_displacement: max_root_disp,
        max_frame_jump: max_jump,
    }
}

/// Full-client structural audit of `.an2`, `An2Chunk.bin`, and `AniTable.bin`.
#[derive(Debug, Default, Clone, Serialize)]
pub struct ClientAn2AuditReport {
    /// Number of loose animation files examined.
    pub loose_total: usize,
    /// Number of loose animation files parsed successfully.
    pub loose_ok: usize,
    /// Number of loose animation files that failed parsing.
    pub loose_failed: usize,
    /// Counts of parsed loose animations by version.
    pub loose_by_version: BTreeMap<u32, usize>,
    /// Number of parsed loose animations with events.
    pub loose_with_events: usize,
    /// Number of normalized quaternions in loose animations.
    pub loose_normalized_quats: usize,
    /// Parsed chunk summary, when available.
    pub chunk_summary: Option<An2ChunkSummary>,
    /// Chunk parsing error, when encountered.
    pub chunk_error: Option<String>,
    /// Number of animation table records examined.
    pub anitable_total_records: usize,
    /// Number of zero placeholder slots in the animation table.
    pub anitable_zero_placeholders: usize,
    /// Number of distinct nonzero animation references.
    pub anitable_unique_non_zero: usize,
    /// Number of unique animation references resolved to loose files.
    pub anitable_resolved_loose: usize,
    /// Number of distinct animation names that did not resolve to loose files.
    pub anitable_unresolved_matrix_slots: usize,
    /// Descriptions of audit failures.
    pub failures: Vec<String>,
}

/// Audits 100% of `.an2` files, `Ani/An2Chunk.bin`, and `Ani/AniTable.bin` in `client_dir`.
pub fn audit_client_an2(client_dir: &Path, profile: &VersionProfile) -> ClientAn2AuditReport {
    let mut rep = ClientAn2AuditReport::default();
    let ani_dir = aika_profile::asset_layout::dir(client_dir, "Ani");
    let mut loose_stems = HashSet::new();

    if let Ok(entries) = fs::read_dir(&ani_dir) {
        let mut files: Vec<PathBuf> = entries
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| {
                p.extension()
                    .is_some_and(|e| e.to_string_lossy().eq_ignore_ascii_case("an2"))
            })
            .collect();
        files.sort();

        for p in files {
            rep.loose_total += 1;
            if let Some(st) = p.file_stem() {
                loose_stems.insert(st.to_string_lossy().to_ascii_uppercase());
            }
            match fs::read(&p)
                .map_err(|e| e.to_string())
                .and_then(|raw| parse_an2_with_profile(&raw, profile).map_err(|e| e.to_string()))
            {
                Ok(an2) => {
                    rep.loose_ok += 1;
                    *rep.loose_by_version.entry(an2.header.version).or_insert(0) += 1;
                    if an2.header.event_count > 0 {
                        rep.loose_with_events += 1;
                    }
                    rep.loose_normalized_quats += an2.normalized_quat_count;
                }
                Err(e) => {
                    rep.loose_failed += 1;
                    rep.failures.push(format!("{}: {e}", p.display()));
                }
            }
        }
    }

    let chunk_path = ani_dir.join("An2Chunk.bin");
    if chunk_path.is_file() {
        match fs::read(&chunk_path)
            .map_err(|e| e.to_string())
            .and_then(|raw| parse_an2_chunk_summary(&raw).map_err(|e| e.to_string()))
        {
            Ok(sum) => rep.chunk_summary = Some(sum),
            Err(e) => rep.chunk_error = Some(e),
        }
    }

    let tab_path = ani_dir.join("AniTable.bin");
    if let Ok(raw) = fs::read(&tab_path) {
        if let Ok(tab) = parse_ani_table(&raw, profile) {
            rep.anitable_total_records = tab.records.len();
            let mut uniq = HashSet::new();
            for r in &tab.records {
                if r.an2_name == "0" {
                    rep.anitable_zero_placeholders += 1;
                } else {
                    uniq.insert(r.an2_name.to_ascii_uppercase());
                }
            }
            rep.anitable_unique_non_zero = uniq.len();
            rep.anitable_resolved_loose = uniq.iter().filter(|u| loose_stems.contains(*u)).count();
            rep.anitable_unresolved_matrix_slots =
                rep.anitable_unique_non_zero - rep.anitable_resolved_loose;
        }
    }

    rep
}

/// JSON sidecar format for animation events and weapon-trail windows.
#[derive(Debug, Clone, Serialize)]
pub struct ClipEventsSidecar {
    /// Exported clip name.
    pub clip_name: String,
    /// Source animation filename without its extension.
    pub source_stem: String,
    /// Source animation format version.
    pub source_version: u32,
    /// Playback rate in frames per second.
    pub fps: f32,
    /// Number of animation frames.
    pub num_frames: usize,
    /// Animation event markers.
    pub events: Vec<SidecarEvent>,
    /// Weapon-trail windows.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trail_windows: Vec<SidecarTrailWindow>,
}

/// Animation event exported in the sidecar.
#[derive(Debug, Clone, Serialize)]
pub struct SidecarEvent {
    /// Source event frame.
    pub frame: u32,
    /// Event time in seconds.
    pub time_sec: f32,
    /// Stored event flags.
    pub flags: u8,
}

/// Weapon-trail window exported in the sidecar.
#[derive(Debug, Clone, Serialize)]
pub struct SidecarTrailWindow {
    /// Source trail-window slot index.
    pub slot: u8,
    /// Start frame of the first trail.
    pub trail0_start: u8,
    /// Start frame of the second trail.
    pub trail1_start: u8,
    /// End frame of the first trail.
    pub trail0_end: u8,
    /// End frame of the second trail.
    pub trail1_end: u8,
}

pub fn build_events_sidecar(clips: &[AnimationClipIr]) -> Vec<ClipEventsSidecar> {
    clips
        .iter()
        .map(|c| ClipEventsSidecar {
            clip_name: c.name.clone(),
            source_stem: c.source_stem.clone(),
            source_version: c.source_version,
            fps: c.fps,
            num_frames: c.timestamps.len(),
            events: c
                .events
                .iter()
                .map(|e| SidecarEvent {
                    frame: e.frame,
                    time_sec: e.time_sec,
                    flags: e.flags,
                })
                .collect(),
            trail_windows: c
                .trail_windows
                .iter()
                .map(|tw| SidecarTrailWindow {
                    slot: tw.slot,
                    trail0_start: tw.trail0_start,
                    trail1_start: tw.trail1_start,
                    trail0_end: tw.trail0_end,
                    trail1_end: tw.trail1_end,
                })
                .collect(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use aika_profile::ProfileRegistry;

    #[test]
    fn skeleton_fps_uses_explicit_value_or_default() {
        let registry = ProfileRegistry::load_builtins().expect("builtin profiles");
        let profile = registry
            .get("header12_suffix6_sl304")
            .expect("known profile");

        assert_eq!(
            resolve_skeleton_fps(Path::new("."), profile, "ch_01", None),
            AN2_DEFAULT_FPS
        );
        assert_eq!(
            resolve_skeleton_fps(Path::new("."), profile, "ch_01", Some(24.0)),
            24.0
        );
    }

    #[test]
    fn skeleton_fps_ignores_bone_ani_timing_flag() {
        let registry = ProfileRegistry::load_builtins().expect("builtin profiles");
        let mut profile = registry
            .get("header12_suffix6_sl304")
            .expect("known profile")
            .clone();
        profile.tables.bone_ani_list.skeleton_capacity = 1;

        let root = std::env::temp_dir().join(format!("aika-fps-flag-{}", std::process::id()));
        let ani = root.join("Ani");
        fs::create_dir_all(&ani).expect("create Ani directory");
        let mut raw = vec![0u8; aika_formats::table::parsers::BONE_ANI_RECORD_SIZE];
        raw[..5].copy_from_slice(b"ch_01");
        raw[0x80..0x84].copy_from_slice(&1i32.to_le_bytes());
        raw[0x4AC..0x4B0].copy_from_slice(&8u32.to_le_bytes());
        fs::write(ani.join("BoneAniList.bin"), raw).expect("write BoneAniList.bin");

        let fps = resolve_skeleton_fps(&root, &profile, "ch_01", None);
        let _ = fs::remove_dir_all(&root);

        assert_eq!(fps, AN2_DEFAULT_FPS);
    }
}
