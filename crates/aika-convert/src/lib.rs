//! Conversion pipelines from `aika-formats` / `aika-ir` into open formats
//! (PNG, glTF 2.0, JSON) written under `out/`.

pub mod animations;
pub mod batch;
pub mod character;
pub mod effects;
pub mod glb;
pub mod maps;
pub mod meshes;
pub mod pack;
pub mod render;
pub mod tables;
pub mod ui;

pub use aika_formats::an2::{
    parse_an2, parse_an2_chunk_summary, parse_an2_with_profile, An2ChunkSummary, An2Error, An2File,
    An2Header, An2HeaderEvent, An2Key, An2TrailWindow, AN2_DEFAULT_FPS,
};
pub use aika_formats::bon::{parse_bon, BonEntry, BonError, BonFile};
pub use aika_formats::jit::{decode_jit, DecodedJit, JitError, JitHeader, JitVariant};
pub use aika_formats::map::{
    decode_akm_tile_id, decode_rgb565, parse_akm, parse_att, parse_clr, parse_hgt, parse_nvi,
    parse_zdat, AkmFile, AttFile, ClrFile, HgtFile, MapError, NviFile, ZDatFile,
};
pub use aika_formats::ms3::{
    parse_ms3, parse_ms3_with_profile, Ms3Error, Ms3File, Ms3VertexFormat,
};
pub use aika_formats::msh::{parse_msh, parse_msh_with_profile, MshError, MshFile, MshFvf};
pub use aika_formats::naming::{
    matches_snake_case, to_snake_case, to_snake_case_rel_path, to_snake_case_stem, ExportManifest,
    ManifestEntry, NameCollision, NameRegistry,
};
pub use aika_formats::table::{ChecksumPolicy, TableError};
pub use aika_formats::AssetProbe;
pub use aika_ir::{
    AlphaModeIr, AnimationClipIr, AnimationEventIr, AnimationIr, AnimationTrailWindowIr,
    BoneChannelIr, BoneIr, MaterialIr, MeshIr, MeshPrimitiveIr, SkeletonIr, SkinnedCharacterIr,
    SkinnedPrimitiveIr, StaticMeshIr, TextureIr,
};
pub use aika_profile::{
    ClientConfig, DetectionOutcome, DetectionReport, ProfileRegistry, VersionProfile,
};
pub use animations::{
    an2_to_clip_ir, an2_to_clip_ir_with_fps, audit_client_an2, build_events_sidecar,
    d3d9_quat_to_gltf, evaluate_animation_frame, evaluate_clip_motion_sanity,
    find_skeleton_an2_files, infer_clip_name, load_animations_for_character,
    load_animations_for_character_with_fps, lock_root_clip, lock_root_clips,
    measure_filtered_edge_elongation, mesh_bbox_diagonal, ClientAn2AuditReport, ClipEventsSidecar,
    ClipMotionSanity, SidecarEvent, SidecarTrailWindow,
};
pub use batch::{run_batch_kind, BatchFailure, BatchKind, BatchKindReport};
pub use character::{
    assemble_skinned_character, audit_client_bon_and_msh, default_test_pose_rotations,
    evaluate_skinned_pose, load_character_from_target, measure_bind_pose_error,
    measure_edge_stretch_ratio, resolve_bon_path, ClientSkinAuditReport, SkinnedPartInput,
};
pub use effects::{
    audit_client_effects, export_bill_effect, export_effect_samples, export_mesh_effect,
    ClientEffectAuditReport, EffectTableAudit, ExportedEffectJson,
};
pub use glb::{
    classify_texture_alpha, write_scene_glb, write_skinned_character_glb, write_static_mesh_glb,
    AlphaClassification, GlbError,
};
pub use maps::{
    assemble_sector_scene, audit_client_maps, bake_akm_splat_texture, build_terrain_primitive,
    build_world_map_sheet, d3d9_euler_to_gltf_quat, discover_sectors, extract_sector_navmesh,
    format_sector_name, parse_sector_id, render_att_rgba, summarize_att, write_rgba_png,
    AttSummaryJson, ClientMapAuditReport, NavMeshJson, PlacedObjectJson, SectorExportBundle,
    SectorExportOptions, SectorExportReport, SectorInventory, DEFAULT_MAX_GLB_BYTES,
};
pub use meshes::{
    collect_ms3_files, convert_ms3_batch, convert_ms3_bytes_to_glb, ms3_to_static_ir,
    resolve_mesh_target, MaterialAlphaInfo, MeshBatchReport, MeshExportRecord, TextureResolver,
};
pub use pack::{
    build_pack_manifest, content_hash, convert_client_to_pack, convert_client_to_pack_with_policy,
    sha256_hex, write_pack_manifest, PackAsset, PackFailure, PackManifest, PackReport,
    PACK_FORMAT_VERSION, PACK_MANIFEST_FILE,
};
pub use render::{
    build_animation_filmstrip, build_character_contact_sheet, build_mesh_contact_sheet,
};
pub use tables::{
    export_table_json, export_table_json_with_policy, validate_cross_references,
    validate_cross_references_with_policy, RefCheckSummary, TableKind,
};
pub use ui::{export_ui_assets, extract_audio_and_inventory, AudioExportReport, UiExportReport};

