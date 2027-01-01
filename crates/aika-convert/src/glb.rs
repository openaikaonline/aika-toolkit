//! Pure-Rust glTF 2.0 Binary (`.glb`) writer built on `serde_json` and `png`.
//!
//! Produces self-contained `.glb` files with embedded PNG textures, 4-byte aligned
//! binary buffer views, valid `POSITION` min/max bounds, and deterministic JSON output.

use aika_formats::naming::{to_snake_case, to_snake_case_stem};
use aika_ir::{AlphaModeIr, BoneIr, SceneIr, SkinnedCharacterIr, StaticMeshIr, TextureIr};
use serde::Serialize;
use serde_json::{json, Map, Value};
use thiserror::Error;

const GLB_MAGIC: u32 = 0x4654_6C67; // "glTF"
const GLB_VERSION: u32 = 2;
const CHUNK_JSON: u32 = 0x4E4F_534A; // "JSON"
const CHUNK_BIN: u32 = 0x004E_4942; // "BIN\0"

const COMP_UNSIGNED_BYTE: u32 = 5121;
const COMP_UNSIGNED_SHORT: u32 = 5123;
const COMP_UNSIGNED_INT: u32 = 5125;
const COMP_FLOAT: u32 = 5126;

const TARGET_ARRAY_BUFFER: u32 = 34962;
const TARGET_ELEMENT_ARRAY_BUFFER: u32 = 34963;

/// Errors encountered while writing GLB output.
#[derive(Debug, Error)]
pub enum GlbError {
    /// Error message: `mesh '{0}' contains no renderable primitives`.
    #[error("mesh '{0}' contains no renderable primitives")]
    EmptyMesh(
        /// Name of the mesh with no renderable primitives.
        String,
    ),
    /// Error message: `PNG encoding failed for embedded texture '{name}': {source}`.
    #[error("PNG encoding failed for embedded texture '{name}': {source}")]
    PngEncode {
        /// Name of the texture being encoded.
        name: String,
        /// Underlying error.
        #[source]
        source: png::EncodingError,
    },
    /// Error message: `JSON serialization failed: {0}`.
    #[error("JSON serialization failed: {0}")]
    Json(
        /// Underlying JSON serialization error.
        #[from]
        serde_json::Error,
    ),
}

/// Result of analyzing a decoded RGBA8 texture's alpha histogram.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AlphaClassification {
    /// Selected alpha mode.
    #[serde(skip)]
    pub mode: AlphaModeIr,
    /// Name of the selected alpha mode.
    pub mode_name: &'static str,
    /// Reason for the classification.
    pub reason: String,
    /// Whether the output may omit the alpha channel.
    pub drop_alpha_channel: bool,
}

/// Classifies a decoded RGBA8 texture's alpha channel into `OPAQUE`, `MASK`, or `BLEND`:
/// - All pixels have `alpha >= 250` -> `OPAQUE` (drop alpha channel when embedding PNG).
/// - `> 95%` of pixels have `alpha <= 8` or `alpha >= 247` -> `MASK` (`alphaCutoff = 0.5`).
/// - Otherwise -> `BLEND`.
pub fn classify_texture_alpha(rgba: &[u8]) -> AlphaClassification {
    let pixels = rgba.as_chunks::<4>().0;
    let total = pixels.len();
    if total == 0 {
        return AlphaClassification {
            mode: AlphaModeIr::Opaque,
            mode_name: "OPAQUE",
            reason: "empty texture".into(),
            drop_alpha_channel: true,
        };
    }

    let mut min_alpha = 255u8;
    let mut max_alpha = 0u8;
    let mut binary_count = 0usize;
    for px in pixels {
        let a = px[3];
        if a < min_alpha {
            min_alpha = a;
        }
        if a > max_alpha {
            max_alpha = a;
        }
        if a <= 8 || a >= 247 {
            binary_count += 1;
        }
    }

    if min_alpha >= 250 {
        return AlphaClassification {
            mode: AlphaModeIr::Opaque,
            mode_name: "OPAQUE",
            reason: format!("all alpha >= 250 (min_alpha={min_alpha})"),
            drop_alpha_channel: true,
        };
    }

    if max_alpha < 128 {
        return AlphaClassification {
            mode: AlphaModeIr::Opaque,
            mode_name: "OPAQUE",
            reason: format!(
                "alpha is not an opacity mask (max_alpha={max_alpha}, min_alpha={min_alpha})"
            ),
            drop_alpha_channel: true,
        };
    }

    let binary_pct = (binary_count as f64 * 100.0) / (total as f64);
    if binary_pct > 95.0 {
        AlphaClassification {
            mode: AlphaModeIr::Mask { cutoff: 0.5 },
            mode_name: "MASK",
            reason: format!(
                "binary alpha: {binary_pct:.1}% of pixels near 0 or 255 (>95%, min_alpha={min_alpha})"
            ),
            drop_alpha_channel: false,
        }
    } else {
        AlphaClassification {
            mode: AlphaModeIr::Blend,
            mode_name: "BLEND",
            reason: format!(
                "smooth alpha: {binary_pct:.1}% of pixels near 0 or 255 (<=95%, min_alpha={min_alpha})"
            ),
            drop_alpha_channel: false,
        }
    }
}

fn has_specular_alpha_variation(rgba: &[u8]) -> bool {
    if rgba.len() < 4 {
        return false;
    }
    let mut min_a = u8::MAX;
    let mut max_a = u8::MIN;
    for px in rgba.as_chunks::<4>().0 {
        let a = px[3];
        if a < min_a {
            min_a = a;
        }
        if a > max_a {
            max_a = a;
        }
        if min_a < 245 && max_a > min_a.saturating_add(10) {
            return true;
        }
    }
    false
}

fn encode_metallic_roughness_png(tex: &TextureIr) -> Result<Vec<u8>, GlbError> {
    let mut buf = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut buf, tex.width, tex.height);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_color(png::ColorType::Rgb);
        let mut rgb = Vec::with_capacity((tex.width * tex.height * 3) as usize);
        for px in tex.rgba8.as_chunks::<4>().0 {
            let a = px[3];
            rgb.push(255);
            rgb.push(255u8.saturating_sub(a));
            rgb.push(a / 2);
        }
        let mut writer = encoder
            .write_header()
            .map_err(|source| GlbError::PngEncode {
                name: format!("{}_mr", tex.name),
                source,
            })?;
        writer
            .write_image_data(&rgb)
            .map_err(|source| GlbError::PngEncode {
                name: format!("{}_mr", tex.name),
                source,
            })?;
    }
    Ok(buf)
}

fn encode_texture_png(tex: &TextureIr, drop_alpha: bool) -> Result<Vec<u8>, GlbError> {
    let mut buf = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut buf, tex.width, tex.height);
        encoder.set_depth(png::BitDepth::Eight);
        if drop_alpha {
            encoder.set_color(png::ColorType::Rgb);
            let mut rgb = Vec::with_capacity((tex.width * tex.height * 3) as usize);
            for px in tex.rgba8.as_chunks::<4>().0 {
                rgb.extend_from_slice(&px[0..3]);
            }
            let mut writer = encoder
                .write_header()
                .map_err(|source| GlbError::PngEncode {
                    name: tex.name.clone(),
                    source,
                })?;
            writer
                .write_image_data(&rgb)
                .map_err(|source| GlbError::PngEncode {
                    name: tex.name.clone(),
                    source,
                })?;
        } else {
            encoder.set_color(png::ColorType::Rgba);
            let mut writer = encoder
                .write_header()
                .map_err(|source| GlbError::PngEncode {
                    name: tex.name.clone(),
                    source,
                })?;
            writer
                .write_image_data(&tex.rgba8)
                .map_err(|source| GlbError::PngEncode {
                    name: tex.name.clone(),
                    source,
                })?;
        }
    }
    Ok(buf)
}

fn align4(buf: &mut Vec<u8>, pad_byte: u8) {
    while !buf.len().is_multiple_of(4) {
        buf.push(pad_byte);
    }
}

fn append_buffer_view(
    bin: &mut Vec<u8>,
    buffer_views: &mut Vec<Value>,
    bytes: &[u8],
    target: Option<u32>,
) -> usize {
    align4(bin, 0);
    let byte_offset = bin.len();
    bin.extend_from_slice(bytes);
    let idx = buffer_views.len();
    let mut bv = Map::new();
    bv.insert("buffer".into(), json!(0));
    bv.insert("byteOffset".into(), json!(byte_offset));
    bv.insert("byteLength".into(), json!(bytes.len()));
    if let Some(t) = target {
        bv.insert("target".into(), json!(t));
    }
    buffer_views.push(Value::Object(bv));
    idx
}

