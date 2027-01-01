//! Static `.MS3` mesh conversion pipeline (`aika-formats::ms3` -> `aika-ir::StaticMeshIr` -> `.glb`).
//!
//! Coordinate conversion (`[CONFIRMED]` in `docs/CONVENTIONS.md`):
//! - D3D9 left-handed `(x, y, z)` -> glTF 2.0 right-handed `(x, y, -z)`
//! - Normals `(nx, ny, nz)` -> `(nx, ny, -nz)` (or computed smoothly in RH space when absent)
//! - Triangle winding `(i0, i1, i2)` -> `(i0, i2, i1)` (preserves outward normals)
//! - UVs `(u, v)` passed through unchanged (both D3D9 and glTF 2.0 use top-left `(0, 0)` origin).

use crate::glb::{classify_texture_alpha, write_static_mesh_glb};
use crate::{decode_jit_file, write_manifest_json, ConvertError};
use aika_formats::ms3::{parse_ms3_with_profile, Ms3File};
use aika_formats::naming::{matches_snake_case, NameRegistry};
use aika_formats::table::{parse_mesh_list, parse_mesh_texture_list};
use aika_ir::{AlphaModeIr, MaterialIr, MeshPrimitiveIr, StaticMeshIr, TextureIr};
use aika_profile::{is_skipped_dir_name, VersionProfile};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

/// Flat grey placeholder color `[0.5, 0.5, 0.5, 1.0]` used when a texture cannot be resolved.
pub const PLACEHOLDER_GREY: [f32; 4] = [0.5, 0.5, 0.5, 1.0];

/// Case-insensitive texture stem resolver backed by `Texture/MeshTextureList.bin` and client `.jit` files.
#[derive(Debug, Default)]
pub struct TextureResolver {
    /// Texture paths indexed by normalized filename stem.
    by_stem: HashMap<String, PathBuf>,
}

impl TextureResolver {
    /// Builds an empty resolver (useful for synthetic unit tests or standalone files without a client root).
    pub fn empty() -> Self {
        Self::default()
    }

    /// Indexes textures from `Texture/MeshTextureList.bin` and client asset directories.
    pub fn from_client_dir(client_dir: &Path) -> Self {
        let mut by_stem: HashMap<String, PathBuf> = HashMap::new();

        // 1. Primary source: Texture/MeshTextureList.bin
        let tex_list =
            aika_profile::asset_layout::dir(client_dir, "Texture").join("MeshTextureList.bin");
        if let Ok(raw) = fs::read(&tex_list) {
            if let Ok(parsed) = parse_mesh_texture_list(&raw) {
                for rec in parsed.records {
                    let norm = rec.path.replace('\\', "/");
                    let full = aika_profile::asset_layout::resolve(client_dir, &norm);
                    if full.is_file() {
                        if let Some(stem) = stem_lower(&norm) {
                            by_stem.entry(stem).or_insert(full);
                        }
                    }
                }
            }
        }

        // 2. Fallback scan of Texture/, Effect/, Objects/, UI/ for .jit files not listed in MeshTextureList.bin.
        for sub in ["Texture", "Effect", "Objects", "UI"] {
            let dir = aika_profile::asset_layout::dir(client_dir, sub);
            if dir.is_dir() {
                index_jit_dir(&dir, &mut by_stem);
            }
        }

        Self { by_stem }
    }

    /// Resolves an `.MS3` texture slot name (e.g. `lofd00044.tga`, `tr06030401_1.dds`) to a `.jit` file path.
    pub fn resolve_slot(&self, slot_name: &str) -> Option<&Path> {
        let stem = stem_lower(slot_name)?;
        self.by_stem.get(&stem).map(|p| p.as_path())
    }
}

fn stem_lower(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let normalized = trimmed.replace('\\', "/");
    let stem = Path::new(&normalized).file_stem()?.to_string_lossy();
    let lower = stem.to_ascii_lowercase();
    if lower.is_empty() {
        None
    } else {
        Some(lower)
    }
}

fn index_jit_dir(dir: &Path, map: &mut HashMap<String, PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut list: Vec<_> = entries.filter_map(|e| e.ok()).collect();
    list.sort_by_key(|e| e.file_name());
    for entry in list {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.is_dir() {
            if is_skipped_dir_name(&entry.file_name().to_string_lossy()) {
                continue;
            }
            index_jit_dir(&path, map);
        } else if meta.is_file() {
            if let Some(ext) = path.extension() {
                if ext.to_string_lossy().eq_ignore_ascii_case("jit") {
                    if let Some(stem) = path.file_stem() {
                        let key = stem.to_string_lossy().to_ascii_lowercase();
                        map.entry(key).or_insert(path);
                    }
                }
            }
        }
    }
}