use aika_profile::is_skipped_dir_name;
use serde::Serialize;
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use thiserror::Error;

/// Supported open output formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    Png,
    Gltf,
    Json,
}

#[derive(Debug, Error)]
pub enum ConvertError {
    #[error("I/O error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("failed to decode .jit texture {path}: {source}")]
    Jit {
        path: PathBuf,
        #[source]
        source: JitError,
    },

    #[error("failed to encode PNG at {path}: {source}")]
    PngEncode {
        path: PathBuf,
        #[source]
        source: png::EncodingError,
    },

    #[error("failed to parse binary table {path}: {source}")]
    Table {
        path: PathBuf,
        #[source]
        source: TableError,
    },

    #[error("failed to parse .MS3 mesh {path}: {source}")]
    Ms3 {
        path: PathBuf,
        #[source]
        source: Ms3Error,
    },

    #[error("failed to write .glb for {path}: {source}")]
    Glb {
        path: PathBuf,
        #[source]
        source: GlbError,
    },

    #[error("failed to parse .bon skeleton {path}: {source}")]
    Bon {
        path: PathBuf,
        #[source]
        source: BonError,
    },

    #[error("failed to parse .msh skinned mesh {path}: {source}")]
    Msh {
        path: PathBuf,
        #[source]
        source: MshError,
    },

    #[error("failed to parse .an2 animation {path}: {source}")]
    An2 {
        path: PathBuf,
        #[source]
        source: An2Error,
    },

    #[error("failed to parse map asset {path}: {source}")]
    Map {
        path: PathBuf,
        #[source]
        source: MapError,
    },

    #[error("{0}")]
    InvalidArgument(String),