/// Serializes a [`StaticMeshIr`] into a self-contained glTF 2.0 `.glb` byte buffer.
pub fn write_static_mesh_glb(mesh: &StaticMeshIr) -> Result<Vec<u8>, GlbError> {
    if mesh.primitives.is_empty() {
        return Err(GlbError::EmptyMesh(mesh.name.clone()));
    }

    let mut bin: Vec<u8> = Vec::new();
    let mut buffer_views: Vec<Value> = Vec::new();
    let mut accessors: Vec<Value> = Vec::new();
    let mut images: Vec<Value> = Vec::new();
    let mut textures: Vec<Value> = Vec::new();
    let mut materials: Vec<Value> = Vec::new();
    let mut primitives: Vec<Value> = Vec::new();

    // 1. Embed PNG images & textures (dropping alpha channel for OPAQUE textures).
    let mut tex_mr_map: Vec<Option<usize>> = Vec::with_capacity(mesh.textures.len());
    for (tidx, tex) in mesh.textures.iter().enumerate() {
        let all_opaque = mesh
            .materials
            .iter()
            .filter(|m| m.base_color_texture == Some(tidx))
            .all(|m| matches!(m.alpha_mode, AlphaModeIr::Opaque));
        let drop_alpha = all_opaque && classify_texture_alpha(&tex.rgba8).drop_alpha_channel;
        let png_bytes = encode_texture_png(tex, drop_alpha)?;
        let bv_idx = append_buffer_view(&mut bin, &mut buffer_views, &png_bytes, None);
        let img_idx = images.len();
        let tex_snake = to_snake_case_stem(&tex.name);
        images.push(json!({
            "name": tex_snake,
            "bufferView": bv_idx,
            "mimeType": "image/png",
            "extras": { "source_name": tex.name }
        }));
        textures.push(json!({
            "name": tex_snake,
            "sampler": 0,
            "source": img_idx
        }));

        if drop_alpha && has_specular_alpha_variation(&tex.rgba8) {
            let mr_bytes = encode_metallic_roughness_png(tex)?;
            let mr_bv = append_buffer_view(&mut bin, &mut buffer_views, &mr_bytes, None);
            let mr_img_idx = images.len();
            let mr_name = format!("{tex_snake}_mr");
            images.push(json!({
                "name": mr_name,
                "bufferView": mr_bv,
                "mimeType": "image/png"
            }));
            let mr_tex_idx = textures.len();
            textures.push(json!({
                "name": mr_name,
                "sampler": 0,
                "source": mr_img_idx
            }));
            tex_mr_map.push(Some(mr_tex_idx));
        } else {
            tex_mr_map.push(None);
        }
    }

    // 2. Materials.
    for mat in &mesh.materials {
        let mut pbr = Map::new();
        pbr.insert("baseColorFactor".into(), json!(mat.base_color_factor));
        let mr_tex = mat
            .base_color_texture
            .and_then(|ti| tex_mr_map.get(ti).copied().flatten());
        pbr.insert(
            "metallicFactor".into(),
            json!(if mr_tex.is_some() { 1.0 } else { 0.0 }),
        );
        pbr.insert("roughnessFactor".into(), json!(1.0));
        if let Some(tex_idx) = mat.base_color_texture {
            pbr.insert("baseColorTexture".into(), json!({ "index": tex_idx }));
        }
        if let Some(mr_idx) = mr_tex {
            pbr.insert(
                "metallicRoughnessTexture".into(),
                json!({ "index": mr_idx }),
            );
        }
        let mut m = Map::new();
        m.insert("name".into(), json!(to_snake_case(&mat.name)));
        m.insert("extras".into(), json!({ "source_name": mat.name }));
        m.insert("pbrMetallicRoughness".into(), Value::Object(pbr));
        if mat.double_sided {
            m.insert("doubleSided".into(), json!(true));
        }
        match mat.alpha_mode {
            AlphaModeIr::Opaque => {}
            AlphaModeIr::Mask { cutoff } => {
                m.insert("alphaMode".into(), json!("MASK"));
                m.insert("alphaCutoff".into(), json!(cutoff));
            }
            AlphaModeIr::Blend => {
                m.insert("alphaMode".into(), json!("BLEND"));
            }
        }
        materials.push(Value::Object(m));
    }

    // 3. Primitives (geometry buffers & accessors).
    for prim in &mesh.primitives {
        if prim.positions.is_empty() || prim.indices.is_empty() {
            continue;
        }
        let vcount = prim.positions.len();

        // POSITION (required min/max)
        let mut min_p = [f32::INFINITY; 3];
        let mut max_p = [f32::NEG_INFINITY; 3];
        let mut pos_bytes = Vec::with_capacity(vcount * 12);
        for p in &prim.positions {
            for k in 0..3 {
                if p[k] < min_p[k] {
                    min_p[k] = p[k];
                }
                if p[k] > max_p[k] {
                    max_p[k] = p[k];
                }
                pos_bytes.extend_from_slice(&p[k].to_le_bytes());
            }
        }
        let pos_bv = append_buffer_view(
            &mut bin,
            &mut buffer_views,
            &pos_bytes,
            Some(TARGET_ARRAY_BUFFER),
        );
        let pos_acc = accessors.len();
        accessors.push(json!({
            "bufferView": pos_bv,
            "componentType": COMP_FLOAT,
            "count": vcount,
            "type": "VEC3",
            "min": min_p,
            "max": max_p
        }));

        // NORMAL
        let mut nrm_bytes = Vec::with_capacity(vcount * 12);
        for n in &prim.normals {
            for c in n {
                nrm_bytes.extend_from_slice(&c.to_le_bytes());
            }
        }
        let nrm_bv = append_buffer_view(
            &mut bin,
            &mut buffer_views,
            &nrm_bytes,
            Some(TARGET_ARRAY_BUFFER),
        );
        let nrm_acc = accessors.len();
        accessors.push(json!({
            "bufferView": nrm_bv,
            "componentType": COMP_FLOAT,
            "count": vcount,
            "type": "VEC3"
        }));

        let mut attrs = Map::new();
        attrs.insert("POSITION".into(), json!(pos_acc));
        attrs.insert("NORMAL".into(), json!(nrm_acc));

        // Optional TEXCOORD_0 (omitted when a debug mesh such as a navmesh has no UVs).
        if prim.uvs.len() == vcount {
            let mut uv_bytes = Vec::with_capacity(vcount * 8);
            for uv in &prim.uvs {
                uv_bytes.extend_from_slice(&uv[0].to_le_bytes());
                uv_bytes.extend_from_slice(&uv[1].to_le_bytes());
            }
            let uv_bv = append_buffer_view(
                &mut bin,
                &mut buffer_views,
                &uv_bytes,
                Some(TARGET_ARRAY_BUFFER),
            );
            let uv_acc = accessors.len();
            accessors.push(json!({
                "bufferView": uv_bv,
                "componentType": COMP_FLOAT,
                "count": vcount,
                "type": "VEC2"
            }));
            attrs.insert("TEXCOORD_0".into(), json!(uv_acc));
        }

        // Optional TEXCOORD_1 (lightmap UVs)
        if let Some(uvs1) = &prim.uvs1 {
            let mut uv1_bytes = Vec::with_capacity(vcount * 8);
            for uv in uvs1 {
                uv1_bytes.extend_from_slice(&uv[0].to_le_bytes());
                uv1_bytes.extend_from_slice(&uv[1].to_le_bytes());
            }
            let uv1_bv = append_buffer_view(
                &mut bin,
                &mut buffer_views,
                &uv1_bytes,
                Some(TARGET_ARRAY_BUFFER),
            );
            let uv1_acc = accessors.len();
            accessors.push(json!({
                "bufferView": uv1_bv,
                "componentType": COMP_FLOAT,
                "count": vcount,
                "type": "VEC2"
            }));
            attrs.insert("TEXCOORD_1".into(), json!(uv1_acc));
        }

        // Optional COLOR_0 (normalized RGBA8)
        if let Some(colors) = &prim.colors_rgba8 {
            let mut col_bytes = Vec::with_capacity(vcount * 4);
            for c in colors {
                col_bytes.extend_from_slice(c);
            }
            let col_bv = append_buffer_view(
                &mut bin,
                &mut buffer_views,
                &col_bytes,
                Some(TARGET_ARRAY_BUFFER),
            );
            let col_acc = accessors.len();
            accessors.push(json!({
                "bufferView": col_bv,
                "componentType": COMP_UNSIGNED_BYTE,
                "normalized": true,
                "count": vcount,
                "type": "VEC4"
            }));
            attrs.insert("COLOR_0".into(), json!(col_acc));
        }

        // Indices (`UNSIGNED_SHORT` when <= 65535, else `UNSIGNED_INT`)
        let max_idx = prim.indices.iter().copied().max().unwrap_or(0);
        let (idx_comp, idx_bytes) = if max_idx <= u16::MAX as u32 {
            let mut out = Vec::with_capacity(prim.indices.len() * 2);
            for &i in &prim.indices {
                out.extend_from_slice(&(i as u16).to_le_bytes());
            }
            (COMP_UNSIGNED_SHORT, out)
        } else {
            let mut out = Vec::with_capacity(prim.indices.len() * 4);
            for &i in &prim.indices {
                out.extend_from_slice(&i.to_le_bytes());
            }
            (COMP_UNSIGNED_INT, out)
        };
        let idx_bv = append_buffer_view(
            &mut bin,
            &mut buffer_views,
            &idx_bytes,
            Some(TARGET_ELEMENT_ARRAY_BUFFER),
        );
        let idx_acc = accessors.len();
        accessors.push(json!({
            "bufferView": idx_bv,
            "componentType": idx_comp,
            "count": prim.indices.len(),
            "type": "SCALAR"
        }));

        primitives.push(json!({
            "attributes": Value::Object(attrs),
            "indices": idx_acc,
            "material": prim.material_index
        }));
    }

    if primitives.is_empty() {
        return Err(GlbError::EmptyMesh(mesh.name.clone()));
    }

    align4(&mut bin, 0);

    let mut root = Map::new();
    root.insert(
        "asset".into(),
        json!({
            "version": "2.0",
            "generator": "aika-rs"
        }),
    );
    let mesh_snake = to_snake_case(&mesh.name);
    root.insert("scene".into(), json!(0));
    root.insert(
        "scenes".into(),
        json!([{ "name": mesh_snake, "nodes": [0] }]),
    );
    root.insert(
        "nodes".into(),
        json!([{
            "name": mesh_snake,
            "mesh": 0,
            "extras": { "source_name": mesh.name }
        }]),
    );
    root.insert(
        "meshes".into(),
        json!([{
            "name": mesh_snake,
            "primitives": primitives,
            "extras": { "source_name": mesh.name }
        }]),
    );
    root.insert("materials".into(), Value::Array(materials));
    if !textures.is_empty() {
        root.insert(
            "samplers".into(),
            json!([{
                "magFilter": 9729,
                "minFilter": 9987,
                "wrapS": 10497,
                "wrapT": 10497
            }]),
        );
        root.insert("textures".into(), Value::Array(textures));
        root.insert("images".into(), Value::Array(images));
    }
    root.insert("accessors".into(), Value::Array(accessors));
    root.insert("bufferViews".into(), Value::Array(buffer_views));
    root.insert("buffers".into(), json!([{ "byteLength": bin.len() }]));

    let mut json_bytes = serde_json::to_vec(&Value::Object(root))?;
    align4(&mut json_bytes, b' ');

    let total_len = 12 + 8 + json_bytes.len() + 8 + bin.len();
    let mut glb = Vec::with_capacity(total_len);
    glb.extend_from_slice(&GLB_MAGIC.to_le_bytes());
    glb.extend_from_slice(&GLB_VERSION.to_le_bytes());
    glb.extend_from_slice(&(total_len as u32).to_le_bytes());

    glb.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    glb.extend_from_slice(&CHUNK_JSON.to_le_bytes());
    glb.extend_from_slice(&json_bytes);

    glb.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    glb.extend_from_slice(&CHUNK_BIN.to_le_bytes());
    glb.extend_from_slice(&bin);

    Ok(glb)
}