/// Collects all `.MS3` / `.ms3` files under `root` recursively (sorted deterministically).
pub fn collect_ms3_files(root: &Path) -> Result<Vec<PathBuf>, ConvertError> {
    let mut out = Vec::new();
    collect_ms3_recursive(root, &mut out)?;
    out.sort();
    Ok(out)
}

fn collect_ms3_recursive(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), ConvertError> {
    let entries = fs::read_dir(dir).map_err(|source| ConvertError::Io {
        path: dir.to_path_buf(),
        source,
    })?;
    let mut list: Vec<_> = entries.filter_map(|e| e.ok()).collect();
    list.sort_by_key(|e| e.file_name());
    for entry in list {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.is_dir() {
            if is_skipped_dir_name(&entry.file_name().to_string_lossy()) {
                continue;
            }
            collect_ms3_recursive(&path, out)?;
        } else if meta.is_file() {
            if let Some(ext) = path.extension() {
                if ext.to_string_lossy().eq_ignore_ascii_case("ms3") {
                    out.push(path);
                }
            }
        }
    }
    Ok(())
}

/// Resolves a CLI mesh target (`<file|folder|name|mesh_list_id>`) into one or more `.MS3` paths.
pub fn resolve_mesh_target(
    target: &str,
    client_dir: Option<&Path>,
) -> Result<Vec<PathBuf>, ConvertError> {
    let direct = PathBuf::from(target);
    if direct.is_file() {
        return Ok(vec![direct]);
    }
    if direct.is_dir() {
        return collect_ms3_files(&direct);
    }

    if let Some(cdir) = client_dir {
        let rel = aika_profile::asset_layout::resolve(cdir, target);
        if rel.is_file() {
            return Ok(vec![rel]);
        }
        if rel.is_dir() {
            return collect_ms3_files(&rel);
        }

        // Try Objects/MeshList.bin by numeric ID or stem match.
        let mesh_list_path = aika_profile::asset_layout::dir(cdir, "Objects").join("MeshList.bin");
        if let Ok(raw) = fs::read(&mesh_list_path) {
            if let Ok(table) = parse_mesh_list(&raw, "mesh_list") {
                if let Ok(id) = target.parse::<usize>() {
                    if let Some(rec) = table.records.iter().find(|r| r.id == id) {
                        let full = aika_profile::asset_layout::resolve(cdir, &rec.path);
                        if full.is_file() {
                            return Ok(vec![full]);
                        }
                    }
                }
                if let Some(rec) = table.records.iter().find(|r| {
                    let norm = r.path.replace('\\', "/");
                    matches_snake_case(&norm, target)
                }) {
                    let full = aika_profile::asset_layout::resolve(cdir, &rec.path);
                    if full.is_file() {
                        return Ok(vec![full]);
                    }
                }
            }
        }

        // Try direct snake_case stem search under Objects/, Effect/, Mesh/.
        for sub in ["Objects", "Effect", "Mesh"] {
            let dir = aika_profile::asset_layout::dir(cdir, sub);
            if !dir.is_dir() {
                continue;
            }
            for p in collect_ms3_files(&dir)? {
                if let Some(fname) = p.file_name() {
                    if matches_snake_case(&fname.to_string_lossy(), target) {
                        return Ok(vec![p]);
                    }
                }
            }
        }
    }

    Err(ConvertError::InvalidArgument(format!(
        "could not resolve mesh target '{target}' as a file, directory, MeshList ID, or mesh name"
    )))
}

/// Per-material alpha classification recorded in JSON export reports.
#[derive(Debug, Clone, Serialize)]
pub struct MaterialAlphaInfo {
    /// Material name.
    pub material: String,
    /// Selected alpha mode.
    pub alpha_mode: String,
    /// Reason for the classification.
    pub reason: String,
}

fn finite_f32(v: f32) -> f32 {
    if v.is_finite() {
        v
    } else {
        0.0
    }
}

fn finite_vec2(v: [f32; 2]) -> [f32; 2] {
    [finite_f32(v[0]), finite_f32(v[1])]
}

