//! Conversion pipelines from `aika-formats` / `aika-ir` into open formats
//! (PNG, glTF 2.0, JSON) written under `out/`.

pub mod animations;
pub mod assets;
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
    /// PNG image output.
    Png,
    /// glTF output.
    Gltf,
    /// JSON output.
    Json,
}

/// Errors encountered during asset conversion.
#[derive(Debug, Error)]
pub enum ConvertError {
    /// Error message: `I/O error at {path}: {source}`.
    #[error("I/O error at {path}: {source}")]
    Io {
        /// Path associated with the operation.
        path: PathBuf,
        /// Underlying error.
        #[source]
        source: std::io::Error,
    },

    /// Error message: `failed to decode .jit texture {path}: {source}`.
    #[error("failed to decode .jit texture {path}: {source}")]
    Jit {
        /// Path associated with the operation.
        path: PathBuf,
        /// Underlying error.
        #[source]
        source: JitError,
    },

    /// Error message: `failed to decode texture {path}: {message}`.
    #[error("failed to decode texture {path}: {message}")]
    StandaloneTexture {
        /// Path associated with the operation.
        path: PathBuf,
        /// Decoder's error description.
        message: String,
    },

    /// Error message: `failed to encode PNG at {path}: {source}`.
    #[error("failed to encode PNG at {path}: {source}")]
    PngEncode {
        /// Path associated with the operation.
        path: PathBuf,
        /// Underlying error.
        #[source]
        source: png::EncodingError,
    },

    /// Error message: `failed to parse binary table {path}: {source}`.
    #[error("failed to parse binary table {path}: {source}")]
    Table {
        /// Path associated with the operation.
        path: PathBuf,
        /// Underlying error.
        #[source]
        source: TableError,
    },

    /// Error message: `failed to parse .MS3 mesh {path}: {source}`.
    #[error("failed to parse .MS3 mesh {path}: {source}")]
    Ms3 {
        /// Path associated with the operation.
        path: PathBuf,
        /// Underlying error.
        #[source]
        source: Ms3Error,
    },

    /// Error message: `failed to write .glb for {path}: {source}`.
    #[error("failed to write .glb for {path}: {source}")]
    Glb {
        /// Path associated with the operation.
        path: PathBuf,
        /// Underlying error.
        #[source]
        source: GlbError,
    },

    /// Error message: `failed to parse .bon skeleton {path}: {source}`.
    #[error("failed to parse .bon skeleton {path}: {source}")]
    Bon {
        /// Path associated with the operation.
        path: PathBuf,
        /// Underlying error.
        #[source]
        source: BonError,
    },

    /// Error message: `failed to parse .msh skinned mesh {path}: {source}`.
    #[error("failed to parse .msh skinned mesh {path}: {source}")]
    Msh {
        /// Path associated with the operation.
        path: PathBuf,
        /// Underlying error.
        #[source]
        source: MshError,
    },

    /// Error message: `failed to parse .an2 animation {path}: {source}`.
    #[error("failed to parse .an2 animation {path}: {source}")]
    An2 {
        /// Path associated with the operation.
        path: PathBuf,
        /// Underlying error.
        #[source]
        source: An2Error,
    },

    /// Error message: `failed to parse map asset {path}: {source}`.
    #[error("failed to parse map asset {path}: {source}")]
    Map {
        /// Path associated with the operation.
        path: PathBuf,
        /// Underlying error.
        #[source]
        source: MapError,
    },

    /// Error message: `{0}`.
    #[error("{0}")]
    InvalidArgument(
        /// Description of the invalid argument.
        String,
    ),

    /// Configuration or profile resolution failed.
    #[error(transparent)]
    Profile(
        /// Underlying profile error.
        #[from]
        aika_profile::ProfileError,
    ),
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
    let decoded = decode_texture_bytes(path, &bytes)?;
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

/// Decodes a `.jit`, `.jit_old`, standalone `.dds`, or standalone `.tga`
/// texture. Standalone formats are wrapped in the equivalent `JT` container
/// and decoded by the same BCn/TGA/BC7 implementations used for `.jit`.
pub fn decode_texture_bytes(path: &Path, bytes: &[u8]) -> Result<DecodedJit, ConvertError> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let dds_wrapped = if bytes.starts_with(b"DDS ") || ext == "dds" {
        Some(
            wrap_dds(bytes).map_err(|message| ConvertError::StandaloneTexture {
                path: path.to_path_buf(),
                message,
            })?,
        )
    } else {
        None
    };
    let decoded = if let Some(wrapped) = dds_wrapped {
        decode_jit(&wrapped)
    } else if ext == "tga" && !bytes.starts_with(b"JT") {
        let mut wrapped = Vec::with_capacity(bytes.len() + 4);
        wrapped.extend_from_slice(b"JT20");
        wrapped.extend_from_slice(bytes);
        decode_jit(&wrapped)
    } else {
        decode_jit(bytes)
    };
    decoded.map_err(|source| ConvertError::Jit {
        path: path.to_path_buf(),
        source,
    })
}