/// Serializes a [`SkinnedCharacterIr`] (or skeleton-only hierarchy when `primitives` is empty)
/// into a self-contained glTF 2.0 `.glb` with `skins`, `JOINTS_0`, `WEIGHTS_0`, and `inverseBindMatrices`.
pub fn write_skinned_character_glb(ch: &SkinnedCharacterIr) -> Result<Vec<u8>, GlbError> {
    if ch.bones.is_empty() {
        return Err(GlbError::EmptyMesh(ch.name.clone()));
    }

    let mut bin: Vec<u8> = Vec::new();
    let mut buffer_views: Vec<Value> = Vec::new();
    let mut accessors: Vec<Value> = Vec::new();
    let mut images: Vec<Value> = Vec::new();
    let mut textures: Vec<Value> = Vec::new();
    let mut materials: Vec<Value> = Vec::new();
    let mut primitives: Vec<Value> = Vec::new();

    // 1. Embed PNG textures (dropping alpha channel for OPAQUE textures).
    let mut tex_mr_map: Vec<Option<usize>> = Vec::with_capacity(ch.textures.len());
    for (tidx, tex) in ch.textures.iter().enumerate() {
        let all_opaque = ch
            .materials
            .iter()
            .filter(|m| m.base_color_texture == Some(tidx))
            .all(|m| matches!(m.alpha_mode, AlphaModeIr::Opaque));
        let drop_alpha = all_opaque && classify_texture_alpha(&tex.rgba8).drop_alpha_channel;
        let png_bytes = encode_texture_png(tex, drop_alpha)?;
        let bv_idx = append_buffer_view(&mut bin, &mut buffer_views, &png_bytes, None);
        let img_idx = images.len();
        let tex_snake = to_snake_case_stem(&tex.name);
        images.push(json!({
            "name": tex_snake,
            "bufferView": bv_idx,
            "mimeType": "image/png",
            "extras": { "source_name": tex.name }
        }));
        textures.push(json!({
            "name": tex_snake,
            "sampler": 0,
            "source": img_idx
        }));

        if drop_alpha && has_specular_alpha_variation(&tex.rgba8) {
            let mr_bytes = encode_metallic_roughness_png(tex)?;
            let mr_bv = append_buffer_view(&mut bin, &mut buffer_views, &mr_bytes, None);
            let mr_img_idx = images.len();
            let mr_name = format!("{tex_snake}_mr");
            images.push(json!({
                "name": mr_name,
                "bufferView": mr_bv,
                "mimeType": "image/png"
            }));
            let mr_tex_idx = textures.len();
            textures.push(json!({
                "name": mr_name,
                "sampler": 0,
                "source": mr_img_idx
            }));
            tex_mr_map.push(Some(mr_tex_idx));
        } else {
            tex_mr_map.push(None);
        }
    }

    // 2. Materials.
    for mat in &ch.materials {
        let mut pbr = Map::new();
        pbr.insert("baseColorFactor".into(), json!(mat.base_color_factor));
        let mr_tex = mat
            .base_color_texture
            .and_then(|ti| tex_mr_map.get(ti).copied().flatten());
        pbr.insert(
            "metallicFactor".into(),
            json!(if mr_tex.is_some() { 1.0 } else { 0.0 }),
        );
        pbr.insert("roughnessFactor".into(), json!(1.0));
        if let Some(tex_idx) = mat.base_color_texture {
            pbr.insert("baseColorTexture".into(), json!({ "index": tex_idx }));
        }
        if let Some(mr_idx) = mr_tex {
            pbr.insert(
                "metallicRoughnessTexture".into(),
                json!({ "index": mr_idx }),
            );
        }
        let mut m = Map::new();
        m.insert("name".into(), json!(to_snake_case(&mat.name)));
        m.insert("extras".into(), json!({ "source_name": mat.name }));
        m.insert("pbrMetallicRoughness".into(), Value::Object(pbr));
        if mat.double_sided {
            m.insert("doubleSided".into(), json!(true));
        }
        match mat.alpha_mode {
            AlphaModeIr::Opaque => {}
            AlphaModeIr::Mask { cutoff } => {
                m.insert("alphaMode".into(), json!("MASK"));
                m.insert("alphaCutoff".into(), json!(cutoff));
            }
            AlphaModeIr::Blend => {
                m.insert("alphaMode".into(), json!("BLEND"));
            }
        }
        materials.push(Value::Object(m));
    }

    // 3. Inverse Bind Matrices accessor (`MAT4`, FLOAT, column-major).
    let mut ibm_bytes = Vec::with_capacity(ch.bones.len() * 64);
    for bone in &ch.bones {
        for f in &bone.inverse_bind_matrix {
            ibm_bytes.extend_from_slice(&f.to_le_bytes());
        }
    }
    let ibm_bv = append_buffer_view(&mut bin, &mut buffer_views, &ibm_bytes, None);
    let ibm_acc = accessors.len();
    accessors.push(json!({
        "bufferView": ibm_bv,
        "componentType": COMP_FLOAT,
        "count": ch.bones.len(),
        "type": "MAT4"
    }));

    // 4. Skinned primitives.
    let use_u8_joints = ch.bones.len() <= 256;
    let mut extra_meshes: Vec<(String, Value, usize)> = Vec::new();
    for prim in &ch.primitives {
        if prim.positions.is_empty() || prim.indices.is_empty() {
            continue;
        }
        let vcount = prim.positions.len();

        // POSITION
        let mut min_p = [f32::INFINITY; 3];
        let mut max_p = [f32::NEG_INFINITY; 3];
        let mut pos_bytes = Vec::with_capacity(vcount * 12);
        for p in &prim.positions {
            for k in 0..3 {
                if p[k] < min_p[k] {
                    min_p[k] = p[k];
                }
                if p[k] > max_p[k] {
                    max_p[k] = p[k];
                }
                pos_bytes.extend_from_slice(&p[k].to_le_bytes());
            }
        }
        let pos_bv = append_buffer_view(
            &mut bin,
            &mut buffer_views,
            &pos_bytes,
            Some(TARGET_ARRAY_BUFFER),
        );
        let pos_acc = accessors.len();
        accessors.push(json!({
            "bufferView": pos_bv,
            "componentType": COMP_FLOAT,
            "count": vcount,
            "type": "VEC3",
            "min": min_p,
            "max": max_p
        }));

        // NORMAL
        let mut nrm_bytes = Vec::with_capacity(vcount * 12);
        for n in &prim.normals {
            for c in n {
                nrm_bytes.extend_from_slice(&c.to_le_bytes());
            }
        }
        let nrm_bv = append_buffer_view(
            &mut bin,
            &mut buffer_views,
            &nrm_bytes,
            Some(TARGET_ARRAY_BUFFER),
        );
        let nrm_acc = accessors.len();
        accessors.push(json!({
            "bufferView": nrm_bv,
            "componentType": COMP_FLOAT,
            "count": vcount,
            "type": "VEC3"
        }));

        // TEXCOORD_0
        let mut uv_bytes = Vec::with_capacity(vcount * 8);
        for uv in &prim.uvs {
            uv_bytes.extend_from_slice(&uv[0].to_le_bytes());
            uv_bytes.extend_from_slice(&uv[1].to_le_bytes());
        }
        let uv_bv = append_buffer_view(
            &mut bin,
            &mut buffer_views,
            &uv_bytes,
            Some(TARGET_ARRAY_BUFFER),
        );
        let uv_acc = accessors.len();
        accessors.push(json!({
            "bufferView": uv_bv,
            "componentType": COMP_FLOAT,
            "count": vcount,
            "type": "VEC2"
        }));

        // JOINTS_0
        let (j_comp, j_bytes) = if use_u8_joints {
            let mut out = Vec::with_capacity(vcount * 4);
            for j in &prim.joints {
                out.extend_from_slice(&[j[0] as u8, j[1] as u8, j[2] as u8, j[3] as u8]);
            }
            (COMP_UNSIGNED_BYTE, out)
        } else {
            let mut out = Vec::with_capacity(vcount * 8);
            for j in &prim.joints {
                for &x in j {
                    out.extend_from_slice(&x.to_le_bytes());
                }
            }
            (COMP_UNSIGNED_SHORT, out)
        };
        let j_bv = append_buffer_view(
            &mut bin,
            &mut buffer_views,
            &j_bytes,
            Some(TARGET_ARRAY_BUFFER),
        );
        let j_acc = accessors.len();
        accessors.push(json!({
            "bufferView": j_bv,
            "componentType": j_comp,
            "count": vcount,
            "type": "VEC4"
        }));

        // WEIGHTS_0
        let mut w_bytes = Vec::with_capacity(vcount * 16);
        for w in &prim.weights {
            for c in w {
                w_bytes.extend_from_slice(&c.to_le_bytes());
            }
        }
        let w_bv = append_buffer_view(
            &mut bin,
            &mut buffer_views,
            &w_bytes,
            Some(TARGET_ARRAY_BUFFER),
        );
        let w_acc = accessors.len();
        accessors.push(json!({
            "bufferView": w_bv,
            "componentType": COMP_FLOAT,
            "count": vcount,
            "type": "VEC4"
        }));

        // Indices
        let max_idx = prim.indices.iter().copied().max().unwrap_or(0);
        let (idx_comp, idx_bytes) = if max_idx <= u16::MAX as u32 {
            let mut out = Vec::with_capacity(prim.indices.len() * 2);
            for &i in &prim.indices {
                out.extend_from_slice(&(i as u16).to_le_bytes());
            }
            (COMP_UNSIGNED_SHORT, out)
        } else {
            let mut out = Vec::with_capacity(prim.indices.len() * 4);
            for &i in &prim.indices {
                out.extend_from_slice(&i.to_le_bytes());
            }
            (COMP_UNSIGNED_INT, out)
        };
        let idx_bv = append_buffer_view(
            &mut bin,
            &mut buffer_views,
            &idx_bytes,
            Some(TARGET_ELEMENT_ARRAY_BUFFER),
        );
        let idx_acc = accessors.len();
        accessors.push(json!({
            "bufferView": idx_bv,
            "componentType": idx_comp,
            "count": prim.indices.len(),
            "type": "SCALAR"
        }));

        let prim_json = json!({
            "attributes": {
                "POSITION": pos_acc,
                "NORMAL": nrm_acc,
                "TEXCOORD_0": uv_acc,
                "JOINTS_0": j_acc,
                "WEIGHTS_0": w_acc
            },
            "indices": idx_acc,
            "material": prim.material_index
        });
        if let Some(part_ibms) = &prim.inverse_bind_matrices {
            let mut p_ibm_bytes = Vec::with_capacity(part_ibms.len() * 64);
            for m in part_ibms {
                for f in m {
                    p_ibm_bytes.extend_from_slice(&f.to_le_bytes());
                }
            }
            let p_ibm_bv = append_buffer_view(&mut bin, &mut buffer_views, &p_ibm_bytes, None);
            let p_ibm_acc = accessors.len();
            accessors.push(json!({
                "bufferView": p_ibm_bv,
                "componentType": COMP_FLOAT,
                "count": part_ibms.len(),
                "type": "MAT4"
            }));
            extra_meshes.push((prim.name.clone(), prim_json, p_ibm_acc));
        } else {
            primitives.push(prim_json);
        }
    }

    // 5. Scene node hierarchy:
    //    Per glTF 2.0 spec §3.7.3.1, skinned mesh nodes are placed at scene root alongside
    //    the skeleton root joint(s) so parent transforms cannot conflict with skinning.
    let has_base_mesh = !primitives.is_empty();
    let has_any_mesh = has_base_mesh || !extra_meshes.is_empty();
    let mesh_node_count = (if has_base_mesh { 1usize } else { 0usize }) + extra_meshes.len();
    let joint_base = mesh_node_count;

    let mut children_by_bone: Vec<Vec<usize>> = vec![Vec::new(); ch.bones.len()];
    let mut root_bones: Vec<usize> = Vec::new();
    for (i, b) in ch.bones.iter().enumerate() {
        if let Some(p) = b.parent_index {
            children_by_bone[p].push(joint_base + i);
        } else {
            root_bones.push(joint_base + i);
        }
    }

    let mut scene_roots = Vec::new();
    for m_idx in 0..mesh_node_count {
        scene_roots.push(m_idx);
    }
    scene_roots.extend_from_slice(&root_bones);

    let mut nodes: Vec<Value> = Vec::with_capacity(joint_base + ch.bones.len());
    let mut gltf_meshes: Vec<Value> = Vec::with_capacity(mesh_node_count);
    let mut gltf_skins: Vec<Value> = Vec::with_capacity(mesh_node_count);
    let joint_indices: Vec<usize> = (0..ch.bones.len()).map(|i| joint_base + i).collect();
    let skeleton_root = root_bones.first().copied().unwrap_or(joint_base);

    let ch_snake = to_snake_case(&ch.name);
    if has_base_mesh {
        let idx = gltf_meshes.len();
        nodes.push(json!({
            "name": ch_snake,
            "mesh": idx,
            "skin": idx,
            "extras": { "source_name": ch.name }
        }));
        gltf_meshes.push(json!({
            "name": ch_snake,
            "primitives": primitives,
            "extras": { "source_name": ch.name }
        }));
        gltf_skins.push(json!({
            "name": format!("{ch_snake}_armature"),
            "inverseBindMatrices": ibm_acc,
            "joints": joint_indices,
            "skeleton": skeleton_root,
            "extras": { "source_name": format!("{}_armature", ch.name) }
        }));
    }
    for (part_name, prim_json, p_ibm_acc) in extra_meshes {
        let idx = gltf_meshes.len();
        let part_snake = to_snake_case(&part_name);
        nodes.push(json!({
            "name": part_snake,
            "mesh": idx,
            "skin": idx,
            "extras": { "source_name": part_name }
        }));
        gltf_meshes.push(json!({
            "name": part_snake,
            "primitives": [prim_json],
            "extras": { "source_name": part_name }
        }));
        gltf_skins.push(json!({
            "name": format!("{part_snake}_armature"),
            "inverseBindMatrices": p_ibm_acc,
            "joints": joint_indices,
            "skeleton": skeleton_root,
            "extras": { "source_name": format!("{part_name}_armature") }
        }));
    }
    for (i, b) in ch.bones.iter().enumerate() {
        nodes.push(bone_to_node_json(b, &children_by_bone[i]));
    }

    align4(&mut bin, 0);

    let mut root = Map::new();
    root.insert(
        "asset".into(),
        json!({
            "version": "2.0",
            "generator": "aika-rs"
        }),
    );
    root.insert("scene".into(), json!(0));
    root.insert(
        "scenes".into(),
        json!([{ "name": ch_snake, "nodes": scene_roots }]),
    );
    root.insert("nodes".into(), Value::Array(nodes));
    if has_any_mesh {
        root.insert("meshes".into(), Value::Array(gltf_meshes));
        root.insert("skins".into(), Value::Array(gltf_skins));
        root.insert("materials".into(), Value::Array(materials));
        if !textures.is_empty() {
            root.insert(
                "samplers".into(),
                json!([{
                    "magFilter": 9729,
                    "minFilter": 9987,
                    "wrapS": 10497,
                    "wrapT": 10497
                }]),
            );
            root.insert("textures".into(), Value::Array(textures));
            root.insert("images".into(), Value::Array(images));
        }
    }

    // 6. Optional glTF 2.0 animations (each clip shares one time accessor across its bone channels).
    if !ch.animations.is_empty() {
        let mut gltf_anims: Vec<Value> = Vec::with_capacity(ch.animations.len());
        for clip in &ch.animations {
            if clip.timestamps.is_empty() || clip.channels.is_empty() {
                continue;
            }
            let nframes = clip.timestamps.len();
            let min_t = clip.timestamps.first().copied().unwrap_or(0.0);
            let max_t = clip.timestamps.last().copied().unwrap_or(0.0);

            let mut t_bytes = Vec::with_capacity(nframes * 4);
            for &t in &clip.timestamps {
                t_bytes.extend_from_slice(&t.to_le_bytes());
            }
            let t_bv = append_buffer_view(&mut bin, &mut buffer_views, &t_bytes, None);
            let t_acc = accessors.len();
            accessors.push(json!({
                "bufferView": t_bv,
                "componentType": COMP_FLOAT,
                "count": nframes,
                "type": "SCALAR",
                "min": [min_t],
                "max": [max_t]
            }));

            let mut samplers: Vec<Value> = Vec::new();
            let mut channels: Vec<Value> = Vec::new();

            for ch_track in &clip.channels {
                if ch_track.bone_index >= ch.bones.len() {
                    continue;
                }
                let target_node = joint_base + ch_track.bone_index;

                // Translation channel
                let mut tr_bytes = Vec::with_capacity(nframes * 12);
                for tr in &ch_track.translations {
                    for c in tr {
                        tr_bytes.extend_from_slice(&c.to_le_bytes());
                    }
                }
                let tr_bv = append_buffer_view(&mut bin, &mut buffer_views, &tr_bytes, None);
                let tr_acc = accessors.len();
                accessors.push(json!({
                    "bufferView": tr_bv,
                    "componentType": COMP_FLOAT,
                    "count": nframes,
                    "type": "VEC3"
                }));
                let tr_sampler = samplers.len();
                samplers.push(json!({
                    "input": t_acc,
                    "interpolation": "LINEAR",
                    "output": tr_acc
                }));
                channels.push(json!({
                    "sampler": tr_sampler,
                    "target": { "node": target_node, "path": "translation" }
                }));

                // Rotation channel
                let mut rot_bytes = Vec::with_capacity(nframes * 16);
                for r in &ch_track.rotations_xyzw {
                    for c in r {
                        rot_bytes.extend_from_slice(&c.to_le_bytes());
                    }
                }
                let rot_bv = append_buffer_view(&mut bin, &mut buffer_views, &rot_bytes, None);
                let rot_acc = accessors.len();
                accessors.push(json!({
                    "bufferView": rot_bv,
                    "componentType": COMP_FLOAT,
                    "count": nframes,
                    "type": "VEC4"
                }));
                let rot_sampler = samplers.len();
                samplers.push(json!({
                    "input": t_acc,
                    "interpolation": "LINEAR",
                    "output": rot_acc
                }));
                channels.push(json!({
                    "sampler": rot_sampler,
                    "target": { "node": target_node, "path": "rotation" }
                }));

                // Optional scale channel (v3 clips)
                if let Some(scales) = &ch_track.scales {
                    let mut sc_bytes = Vec::with_capacity(nframes * 12);
                    for s in scales {
                        for c in s {
                            sc_bytes.extend_from_slice(&c.to_le_bytes());
                        }
                    }
                    let sc_bv = append_buffer_view(&mut bin, &mut buffer_views, &sc_bytes, None);
                    let sc_acc = accessors.len();
                    accessors.push(json!({
                        "bufferView": sc_bv,
                        "componentType": COMP_FLOAT,
                        "count": nframes,
                        "type": "VEC3"
                    }));
                    let sc_sampler = samplers.len();
                    samplers.push(json!({
                        "input": t_acc,
                        "interpolation": "LINEAR",
                        "output": sc_acc
                    }));
                    channels.push(json!({
                        "sampler": sc_sampler,
                        "target": { "node": target_node, "path": "scale" }
                    }));
                }
            }

            let mut anim_obj = Map::new();
            anim_obj.insert("name".into(), json!(to_snake_case(&clip.name)));
            anim_obj.insert("samplers".into(), Value::Array(samplers));
            anim_obj.insert("channels".into(), Value::Array(channels));
            let mut anim_extras = Map::new();
            anim_extras.insert("source_name".into(), json!(clip.name));
            if !clip.events.is_empty() || !clip.trail_windows.is_empty() {
                anim_extras.insert("source_stem".into(), json!(clip.source_stem));
                anim_extras.insert("source_version".into(), json!(clip.source_version));
                anim_extras.insert("fps".into(), json!(clip.fps));
            }
            if !clip.events.is_empty() {
                let ev_json: Vec<Value> = clip
                    .events
                    .iter()
                    .map(|e| json!({ "frame": e.frame, "time_sec": e.time_sec, "flags": e.flags }))
                    .collect();
                anim_extras.insert("events".into(), Value::Array(ev_json));
            }
            if !clip.trail_windows.is_empty() {
                let tw_json: Vec<Value> = clip
                    .trail_windows
                    .iter()
                    .map(|tw| {
                        json!({
                            "slot": tw.slot,
                            "trail0_start": tw.trail0_start,
                            "trail1_start": tw.trail1_start,
                            "trail0_end": tw.trail0_end,
                            "trail1_end": tw.trail1_end
                        })
                    })
                    .collect();
                anim_extras.insert("trail_windows".into(), Value::Array(tw_json));
            }
            anim_obj.insert("extras".into(), Value::Object(anim_extras));
            gltf_anims.push(Value::Object(anim_obj));
        }
        if !gltf_anims.is_empty() {
            root.insert("animations".into(), Value::Array(gltf_anims));
        }
    }

    // Re-align BIN buffer after appending animation accessors.
    align4(&mut bin, 0);
    root.insert("accessors".into(), Value::Array(accessors));
    root.insert("bufferViews".into(), Value::Array(buffer_views));
    root.insert("buffers".into(), json!([{ "byteLength": bin.len() }]));

    let mut json_bytes = serde_json::to_vec(&Value::Object(root))?;
    align4(&mut json_bytes, b' ');

    let total_len = 12 + 8 + json_bytes.len() + 8 + bin.len();
    let mut glb = Vec::with_capacity(total_len);
    glb.extend_from_slice(&GLB_MAGIC.to_le_bytes());
    glb.extend_from_slice(&GLB_VERSION.to_le_bytes());
    glb.extend_from_slice(&(total_len as u32).to_le_bytes());

    glb.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    glb.extend_from_slice(&CHUNK_JSON.to_le_bytes());
    glb.extend_from_slice(&json_bytes);

    glb.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    glb.extend_from_slice(&CHUNK_BIN.to_le_bytes());
    glb.extend_from_slice(&bin);

    Ok(glb)
}