fn finite_vec3(v: [f32; 3]) -> [f32; 3] {
    [finite_f32(v[0]), finite_f32(v[1]), finite_f32(v[2])]
}

fn normalize3(v: [f32; 3]) -> [f32; 3] {
    let v = finite_vec3(v);
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len.is_finite() && len > 1e-8 {
        [v[0] / len, v[1] / len, v[2] / len]
    } else {
        [0.0, 1.0, 0.0]
    }
}

/// Converts a parsed [`Ms3File`] into a right-handed glTF-ready [`StaticMeshIr`].
///
/// Returns `(StaticMeshIr, resolved_texture_count, unresolved_texture_names)`.
pub fn ms3_to_static_ir(
    ms3: &Ms3File,
    mesh_name: &str,
    resolver: &TextureResolver,
) -> (StaticMeshIr, usize, Vec<String>) {
    let primary_slots = ms3.primary_textures();
    let mut textures: Vec<TextureIr> = Vec::new();
    let mut materials: Vec<MaterialIr> = Vec::new();
    let mut resolved_count = 0usize;
    let mut unresolved: Vec<String> = Vec::new();

    // Build one material per texture slot in the primary group.
    for (idx, slot_name) in primary_slots.iter().enumerate() {
        let clean = slot_name.trim();
        let mat_name = if clean.is_empty() {
            format!("mat_{idx}")
        } else {
            clean.to_string()
        };

        if let Some(jit_path) = resolver.resolve_slot(clean) {
            if let Ok((_hdr, tex_ir)) = decode_jit_file(jit_path) {
                let alpha = classify_texture_alpha(&tex_ir.rgba8);
                let tex_idx = textures.len();
                textures.push(tex_ir);
                resolved_count += 1;
                let up_mat = mat_name.to_ascii_uppercase();
                let is_weapon = [
                    "SWD", "SHD", "STF", "RIF", "DAG", "BOW", "AXE", "HAM", "WAN", "ITEM",
                ]
                .iter()
                .any(|k| up_mat.contains(k));
                let mode = if is_weapon {
                    AlphaModeIr::Opaque
                } else {
                    alpha.mode
                };
                materials.push(MaterialIr {
                    name: mat_name,
                    base_color_factor: [1.0, 1.0, 1.0, 1.0],
                    base_color_texture: Some(tex_idx),
                    alpha_mode: mode,
                    double_sided: matches!(mode, AlphaModeIr::Mask { .. } | AlphaModeIr::Blend),
                    unresolved_texture: None,
                });
                continue;
            }
        }

        if !clean.is_empty() {
            unresolved.push(clean.to_string());
        }
        materials.push(MaterialIr {
            name: format!("{mat_name}_placeholder"),
            base_color_factor: PLACEHOLDER_GREY,
            base_color_texture: None,
            alpha_mode: AlphaModeIr::Opaque,
            double_sided: false,
            unresolved_texture: if clean.is_empty() {
                None
            } else {
                Some(clean.to_string())
            },
        });
    }

    if materials.is_empty() {
        materials.push(MaterialIr {
            name: "default_placeholder".into(),
            base_color_factor: PLACEHOLDER_GREY,
            base_color_texture: None,
            alpha_mode: AlphaModeIr::Opaque,
            double_sided: false,
            unresolved_texture: None,
        });
    }

    let mut primitives: Vec<MeshPrimitiveIr> = Vec::new();

    for chunk in &ms3.chunks {
        if chunk.vertices.is_empty() || chunk.triangles.is_empty() {
            continue;
        }

        // Convert chunk positions & normals into glTF right-handed (+Y up, Z negated).
        let rh_positions: Vec<[f32; 3]> = chunk
            .vertices
            .iter()
            .map(|v| {
                let p = finite_vec3(v.position);
                [p[0], p[1], -p[2]]
            })
            .collect();

        let has_stored_normals = chunk.vertices.iter().all(|v| v.normal.is_some());
        let rh_normals: Vec<[f32; 3]> = if has_stored_normals {
            chunk
                .vertices
                .iter()
                .map(|v| {
                    let n = v.normal.unwrap_or([0.0, 1.0, 0.0]);
                    normalize3([n[0], n[1], -n[2]])
                })
                .collect()
        } else {
            // Compute smooth vertex normals in glTF RH space from flipped triangles (i0, i2, i1).
            let mut acc = vec![[0.0f32; 3]; rh_positions.len()];
            for &[i0, i1, i2] in &chunk.triangles {
                let p0 = rh_positions[i0 as usize];
                let p1 = rh_positions[i2 as usize]; // flipped winding
                let p2 = rh_positions[i1 as usize];
                let e1 = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
                let e2 = [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]];
                let fnrm = [
                    e1[1] * e2[2] - e1[2] * e2[1],
                    e1[2] * e2[0] - e1[0] * e2[2],
                    e1[0] * e2[1] - e1[1] * e2[0],
                ];
                for idx in [i0 as usize, i1 as usize, i2 as usize] {
                    acc[idx][0] += fnrm[0];
                    acc[idx][1] += fnrm[1];
                    acc[idx][2] += fnrm[2];
                }
            }
            acc.into_iter().map(normalize3).collect()
        };

        let has_uv1 = chunk.vertices.iter().any(|v| v.lightmap_uv.is_some());
        let has_color = chunk.vertices.iter().any(|v| v.color_rgba.is_some());

        // Emit one glTF primitive per subset (or one full-chunk primitive if subsets are empty).
        if chunk.subsets.is_empty() {
            let mut indices = Vec::with_capacity(chunk.triangles.len() * 3);
            for &[i0, i1, i2] in &chunk.triangles {
                indices.push(i0 as u32);
                indices.push(i2 as u32);
                indices.push(i1 as u32);
            }
            primitives.push(MeshPrimitiveIr {
                positions: rh_positions,
                normals: rh_normals,
                uvs: chunk.vertices.iter().map(|v| finite_vec2(v.uv)).collect(),
                uvs1: has_uv1.then(|| {
                    chunk
                        .vertices
                        .iter()
                        .map(|v| finite_vec2(v.lightmap_uv.unwrap_or([0.0, 0.0])))
                        .collect()
                }),
                colors_rgba8: has_color.then(|| {
                    chunk
                        .vertices
                        .iter()
                        .map(|v| v.color_rgba.unwrap_or([255, 255, 255, 255]))
                        .collect()
                }),
                indices,
                material_index: 0,
            });
        } else {
            for sub in &chunk.subsets {
                let f_start = sub.start_face as usize;
                let f_end = (f_start + sub.num_faces as usize).min(chunk.triangles.len());
                if f_start >= f_end {
                    continue;
                }

                // Compact vertices referenced by this subset into local 0..K indices.
                let mut remap: HashMap<u16, u32> = HashMap::new();
                let mut positions = Vec::new();
                let mut normals = Vec::new();
                let mut uvs = Vec::new();
                let mut uvs1 = has_uv1.then(Vec::new);
                let mut colors = has_color.then(Vec::new);
                let mut indices = Vec::with_capacity((f_end - f_start) * 3);

                for &[i0, i1, i2] in &chunk.triangles[f_start..f_end] {
                    // Flip winding: (i0, i1, i2) -> (i0, i2, i1)
                    for orig in [i0, i2, i1] {
                        let local = *remap.entry(orig).or_insert_with(|| {
                            let new_idx = positions.len() as u32;
                            let vi = orig as usize;
                            positions.push(rh_positions[vi]);
                            normals.push(rh_normals[vi]);
                            uvs.push(finite_vec2(chunk.vertices[vi].uv));
                            if let Some(ref mut u1) = uvs1 {
                                u1.push(finite_vec2(
                                    chunk.vertices[vi].lightmap_uv.unwrap_or([0.0, 0.0]),
                                ));
                            }
                            if let Some(ref mut c) = colors {
                                c.push(
                                    chunk.vertices[vi]
                                        .color_rgba
                                        .unwrap_or([255, 255, 255, 255]),
                                );
                            }
                            new_idx
                        });
                        indices.push(local);
                    }
                }

                let mat_idx = if (sub.texture_index as usize) < materials.len() {
                    sub.texture_index as usize
                } else {
                    0
                };

                primitives.push(MeshPrimitiveIr {
                    positions,
                    normals,
                    uvs,
                    uvs1,
                    colors_rgba8: colors,
                    indices,
                    material_index: mat_idx,
                });
            }
        }
    }

    let ir = StaticMeshIr {
        name: mesh_name.to_string(),
        primitives,
        materials,
        textures,
    };

    (ir, resolved_count, unresolved)
}