fn wrap_dds(data: &[u8]) -> Result<Vec<u8>, String> {
    if data.len() < 128 || !data.starts_with(b"DDS ") {
        return Err("truncated DDS header".into());
    }
    let height = u32::from_le_bytes([data[12], data[13], data[14], data[15]]);
    let width = u32::from_le_bytes([data[16], data[17], data[18], data[19]]);
    let pixel_format_flags = u32::from_le_bytes([data[80], data[81], data[82], data[83]]);
    let fourcc = &data[84..88];
    let (tag, payload) = match fourcc {
        b"DXT1" => (*b"JT31", &data[128..]),
        b"DXT3" => (*b"JT33", &data[128..]),
        b"DXT5" => (*b"JT35", &data[128..]),
        b"DX10" => {
            if data.len() < 148 {
                return Err("truncated DDS DX10 header".into());
            }
            let dxgi = u32::from_le_bytes([data[128], data[129], data[130], data[131]]);
            if dxgi != 98 && dxgi != 99 {
                return Err(format!("unsupported DDS DXGI format {dxgi}"));
            }
            let mut wrapped = Vec::with_capacity(32 + data.len() - 148);
            wrapped.extend_from_slice(b"JT30");
            wrapped.extend_from_slice(&width.to_le_bytes());
            wrapped.extend_from_slice(&height.to_le_bytes());
            wrapped.extend_from_slice(&data[128..148]);
            wrapped.extend_from_slice(&data[148..]);
            return Ok(wrapped);
        }
        _ if pixel_format_flags & 0x40 != 0 => {
            return Err(format!(
                "uncompressed DDS (fourCC {fourcc:?}, {width}x{height}) is not supported"
            ));
        }
        _ => return Err(format!("unsupported DDS fourCC {fourcc:?}")),
    };
    let mut wrapped = Vec::with_capacity(12 + payload.len());
    wrapped.extend_from_slice(&tag);
    wrapped.extend_from_slice(&width.to_le_bytes());
    wrapped.extend_from_slice(&height.to_le_bytes());
    wrapped.extend_from_slice(payload);
    Ok(wrapped)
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

/// Conversion counts for one texture variant.
#[derive(Debug, Default, Clone, Serialize)]
pub struct VariantStats {
    /// Number of textures examined for this variant.
    pub total: usize,
    /// Number of textures converted successfully.
    pub ok: usize,
    /// Number of textures that failed conversion.
    pub failed: usize,
}

/// One texture that failed conversion.
#[derive(Debug, Clone, Serialize)]
pub struct FailedTexture {
    /// Source path relative to the input root.
    pub rel_path: String,
    /// Observed texture magic, when available.
    pub magic: String,
    /// Reason conversion failed.
    pub reason: String,
}

/// Summary of a batch texture conversion.
#[derive(Debug, Default, Clone, Serialize)]
pub struct BatchTextureReport {
    /// Root directory scanned for textures.
    pub input_root: String,
    /// Number of textures examined.
    pub total: usize,
    /// Number of textures converted successfully.
    pub ok: usize,
    /// Number of textures that failed conversion.
    pub failed: usize,
    /// Conversion counts grouped by texture variant.
    pub by_variant: BTreeMap<String, VariantStats>,
    /// Per-texture conversion failures.
    pub failures: Vec<FailedTexture>,
}

/// Recursively collects `.jit`, `.jit_old`, `.dds` and `.tga` texture files.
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
                if matches!(
                    ext.to_string_lossy().to_ascii_lowercase().as_str(),
                    "jit" | "jit_old" | "dds" | "tga"
                ) {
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

        match decode_texture_bytes(&path, &bytes) {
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

#[cfg(test)]
mod standalone_texture_tests {
    use super::*;

    #[test]
    fn decodes_standalone_dds_as_bc3() {
        let mut payload = vec![0u8; 16];
        payload[0..8].copy_from_slice(&[0xFF, 0xFF, 0, 0, 0, 0, 0, 0]);
        payload[8..16].copy_from_slice(&[0x00, 0xF8, 0x00, 0xF8, 0, 0, 0, 0]);
        let mut dds = vec![0u8; 128];
        dds[0..4].copy_from_slice(b"DDS ");
        dds[12..16].copy_from_slice(&4u32.to_le_bytes());
        dds[16..20].copy_from_slice(&4u32.to_le_bytes());
        dds[80..84].copy_from_slice(&0x4u32.to_le_bytes());
        dds[84..88].copy_from_slice(b"DXT5");
        dds.extend_from_slice(&payload);
        let decoded = decode_texture_bytes(std::path::Path::new("test.dds"), &dds).unwrap();
        let mut jt = Vec::from(*b"JT35");
        jt.extend_from_slice(&4u32.to_le_bytes());
        jt.extend_from_slice(&4u32.to_le_bytes());
        jt.extend_from_slice(&payload);
        let expected = decode_jit(&jt).unwrap();
        assert_eq!((decoded.header.width, decoded.header.height), (4, 4));
        assert_eq!(decoded.rgba, expected.rgba);
    }

    #[test]
    fn decodes_standalone_tga_and_jit_old() {
        let mut tga = vec![0u8; 18 + 8];
        tga[2] = 2;
        tga[12..14].copy_from_slice(&2u16.to_le_bytes());
        tga[14..16].copy_from_slice(&1u16.to_le_bytes());
        tga[16] = 32;
        tga[17] = 0x20;
        tga[18..].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
        let decoded = decode_texture_bytes(std::path::Path::new("test.tga"), &tga).unwrap();
        assert_eq!(decoded.header.width, 2);
        assert_eq!(decoded.header.height, 1);
        assert_eq!(&decoded.rgba, &[3, 2, 1, 4, 7, 6, 5, 8]);

        let mut jt_old = Vec::from(*b"JT31");
        jt_old.extend_from_slice(&4u32.to_le_bytes());
        jt_old.extend_from_slice(&4u32.to_le_bytes());
        jt_old.extend_from_slice(&[0u8; 8]);
        let decoded = decode_texture_bytes(std::path::Path::new("old.jit_old"), &jt_old).unwrap();
        assert_eq!((decoded.header.width, decoded.header.height), (4, 4));
    }
}