fn bone_to_node_json(bone: &BoneIr, children: &[usize]) -> Value {
    let mut obj = Map::new();
    obj.insert("name".into(), json!(to_snake_case(&bone.name)));
    obj.insert("extras".into(), json!({ "source_name": bone.name }));
    obj.insert("translation".into(), json!(bone.local_translation));
    obj.insert("rotation".into(), json!(bone.local_rotation_xyzw));
    obj.insert("scale".into(), json!(bone.local_scale));
    if !children.is_empty() {
        obj.insert("children".into(), json!(children));
    }
    Value::Object(obj)
}

/// Serializes a multi-mesh [`SceneIr`] (e.g. terrain + instanced `.MS3` objects)
/// into a self-contained glTF 2.0 Binary (`.glb`) using glTF node instancing.
pub fn write_scene_glb(scene: &SceneIr) -> Result<Vec<u8>, GlbError> {
    let mut bin: Vec<u8> = Vec::new();
    let mut buffer_views: Vec<Value> = Vec::new();
    let mut accessors: Vec<Value> = Vec::new();
    let mut images: Vec<Value> = Vec::new();
    let mut textures: Vec<Value> = Vec::new();
    let mut materials: Vec<Value> = Vec::new();

    // 1. Embed PNG images (stripping alpha channel for OPAQUE textures).
    let mut tex_mr_map: Vec<Option<usize>> = Vec::with_capacity(scene.textures.len());
    for (ti, tex) in scene.textures.iter().enumerate() {
        let all_opaque = scene
            .materials
            .iter()
            .filter(|m| m.base_color_texture == Some(ti))
            .all(|m| matches!(m.alpha_mode, AlphaModeIr::Opaque));
        let drop_alpha = all_opaque && classify_texture_alpha(&tex.rgba8).drop_alpha_channel;
        let png_bytes = encode_texture_png(tex, drop_alpha)?;
        let bv = append_buffer_view(&mut bin, &mut buffer_views, &png_bytes, None);
        let img_idx = images.len();
        let tex_snake = to_snake_case_stem(&tex.name);
        images.push(json!({
            "name": tex_snake,
            "mimeType": "image/png",
            "bufferView": bv,
            "extras": { "source_name": tex.name }
        }));
        textures.push(json!({
            "name": tex_snake,
            "sampler": 0,
            "source": img_idx
        }));

        if drop_alpha && has_specular_alpha_variation(&tex.rgba8) {
            let mr_bytes = encode_metallic_roughness_png(tex)?;
            let mr_bv = append_buffer_view(&mut bin, &mut buffer_views, &mr_bytes, None);
            let mr_img_idx = images.len();
            let mr_name = format!("{tex_snake}_mr");
            images.push(json!({
                "name": mr_name,
                "mimeType": "image/png",
                "bufferView": mr_bv
            }));
            let mr_tex_idx = textures.len();
            textures.push(json!({
                "name": mr_name,
                "sampler": 0,
                "source": mr_img_idx
            }));
            tex_mr_map.push(Some(mr_tex_idx));
        } else {
            tex_mr_map.push(None);
        }
    }

    // 2. Materials.
    for mat in &scene.materials {
        let mut pbr = Map::new();
        pbr.insert("baseColorFactor".into(), json!(mat.base_color_factor));
        let mr_tex = mat
            .base_color_texture
            .and_then(|ti| tex_mr_map.get(ti).copied().flatten());
        pbr.insert(
            "metallicFactor".into(),
            json!(if mr_tex.is_some() { 1.0 } else { 0.0 }),
        );
        pbr.insert("roughnessFactor".into(), json!(1.0));
        if let Some(ti) = mat.base_color_texture {
            pbr.insert("baseColorTexture".into(), json!({ "index": ti }));
        }
        if let Some(mr_idx) = mr_tex {
            pbr.insert(
                "metallicRoughnessTexture".into(),
                json!({ "index": mr_idx }),
            );
        }
        let mut m = Map::new();
        m.insert("name".into(), json!(to_snake_case(&mat.name)));
        m.insert("extras".into(), json!({ "source_name": mat.name }));
        m.insert("pbrMetallicRoughness".into(), Value::Object(pbr));
        if mat.double_sided {
            m.insert("doubleSided".into(), json!(true));
        }
        match mat.alpha_mode {
            AlphaModeIr::Opaque => {}
            AlphaModeIr::Mask { cutoff } => {
                m.insert("alphaMode".into(), json!("MASK"));
                m.insert("alphaCutoff".into(), json!(cutoff));
            }
            AlphaModeIr::Blend => {
                m.insert("alphaMode".into(), json!("BLEND"));
            }
        }
        materials.push(Value::Object(m));
    }

    // 3. Meshes (each unique mesh emitted once; referenced by 1..N nodes).
    let mut gltf_meshes: Vec<Value> = Vec::with_capacity(scene.meshes.len());
    let mut mesh_remap: Vec<Option<usize>> = vec![None; scene.meshes.len()];
    for (mi, (mname, prims)) in scene.meshes.iter().enumerate() {
        let mut gltf_prims: Vec<Value> = Vec::new();
        for prim in prims {
            if prim.positions.is_empty() || prim.indices.is_empty() {
                continue;
            }
            let vcount = prim.positions.len();
            let mut min_p = [f32::INFINITY; 3];
            let mut max_p = [f32::NEG_INFINITY; 3];
            let mut pos_bytes = Vec::with_capacity(vcount * 12);
            for p in &prim.positions {
                for k in 0..3 {
                    if p[k] < min_p[k] {
                        min_p[k] = p[k];
                    }
                    if p[k] > max_p[k] {
                        max_p[k] = p[k];
                    }
                    pos_bytes.extend_from_slice(&p[k].to_le_bytes());
                }
            }
            let pos_bv = append_buffer_view(
                &mut bin,
                &mut buffer_views,
                &pos_bytes,
                Some(TARGET_ARRAY_BUFFER),
            );
            let pos_acc = accessors.len();
            accessors.push(json!({
                "bufferView": pos_bv,
                "componentType": COMP_FLOAT,
                "count": vcount,
                "type": "VEC3",
                "min": min_p,
                "max": max_p
            }));

            let mut nrm_bytes = Vec::with_capacity(vcount * 12);
            for n in &prim.normals {
                for c in n {
                    nrm_bytes.extend_from_slice(&c.to_le_bytes());
                }
            }
            let nrm_bv = append_buffer_view(
                &mut bin,
                &mut buffer_views,
                &nrm_bytes,
                Some(TARGET_ARRAY_BUFFER),
            );
            let nrm_acc = accessors.len();
            accessors.push(json!({
                "bufferView": nrm_bv,
                "componentType": COMP_FLOAT,
                "count": vcount,
                "type": "VEC3"
            }));

            let mut attrs = Map::new();
            attrs.insert("POSITION".into(), json!(pos_acc));
            attrs.insert("NORMAL".into(), json!(nrm_acc));

            if prim.uvs.len() == vcount {
                let mut uv_bytes = Vec::with_capacity(vcount * 8);
                for uv in &prim.uvs {
                    uv_bytes.extend_from_slice(&uv[0].to_le_bytes());
                    uv_bytes.extend_from_slice(&uv[1].to_le_bytes());
                }
                let uv_bv = append_buffer_view(
                    &mut bin,
                    &mut buffer_views,
                    &uv_bytes,
                    Some(TARGET_ARRAY_BUFFER),
                );
                let uv_acc = accessors.len();
                accessors.push(json!({
                    "bufferView": uv_bv,
                    "componentType": COMP_FLOAT,
                    "count": vcount,
                    "type": "VEC2"
                }));
                attrs.insert("TEXCOORD_0".into(), json!(uv_acc));
            }

            if let Some(colors) = &prim.colors_rgba8 {
                if colors.len() == vcount {
                    let mut col_bytes = Vec::with_capacity(vcount * 4);
                    for c in colors {
                        col_bytes.extend_from_slice(c);
                    }
                    let col_bv = append_buffer_view(
                        &mut bin,
                        &mut buffer_views,
                        &col_bytes,
                        Some(TARGET_ARRAY_BUFFER),
                    );
                    let col_acc = accessors.len();
                    accessors.push(json!({
                        "bufferView": col_bv,
                        "componentType": COMP_UNSIGNED_BYTE,
                        "normalized": true,
                        "count": vcount,
                        "type": "VEC4"
                    }));
                    attrs.insert("COLOR_0".into(), json!(col_acc));
                }
            }

            let max_idx = prim.indices.iter().copied().max().unwrap_or(0);
            let (idx_comp, idx_bytes) = if max_idx <= u16::MAX as u32 {
                let mut out = Vec::with_capacity(prim.indices.len() * 2);
                for &i in &prim.indices {
                    out.extend_from_slice(&(i as u16).to_le_bytes());
                }
                (COMP_UNSIGNED_SHORT, out)
            } else {
                let mut out = Vec::with_capacity(prim.indices.len() * 4);
                for &i in &prim.indices {
                    out.extend_from_slice(&i.to_le_bytes());
                }
                (COMP_UNSIGNED_INT, out)
            };
            let idx_bv = append_buffer_view(
                &mut bin,
                &mut buffer_views,
                &idx_bytes,
                Some(TARGET_ELEMENT_ARRAY_BUFFER),
            );
            let idx_acc = accessors.len();
            accessors.push(json!({
                "bufferView": idx_bv,
                "componentType": idx_comp,
                "count": prim.indices.len(),
                "type": "SCALAR"
            }));

            gltf_prims.push(json!({
                "attributes": Value::Object(attrs),
                "indices": idx_acc,
                "material": prim.material_index
            }));
        }
        if !gltf_prims.is_empty() {
            let new_idx = gltf_meshes.len();
            mesh_remap[mi] = Some(new_idx);
            gltf_meshes.push(json!({
                "name": to_snake_case(mname),
                "primitives": gltf_prims,
                "extras": { "source_name": mname }
            }));
        }
    }

    // 4. Scene nodes (instancing shared meshes via `mesh` index).
    let mut nodes: Vec<Value> = Vec::with_capacity(scene.nodes.len());
    let mut root_indices: Vec<usize> = Vec::with_capacity(scene.nodes.len());
    for nd in &scene.nodes {
        let Some(mapped_mesh) = mesh_remap.get(nd.mesh_index).and_then(|x| *x) else {
            continue;
        };
        let mut obj = Map::new();
        obj.insert("name".into(), json!(to_snake_case(&nd.name)));
        obj.insert("extras".into(), json!({ "source_name": nd.name }));
        obj.insert("mesh".into(), json!(mapped_mesh));
        if nd.translation != [0.0, 0.0, 0.0] {
            obj.insert("translation".into(), json!(nd.translation));
        }
        if nd.rotation_xyzw != [0.0, 0.0, 0.0, 1.0] {
            obj.insert("rotation".into(), json!(nd.rotation_xyzw));
        }
        if nd.scale != [1.0, 1.0, 1.0] {
            obj.insert("scale".into(), json!(nd.scale));
        }
        root_indices.push(nodes.len());
        nodes.push(Value::Object(obj));
    }

    align4(&mut bin, 0);

    let mut root = Map::new();
    root.insert(
        "asset".into(),
        json!({
            "version": "2.0",
            "generator": "aika-rs"
        }),
    );
    root.insert("scene".into(), json!(0));
    root.insert(
        "scenes".into(),
        json!([{ "name": to_snake_case(&scene.name), "nodes": root_indices }]),
    );
    root.insert("nodes".into(), Value::Array(nodes));
    if !gltf_meshes.is_empty() {
        root.insert("meshes".into(), Value::Array(gltf_meshes));
    }
    if !materials.is_empty() {
        root.insert("materials".into(), Value::Array(materials));
    }
    if !textures.is_empty() {
        root.insert(
            "samplers".into(),
            json!([{
                "magFilter": 9729,
                "minFilter": 9987,
                "wrapS": 10497,
                "wrapT": 10497
            }]),
        );
        root.insert("textures".into(), Value::Array(textures));
        root.insert("images".into(), Value::Array(images));
    }
    root.insert("accessors".into(), Value::Array(accessors));
    root.insert("bufferViews".into(), Value::Array(buffer_views));
    root.insert("buffers".into(), json!([{ "byteLength": bin.len() }]));

    let mut json_bytes = serde_json::to_vec(&Value::Object(root))?;
    align4(&mut json_bytes, b' ');

    let total_len = 12 + 8 + json_bytes.len() + 8 + bin.len();
    let mut glb = Vec::with_capacity(total_len);
    glb.extend_from_slice(&GLB_MAGIC.to_le_bytes());
    glb.extend_from_slice(&GLB_VERSION.to_le_bytes());
    glb.extend_from_slice(&(total_len as u32).to_le_bytes());

    glb.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    glb.extend_from_slice(&CHUNK_JSON.to_le_bytes());
    glb.extend_from_slice(&json_bytes);

    glb.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    glb.extend_from_slice(&CHUNK_BIN.to_le_bytes());
    glb.extend_from_slice(&bin);

    Ok(glb)
}