/// Result of processing one static mesh.
#[derive(Debug, Clone, Serialize)]
pub struct MeshExportRecord {
    /// Source mesh path relative to the input root.
    pub rel_path: String,
    /// Outcome of processing the mesh.
    pub status: String,
    /// Detected vertex format, when available.
    pub vertex_format: Option<String>,
    /// Number of decoded mesh chunks.
    pub chunks: usize,
    /// Number of exported primitives.
    pub primitives: usize,
    /// Number of exported vertices.
    pub vertices: usize,
    /// Number of exported triangles.
    pub triangles: usize,
    /// Number of texture references resolved.
    pub textures_resolved: usize,
    /// Texture references that could not be resolved.
    pub unresolved_textures: Vec<String>,
    /// Alpha classifications for exported materials.
    pub material_alpha: Vec<MaterialAlphaInfo>,
    /// Size of the generated GLB in bytes.
    pub glb_bytes: usize,
    /// Error description, if processing failed.
    pub error: Option<String>,
}

/// Summary of a batch of static mesh exports.
#[derive(Debug, Default, Clone, Serialize)]
pub struct MeshBatchReport {
    /// Number of source meshes examined.
    pub total: usize,
    /// Number of meshes converted successfully.
    pub ok: usize,
    /// Number of empty mesh placeholders.
    pub empty_placeholders: usize,
    /// Number of meshes that failed processing.
    pub failed: usize,
    /// Mesh counts grouped by vertex format.
    pub by_vertex_format: BTreeMap<String, usize>,
    /// Total number of resolved texture references.
    pub total_textures_resolved: usize,
    /// Total number of unresolved texture references.
    pub total_textures_unresolved: usize,
    /// Counts grouped by unresolved texture name.
    pub unresolved_texture_counts: BTreeMap<String, usize>,
    /// Records for meshes that failed processing.
    pub failures: Vec<MeshExportRecord>,
    /// Per-mesh processing results.
    pub records: Vec<MeshExportRecord>,
}