    #[error(transparent)]
    Profile(#[from] aika_profile::ProfileError),
}

/// Resolves the default `out/` directory inside a workspace so converted files are
/// never written inside read-only game client installations.
pub fn default_output_dir(workspace_root: &Path) -> PathBuf {
    workspace_root.join("out")
}

/// Decodes a `.jit` file from disk into a version-agnostic [`TextureIr`].
pub fn decode_jit_file(path: &Path) -> Result<(JitHeader, TextureIr), ConvertError> {
    let bytes = fs::read(path).map_err(|source| ConvertError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let decoded = decode_jit(&bytes).map_err(|source| ConvertError::Jit {
        path: path.to_path_buf(),
        source,
    })?;
    let name = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "texture".to_string());
    let ir = TextureIr {
        name,
        width: decoded.header.width,
        height: decoded.header.height,
        rgba8: decoded.rgba,
    };
    Ok((decoded.header, ir))
}

/// Writes an RGBA8 buffer to a PNG file, creating parent directories if needed.
pub fn write_png_rgba(
    output: &Path,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<(), ConvertError> {
    if let Some(parent) = output.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|source| ConvertError::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }
    }
    let file = File::create(output).map_err(|source| ConvertError::Io {
        path: output.to_path_buf(),
        source,
    })?;
    let writer = BufWriter::new(file);
    let mut encoder = png::Encoder::new(writer, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut png_writer = encoder
        .write_header()
        .map_err(|source| ConvertError::PngEncode {
            path: output.to_path_buf(),
            source,
        })?;
    png_writer
        .write_image_data(rgba)
        .map_err(|source| ConvertError::PngEncode {
            path: output.to_path_buf(),
            source,
        })?;
    Ok(())
}

/// Writes `<out_dir>/manifest.json` recording `original_name -> exported_name -> kind`
/// and any deterministically resolved naming collisions.
pub fn write_manifest_json(registry: &NameRegistry, out_dir: &Path) -> Result<(), ConvertError> {
    fs::create_dir_all(out_dir).map_err(|source| ConvertError::Io {
        path: out_dir.to_path_buf(),
        source,
    })?;
    let path = out_dir.join("manifest.json");
    let manifest = registry.manifest();
    let json = serde_json::to_string_pretty(&manifest)
        .map_err(|e| ConvertError::InvalidArgument(e.to_string()))?;
    fs::write(&path, json).map_err(|source| ConvertError::Io { path, source })
}

/// Converts a single `.jit` file to a PNG image.
pub fn convert_jit_to_png(input: &Path, output: &Path) -> Result<JitHeader, ConvertError> {
    let (header, ir) = decode_jit_file(input)?;
    write_png_rgba(output, ir.width, ir.height, &ir.rgba8)?;
    Ok(header)
}

#[derive(Debug, Default, Clone, Serialize)]
pub struct VariantStats {
    pub total: usize,
    pub ok: usize,
    pub failed: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct FailedTexture {
    pub rel_path: String,
    pub magic: String,
    pub reason: String,
}

#[derive(Debug, Default, Clone, Serialize)]
pub struct BatchTextureReport {
    pub input_root: String,
    pub total: usize,
    pub ok: usize,
    pub failed: usize,
    pub by_variant: BTreeMap<String, VariantStats>,
    pub failures: Vec<FailedTexture>,
}

/// Recursively collects `.jit` files under `root`, skipping non-asset directories.
pub fn collect_jit_files(root: &Path) -> Result<Vec<PathBuf>, ConvertError> {
    let mut out = Vec::new();
    collect_jit_recursive(root, &mut out)?;
    out.sort();
    Ok(out)
}

fn collect_jit_recursive(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), ConvertError> {
    let entries = fs::read_dir(dir).map_err(|source| ConvertError::Io {
        path: dir.to_path_buf(),
        source,
    })?;
    let mut list: Vec<_> = entries.filter_map(|e| e.ok()).collect();
    list.sort_by_key(|e| e.file_name());
    for entry in list {
        let path = entry.path();
        let meta = match entry.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };
        if meta.is_dir() {
            let name = entry.file_name();
            if is_skipped_dir_name(&name.to_string_lossy()) {
                continue;
            }
            collect_jit_recursive(&path, out)?;
        } else if meta.is_file() {
            if let Some(ext) = path.extension() {
                if ext.to_string_lossy().eq_ignore_ascii_case("jit") {
                    out.push(path);
                }
            }
        }
    }
    Ok(())
}

/// Batch-decodes (and optionally writes PNGs for) all `.jit` files under `input_dir`.
pub fn convert_texture_dir(
    input_dir: &Path,
    output_dir: &Path,
    write_pngs: bool,
    limit: Option<usize>,
) -> Result<BatchTextureReport, ConvertError> {
    let mut files = collect_jit_files(input_dir)?;
    if let Some(n) = limit {
        files.truncate(n);
    }

    let mut report = BatchTextureReport {
        input_root: input_dir.display().to_string(),
        ..Default::default()
    };
    let mut registry = NameRegistry::new();

    for path in files {
        report.total += 1;
        let rel = path.strip_prefix(input_dir).unwrap_or(&path);
        let rel_str = rel.display().to_string().replace('\\', "/");
        let bytes = match fs::read(&path) {
            Ok(b) => b,
            Err(e) => {
                report.failed += 1;
                let st = report.by_variant.entry("IO_ERR".into()).or_default();
                st.total += 1;
                st.failed += 1;
                report.failures.push(FailedTexture {
                    rel_path: rel_str,
                    magic: "IO_ERR".into(),
                    reason: e.to_string(),
                });
                continue;
            }
        };

        let magic_key = if bytes.len() >= 4 {
            let m = &bytes[..4];
            if m.iter().all(|b| b.is_ascii_alphanumeric()) {
                String::from_utf8_lossy(m).into_owned()
            } else {
                format!("{:02X}{:02X}{:02X}{:02X}", m[0], m[1], m[2], m[3])
            }
        } else {
            "<short>".to_string()
        };

        let stats = report.by_variant.entry(magic_key.clone()).or_default();
        stats.total += 1;

        match decode_jit(&bytes) {
            Ok(decoded) => {
                if write_pngs {
                    let snake_rel = registry.register_path(&rel_str, Some("png"), "texture");
                    let out_path = output_dir.join(&snake_rel);
                    if let Err(e) = write_png_rgba(
                        &out_path,
                        decoded.header.width,
                        decoded.header.height,
                        &decoded.rgba,
                    ) {
                        report.failed += 1;
                        stats.failed += 1;
                        report.failures.push(FailedTexture {
                            rel_path: rel_str,
                            magic: magic_key,
                            reason: e.to_string(),
                        });
                        continue;
                    }
                }
                report.ok += 1;
                stats.ok += 1;
            }
            Err(e) => {
                report.failed += 1;
                stats.failed += 1;
                report.failures.push(FailedTexture {
                    rel_path: rel_str,
                    magic: magic_key,
                    reason: e.to_string(),
                });
            }
        }
    }

    if write_pngs && !registry.entries().is_empty() {
        let _ = write_manifest_json(&registry, output_dir);
    }

    Ok(report)
}

/// Renders a contact sheet PNG with a checkerboard alpha backdrop for visual inspection.
pub fn build_contact_sheet(
    inputs: &[(String, PathBuf)],
    output: &Path,
    cols: usize,
    tile_size: usize,
) -> Result<(), ConvertError> {
    let pad = 8usize;
    let rows = inputs.len().div_ceil(cols).max(1);
    let sheet_w = cols * (tile_size + pad) + pad;
    let sheet_h = rows * (tile_size + pad) + pad;
    let mut canvas = vec![0u8; sheet_w * sheet_h * 4];

    for px in canvas.as_chunks_mut::<4>().0 {
        *px = [20, 24, 34, 255];
    }

    for (idx, (_label, path)) in inputs.iter().enumerate() {
        let (_hdr, ir) = decode_jit_file(path)?;
        let col = idx % cols;
        let row = idx / cols;
        let x0 = pad + col * (tile_size + pad);
        let y0 = pad + row * (tile_size + pad);

        let sw = ir.width as usize;
        let sh = ir.height as usize;
        for ty in 0..tile_size {
            let sy = (ty * sh) / tile_size;
            for tx in 0..tile_size {
                let sx = (tx * sw) / tile_size;
                let src_off = (sy * sw + sx) * 4;
                let sr = ir.rgba8[src_off] as u32;
                let sg = ir.rgba8[src_off + 1] as u32;
                let sb = ir.rgba8[src_off + 2] as u32;
                let sa = ir.rgba8[src_off + 3] as u32;

                let checker = if ((tx / 8) + (ty / 8)) % 2 == 0 {
                    92u32
                } else {
                    60u32
                };
                let inv_a = 255 - sa;
                let r = ((sr * sa + checker * inv_a) / 255) as u8;
                let g = ((sg * sa + checker * inv_a) / 255) as u8;
                let b = ((sb * sa + checker * inv_a) / 255) as u8;

                let dst_off = ((y0 + ty) * sheet_w + (x0 + tx)) * 4;
                canvas[dst_off..dst_off + 4].copy_from_slice(&[r, g, b, 255]);
            }
        }
    }

    write_png_rgba(output, sheet_w as u32, sheet_h as u32, &canvas)
}