#[cfg(test)]
mod tests {
    use super::*;
    use aika_ir::{MaterialIr, MeshPrimitiveIr};

    #[test]
    fn writes_valid_glb_with_embedded_png_and_aligned_chunks() {
        let mesh = StaticMeshIr {
            name: "unit_quad".into(),
            primitives: vec![MeshPrimitiveIr {
                positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
                normals: vec![[0.0, 0.0, 1.0]; 3],
                uvs: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
                uvs1: None,
                colors_rgba8: Some(vec![[255, 255, 255, 255]; 3]),
                indices: vec![0, 1, 2],
                material_index: 0,
            }],
            materials: vec![MaterialIr {
                name: "mat0".into(),
                base_color_factor: [1.0, 1.0, 1.0, 1.0],
                base_color_texture: Some(0),
                alpha_mode: AlphaModeIr::Opaque,
                double_sided: false,
                unresolved_texture: None,
            }],
            textures: vec![TextureIr {
                name: "tex0".into(),
                width: 2,
                height: 2,
                rgba8: vec![255u8; 16],
            }],
        };

        let glb = write_static_mesh_glb(&mesh).expect("write glb");
        assert_eq!(&glb[0..4], b"glTF");
        assert_eq!(u32::from_le_bytes([glb[4], glb[5], glb[6], glb[7]]), 2);
        let total = u32::from_le_bytes([glb[8], glb[9], glb[10], glb[11]]) as usize;
        assert_eq!(total, glb.len());

        let json_len = u32::from_le_bytes([glb[12], glb[13], glb[14], glb[15]]) as usize;
        assert_eq!(&glb[16..20], b"JSON");
        assert_eq!(json_len % 4, 0);
        let parsed: Value = serde_json::from_slice(&glb[20..20 + json_len]).expect("valid json");
        assert_eq!(parsed["asset"]["version"], "2.0");
        assert_eq!(parsed["images"][0]["mimeType"], "image/png");
        assert_eq!(
            parsed["meshes"][0]["primitives"][0]["attributes"]["COLOR_0"],
            3
        );
    }