/// Converts a single `.MS3` file into `.glb` bytes and returns `(glb_bytes, record)`.
pub fn convert_ms3_bytes_to_glb(
    raw: &[u8],
    path_label: &str,
    mesh_name: &str,
    profile: &VersionProfile,
    resolver: &TextureResolver,
) -> Result<(Option<Vec<u8>>, MeshExportRecord), ConvertError> {
    let ms3 = parse_ms3_with_profile(raw, profile).map_err(|source| ConvertError::Ms3 {
        path: PathBuf::from(path_label),
        source,
    })?;

    if ms3.is_empty_placeholder {
        return Ok((
            None,
            MeshExportRecord {
                rel_path: path_label.to_string(),
                status: "empty_placeholder".into(),
                vertex_format: Some(ms3.vertex_format.name().into()),
                chunks: ms3.chunks.len(),
                primitives: 0,
                vertices: 0,
                triangles: 0,
                textures_resolved: 0,
                unresolved_textures: Vec::new(),
                material_alpha: Vec::new(),
                glb_bytes: 0,
                error: None,
            },
        ));
    }

    let (ir, resolved_count, unresolved) = ms3_to_static_ir(&ms3, mesh_name, resolver);
    let vertices: usize = ir.primitives.iter().map(|p| p.positions.len()).sum();
    let triangles: usize = ir.primitives.iter().map(|p| p.indices.len() / 3).sum();
    let primitives = ir.primitives.len();

    let material_alpha: Vec<MaterialAlphaInfo> = ir
        .materials
        .iter()
        .map(|m| {
            if let Some(tidx) = m.base_color_texture {
                let c = classify_texture_alpha(&ir.textures[tidx].rgba8);
                MaterialAlphaInfo {
                    material: m.name.clone(),
                    alpha_mode: c.mode_name.into(),
                    reason: c.reason,
                }
            } else {
                MaterialAlphaInfo {
                    material: m.name.clone(),
                    alpha_mode: "OPAQUE".into(),
                    reason: "placeholder material (no texture)".into(),
                }
            }
        })
        .collect();

    let glb = write_static_mesh_glb(&ir).map_err(|source| ConvertError::Glb {
        path: PathBuf::from(path_label),
        source,
    })?;

    let record = MeshExportRecord {
        rel_path: path_label.to_string(),
        status: "ok".into(),
        vertex_format: Some(ms3.vertex_format.name().into()),
        chunks: ms3.chunks.len(),
        primitives,
        vertices,
        triangles,
        textures_resolved: resolved_count,
        unresolved_textures: unresolved,
        material_alpha,
        glb_bytes: glb.len(),
        error: None,
    };

    Ok((Some(glb), record))
}