    #[test]
    fn classifies_alpha_histogram_and_drops_alpha_channel_for_opaque() {
        // 1. OPAQUE: all pixels alpha >= 250 -> OPAQUE and embedded PNG uses RGB (color_type=2).
        let mut opaque_rgba = Vec::new();
        for i in 0..100u8 {
            opaque_rgba.extend_from_slice(&[120, 140, 160, 250 + (i % 6)]);
        }
        let c_op = classify_texture_alpha(&opaque_rgba);
        assert_eq!(c_op.mode, AlphaModeIr::Opaque);
        assert_eq!(c_op.mode_name, "OPAQUE");
        assert!(c_op.drop_alpha_channel);

        // 2. MASK: 98% of pixels at 0 or 255, 2% soft fringe -> MASK(0.5), RGBA PNG (color_type=6).
        let mut mask_rgba = Vec::new();
        for i in 0..100 {
            let a = if i < 49 {
                0
            } else if i < 98 {
                255
            } else {
                128
            };
            mask_rgba.extend_from_slice(&[200, 180, 100, a]);
        }
        let c_mask = classify_texture_alpha(&mask_rgba);
        assert_eq!(c_mask.mode, AlphaModeIr::Mask { cutoff: 0.5 });
        assert_eq!(c_mask.mode_name, "MASK");
        assert!(!c_mask.drop_alpha_channel);

        // 3. BLEND: 30% semi-transparent pixels (<=95% binary) -> BLEND, RGBA PNG (color_type=6).
        let mut blend_rgba = Vec::new();
        for i in 0..100 {
            let a = if i < 70 { 255 } else { 128 };
            blend_rgba.extend_from_slice(&[50, 200, 220, a]);
        }
        let c_blend = classify_texture_alpha(&blend_rgba);
        assert_eq!(c_blend.mode, AlphaModeIr::Blend);
        assert_eq!(c_blend.mode_name, "BLEND");
        assert!(!c_blend.drop_alpha_channel);

        // 4. A low-alpha channel is not an opacity mask (max < 128) -> OPAQUE.
        let mut gloss_rgba = Vec::new();
        for i in 0..100u8 {
            gloss_rgba.extend_from_slice(&[90, 80, 70, i % 20]);
        }
        let c_gloss = classify_texture_alpha(&gloss_rgba);
        assert_eq!(c_gloss.mode, AlphaModeIr::Opaque);
        assert_eq!(c_gloss.mode_name, "OPAQUE");
        assert!(c_gloss.drop_alpha_channel);

        // Verify GLB embedded PNG color_type (IHDR byte 25: 2 = RGB, 6 = RGBA) and material JSON.
        let extract_png_color_type = |rgba: Vec<u8>, mode: AlphaModeIr| -> (u8, Value) {
            let mesh = StaticMeshIr {
                name: "alpha_test".into(),
                primitives: vec![MeshPrimitiveIr {
                    positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
                    normals: vec![[0.0, 0.0, 1.0]; 3],
                    uvs: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
                    uvs1: None,
                    colors_rgba8: None,
                    indices: vec![0, 1, 2],
                    material_index: 0,
                }],
                materials: vec![MaterialIr {
                    name: "m".into(),
                    base_color_factor: [1.0, 1.0, 1.0, 1.0],
                    base_color_texture: Some(0),
                    alpha_mode: mode,
                    double_sided: false,
                    unresolved_texture: None,
                }],
                textures: vec![TextureIr {
                    name: "t".into(),
                    width: 10,
                    height: 10,
                    rgba8: rgba,
                }],
            };
            let glb = write_static_mesh_glb(&mesh).expect("write glb");
            let jlen = u32::from_le_bytes([glb[12], glb[13], glb[14], glb[15]]) as usize;
            let json: Value = serde_json::from_slice(&glb[20..20 + jlen]).expect("json");
            let bin_off = 20 + jlen + 8;
            let bv = &json["bufferViews"][0];
            let off = bv["byteOffset"].as_u64().expect("off") as usize;
            let len = bv["byteLength"].as_u64().expect("len") as usize;
            let png_bytes = &glb[bin_off + off..bin_off + off + len];
            assert_eq!(&png_bytes[0..8], b"\x89PNG\r\n\x1a\n");
            // PNG IHDR chunk starts at offset 8: 4B len, 4B "IHDR", 4B w, 4B h, 1B depth, 1B color_type (@25).
            (png_bytes[25], json)
        };

        let (ct_op, j_op) = extract_png_color_type(opaque_rgba, c_op.mode);
        assert_eq!(ct_op, 2, "OPAQUE PNG must drop alpha channel (RGB = 2)");
        assert!(j_op["materials"][0].get("alphaMode").is_none());

        let (ct_mask, j_mask) = extract_png_color_type(mask_rgba, c_mask.mode);
        assert_eq!(ct_mask, 6, "MASK PNG must preserve RGBA (6)");
        assert_eq!(j_mask["materials"][0]["alphaMode"], "MASK");
        assert_eq!(j_mask["materials"][0]["alphaCutoff"], 0.5);

        let (ct_blend, j_blend) = extract_png_color_type(blend_rgba, c_blend.mode);
        assert_eq!(ct_blend, 6, "BLEND PNG must preserve RGBA (6)");
        assert_eq!(j_blend["materials"][0]["alphaMode"], "BLEND");
    }

    #[test]
    fn normalizes_gltf_names_to_snake_case_and_preserves_source_name() {
        let mesh = StaticMeshIr {
            name: "MeshPCMarkSelling02".into(),
            primitives: vec![MeshPrimitiveIr {
                positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
                normals: vec![[0.0, 0.0, 1.0]; 3],
                uvs: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
                uvs1: None,
                colors_rgba8: None,
                indices: vec![0, 1, 2],
                material_index: 0,
            }],
            materials: vec![MaterialIr {
                name: "PCMarkSelling.psd".into(),
                base_color_factor: [1.0, 1.0, 1.0, 1.0],
                base_color_texture: Some(0),
                alpha_mode: AlphaModeIr::Opaque,
                double_sided: false,
                unresolved_texture: None,
            }],
            textures: vec![TextureIr {
                name: "PCMarkSelling.jit".into(),
                width: 1,
                height: 1,
                rgba8: vec![255, 255, 255, 255],
            }],
        };

        let glb = write_static_mesh_glb(&mesh).expect("write glb");
        let jlen = u32::from_le_bytes([glb[12], glb[13], glb[14], glb[15]]) as usize;
        let json: Value = serde_json::from_slice(&glb[20..20 + jlen]).expect("json");

        assert_eq!(json["scenes"][0]["name"], "mesh_pc_mark_selling_02");
        assert_eq!(json["nodes"][0]["name"], "mesh_pc_mark_selling_02");
        assert_eq!(
            json["nodes"][0]["extras"]["source_name"],
            "MeshPCMarkSelling02"
        );
        assert_eq!(json["meshes"][0]["name"], "mesh_pc_mark_selling_02");
        assert_eq!(
            json["meshes"][0]["extras"]["source_name"],
            "MeshPCMarkSelling02"
        );
        assert_eq!(json["materials"][0]["name"], "pc_mark_selling_psd");
        assert_eq!(
            json["materials"][0]["extras"]["source_name"],
            "PCMarkSelling.psd"
        );
        assert_eq!(json["images"][0]["name"], "pc_mark_selling");
        assert_eq!(
            json["images"][0]["extras"]["source_name"],
            "PCMarkSelling.jit"
        );
        assert_eq!(json["textures"][0]["name"], "pc_mark_selling");
    }