/// Batch-converts a list of `.MS3` files to `.glb` (or dry-runs in memory) and builds a report.
pub fn convert_ms3_batch(
    files: &[PathBuf],
    base_root: Option<&Path>,
    output_dir: &Path,
    profile: &VersionProfile,
    resolver: &TextureResolver,
    write_glbs: bool,
) -> MeshBatchReport {
    let mut report = MeshBatchReport::default();
    let mut registry = NameRegistry::new();

    for path in files {
        report.total += 1;
        let rel = base_root
            .and_then(|r| path.strip_prefix(r).ok())
            .unwrap_or(path.as_path());
        let rel_str = rel.display().to_string().replace('\\', "/");
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "mesh".into());

        let raw = match fs::read(path) {
            Ok(b) => b,
            Err(e) => {
                report.failed += 1;
                let rec = MeshExportRecord {
                    rel_path: rel_str,
                    status: "error".into(),
                    vertex_format: None,
                    chunks: 0,
                    primitives: 0,
                    vertices: 0,
                    triangles: 0,
                    textures_resolved: 0,
                    unresolved_textures: Vec::new(),
                    material_alpha: Vec::new(),
                    glb_bytes: 0,
                    error: Some(e.to_string()),
                };
                report.failures.push(rec.clone());
                report.records.push(rec);
                continue;
            }
        };

        match convert_ms3_bytes_to_glb(&raw, &rel_str, &stem, profile, resolver) {
            Ok((maybe_glb, rec)) => {
                if let Some(vf) = &rec.vertex_format {
                    *report.by_vertex_format.entry(vf.clone()).or_insert(0) += 1;
                }
                report.total_textures_resolved += rec.textures_resolved;
                report.total_textures_unresolved += rec.unresolved_textures.len();
                for u in &rec.unresolved_textures {
                    *report
                        .unresolved_texture_counts
                        .entry(u.clone())
                        .or_insert(0) += 1;
                }
                match maybe_glb {
                    Some(glb) => {
                        if write_glbs {
                            let out_path = if files.len() == 1
                                && output_dir
                                    .extension()
                                    .is_some_and(|e| e.eq_ignore_ascii_case("glb"))
                            {
                                registry.register(&stem, "mesh");
                                output_dir.to_path_buf()
                            } else {
                                let out_rel = if rel.is_absolute() {
                                    registry.register_path(
                                        &format!("{stem}.MS3"),
                                        Some("glb"),
                                        "mesh",
                                    )
                                } else {
                                    registry.register_path(&rel_str, Some("glb"), "mesh")
                                };
                                output_dir.join(out_rel)
                            };
                            if let Some(parent) = out_path.parent() {
                                let _ = fs::create_dir_all(parent);
                            }
                            if let Err(e) = fs::write(&out_path, &glb) {
                                report.failed += 1;
                                let mut err_rec = rec;
                                err_rec.status = "error".into();
                                err_rec.error = Some(e.to_string());
                                report.failures.push(err_rec.clone());
                                report.records.push(err_rec);
                                continue;
                            }
                        }
                        report.ok += 1;
                    }
                    None => {
                        report.empty_placeholders += 1;
                    }
                }
                report.records.push(rec);
            }
            Err(e) => {
                report.failed += 1;
                let rec = MeshExportRecord {
                    rel_path: rel_str,
                    status: "error".into(),
                    vertex_format: None,
                    chunks: 0,
                    primitives: 0,
                    vertices: 0,
                    triangles: 0,
                    textures_resolved: 0,
                    unresolved_textures: Vec::new(),
                    material_alpha: Vec::new(),
                    glb_bytes: 0,
                    error: Some(e.to_string()),
                };
                report.failures.push(rec.clone());
                report.records.push(rec);
            }
        }
    }

    if write_glbs && !registry.entries().is_empty() {
        let manifest_dir = if output_dir
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("glb"))
        {
            output_dir.parent().unwrap_or(Path::new("."))
        } else {
            output_dir
        };
        let _ = write_manifest_json(&registry, manifest_dir);
    }

    report
}