    #[test]
    fn exports_dxt5_specular_alpha_as_metallic_roughness_texture() {
        // 2x2 texture with smooth specular alpha variation (20..220), classified as Gloss/Opaque.
        let tex = TextureIr {
            name: "ArmorSpec.jit".into(),
            width: 2,
            height: 2,
            rgba8: vec![
                128, 128, 128, 20, 128, 128, 128, 60, 128, 128, 128, 90, 128, 128, 128, 120,
            ],
        };
        let mesh = StaticMeshIr {
            name: "ArmorPlate".into(),
            primitives: vec![MeshPrimitiveIr {
                positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
                normals: vec![[0.0, 1.0, 0.0]; 3],
                uvs: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
                uvs1: None,
                colors_rgba8: None,
                indices: vec![0, 1, 2],
                material_index: 0,
            }],
            materials: vec![MaterialIr {
                name: "ArmorMat".into(),
                base_color_texture: Some(0),
                base_color_factor: [1.0, 1.0, 1.0, 1.0],
                alpha_mode: AlphaModeIr::Opaque,
                double_sided: false,
                unresolved_texture: None,
            }],
            textures: vec![tex],
        };
        let glb = write_static_mesh_glb(&mesh).expect("write_static_mesh_glb");
        let jlen = u32::from_le_bytes([glb[12], glb[13], glb[14], glb[15]]) as usize;
        let json: Value = serde_json::from_slice(&glb[20..20 + jlen]).expect("json");
        assert_eq!(json["images"].as_array().unwrap().len(), 2);
        assert_eq!(json["images"][1]["name"], "armor_spec_mr");
        assert_eq!(
            json["materials"][0]["pbrMetallicRoughness"]["metallicRoughnessTexture"]["index"],
            1
        );
        assert_eq!(
            json["materials"][0]["pbrMetallicRoughness"]["metallicFactor"],
            1.0
        );
    }
}
