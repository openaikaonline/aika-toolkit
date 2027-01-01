//! Minimal pure-Rust software rasterizer for visual verification of [`StaticMeshIr`] exports.
//!
//! Renders orthographic front (`-Z`), side (`-X`), and top (`-Y`) views with a Z-buffer,
//! right-handed CCW back-face culling, directional + ambient shading by normal, and
//! embedded RGBA8 diffuse texture sampling (with wrap-repeat and alpha mask/blend support).

use crate::{write_png_rgba, ConvertError};
use aika_ir::{AlphaModeIr, StaticMeshIr};
use std::path::Path;

/// Projection direction used for preview rendering.
#[derive(Debug, Clone, Copy)]
enum ViewAxis {
    /// Camera on `+Z` looking toward `-Z` (`u = +X`, `v = +Y`, depth = `+Z`).
    Front,
    /// Camera on `+X` looking toward `-X` (`u = -Z`, `v = +Y`, depth = `+X`).
    Side,
    /// Camera on `+Y` looking toward `-Y` (`u = +X`, `v = -Z`, depth = `+Y`).
    Top,
}

impl ViewAxis {
    fn project(self, p: [f32; 3]) -> [f32; 3] {
        match self {
            ViewAxis::Front => [p[0], p[1], p[2]],
            ViewAxis::Side => [-p[2], p[1], p[0]],
            ViewAxis::Top => [p[0], -p[2], p[1]],
        }
    }

    fn light_dir(self) -> [f32; 3] {
        // Key light slightly above and to the right of the camera in view space.
        let v = match self {
            ViewAxis::Front => [0.35f32, 0.55, 0.76],
            ViewAxis::Side => [0.76, 0.55, -0.35],
            ViewAxis::Top => [0.35, 0.76, -0.55],
        };
        let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        [v[0] / len, v[1] / len, v[2] / len]
    }
}

fn mesh_bounds(mesh: &StaticMeshIr) -> ([f32; 3], [f32; 3]) {
    let mut min_p = [f32::INFINITY; 3];
    let mut max_p = [f32::NEG_INFINITY; 3];
    for prim in &mesh.primitives {
        for p in &prim.positions {
            for k in 0..3 {
                if p[k].is_finite() {
                    if p[k] < min_p[k] {
                        min_p[k] = p[k];
                    }
                    if p[k] > max_p[k] {
                        max_p[k] = p[k];
                    }
                }
            }
        }
    }
    if !min_p[0].is_finite() {
        return ([-1.0; 3], [1.0; 3]);
    }
    (min_p, max_p)
}

fn sample_rgba(tex: &aika_ir::TextureIr, u: f32, v: f32) -> [f32; 4] {
    if tex.width == 0 || tex.height == 0 || tex.rgba8.len() < (tex.width * tex.height * 4) as usize
    {
        return [0.5, 0.5, 0.5, 1.0];
    }
    let uu = u.rem_euclid(1.0);
    let vv = v.rem_euclid(1.0);
    let x = ((uu * tex.width as f32) as u32).min(tex.width - 1) as usize;
    let y = ((vv * tex.height as f32) as u32).min(tex.height - 1) as usize;
    let off = (y * tex.width as usize + x) * 4;
    [
        tex.rgba8[off] as f32 / 255.0,
        tex.rgba8[off + 1] as f32 / 255.0,
        tex.rgba8[off + 2] as f32 / 255.0,
        tex.rgba8[off + 3] as f32 / 255.0,
    ]
}

fn edge_fn(ax: f32, ay: f32, bx: f32, by: f32, cx: f32, cy: f32) -> f32 {
    (cx - ax) * (by - ay) - (cy - ay) * (bx - ax)
}

fn render_view(
    mesh: &StaticMeshIr,
    view: ViewAxis,
    width: usize,
    height: usize,
    min_p: [f32; 3],
    max_p: [f32; 3],
) -> Vec<u8> {
    let mut color = vec![0u8; width * height * 4];
    for px in color.as_chunks_mut::<4>().0 {
        *px = [28, 34, 48, 255];
    }
    let mut zbuf = vec![f32::NEG_INFINITY; width * height];

    let center = [
        0.5 * (min_p[0] + max_p[0]),
        0.5 * (min_p[1] + max_p[1]),
        0.5 * (min_p[2] + max_p[2]),
    ];
    let extent = [
        (max_p[0] - min_p[0]).max(1e-4),
        (max_p[1] - min_p[1]).max(1e-4),
        (max_p[2] - min_p[2]).max(1e-4),
    ];
    let max_dim = extent[0].max(extent[1]).max(extent[2]);
    let scale = (width.min(height) as f32 * 0.86) / max_dim;
    let cx = width as f32 * 0.5;
    let cy = height as f32 * 0.5;
    let light = view.light_dir();

    for prim in &mesh.primitives {
        let mat = mesh.materials.get(prim.material_index);
        let base_factor = mat
            .map(|m| m.base_color_factor)
            .unwrap_or([0.5, 0.5, 0.5, 1.0]);
        let tex = mat
            .and_then(|m| m.base_color_texture)
            .and_then(|idx| mesh.textures.get(idx));
        let alpha_mode = mat.map(|m| m.alpha_mode).unwrap_or(AlphaModeIr::Opaque);
        let double_sided = mat.map(|m| m.double_sided).unwrap_or(false);

        for tri in prim.indices.as_chunks::<3>().0 {
            let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            if i0 >= prim.positions.len()
                || i1 >= prim.positions.len()
                || i2 >= prim.positions.len()
            {
                continue;
            }
            let p0 = view.project([
                prim.positions[i0][0] - center[0],
                prim.positions[i0][1] - center[1],
                prim.positions[i0][2] - center[2],
            ]);
            let p1 = view.project([
                prim.positions[i1][0] - center[0],
                prim.positions[i1][1] - center[1],
                prim.positions[i1][2] - center[2],
            ]);
            let p2 = view.project([
                prim.positions[i2][0] - center[0],
                prim.positions[i2][1] - center[1],
                prim.positions[i2][2] - center[2],
            ]);

            // Screen coordinates (Y down)
            let sx0 = cx + p0[0] * scale;
            let sy0 = cy - p0[1] * scale;
            let sx1 = cx + p1[0] * scale;
            let sy1 = cy - p1[1] * scale;
            let sx2 = cx + p2[0] * scale;
            let sy2 = cy - p2[1] * scale;

            // In Y-down screen space, CCW in Y-up corresponds to negative signed area.
            let area = edge_fn(sx0, sy0, sx1, sy1, sx2, sy2);
            if area.abs() < 1e-4 {
                continue;
            }
            if !double_sided && area > 0.0 {
                // Back-facing triangle (culled).
                continue;
            }
            let inv_area = 1.0 / area;

            let min_x = sx0.min(sx1).min(sx2).floor().max(0.0) as usize;
            let max_x = sx0.max(sx1).max(sx2).ceil().min((width - 1) as f32) as usize;
            let min_y = sy0.min(sy1).min(sy2).floor().max(0.0) as usize;
            let max_y = sy0.max(sy1).max(sy2).ceil().min((height - 1) as f32) as usize;

            let n0 = prim.normals[i0];
            let n1 = prim.normals[i1];
            let n2 = prim.normals[i2];
            let uv0 = prim.uvs[i0];
            let uv1 = prim.uvs[i1];
            let uv2 = prim.uvs[i2];

            for y in min_y..=max_y {
                let py = y as f32 + 0.5;
                for x in min_x..=max_x {
                    let px = x as f32 + 0.5;
                    let w0 = edge_fn(sx1, sy1, sx2, sy2, px, py) * inv_area;
                    let w1 = edge_fn(sx2, sy2, sx0, sy0, px, py) * inv_area;
                    let w2 = edge_fn(sx0, sy0, sx1, sy1, px, py) * inv_area;
                    if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                        continue;
                    }

                    let z = w0 * p0[2] + w1 * p1[2] + w2 * p2[2];
                    let idx = y * width + x;
                    if z <= zbuf[idx] {
                        continue;
                    }

                    let u = w0 * uv0[0] + w1 * uv1[0] + w2 * uv2[0];
                    let v = w0 * uv0[1] + w1 * uv1[1] + w2 * uv2[1];
                    let mut rgba = if let Some(t) = tex {
                        let s = sample_rgba(t, u, v);
                        [
                            s[0] * base_factor[0],
                            s[1] * base_factor[1],
                            s[2] * base_factor[2],
                            s[3] * base_factor[3],
                        ]
                    } else {
                        base_factor
                    };

                    if let AlphaModeIr::Mask { cutoff } = alpha_mode {
                        if rgba[3] < cutoff {
                            continue;
                        }
                    }

                    let nx = w0 * n0[0] + w1 * n1[0] + w2 * n2[0];
                    let ny = w0 * n0[1] + w1 * n1[1] + w2 * n2[1];
                    let nz = w0 * n0[2] + w1 * n1[2] + w2 * n2[2];
                    let nlen = (nx * nx + ny * ny + nz * nz).sqrt().max(1e-6);
                    let mut ndotl = (nx * light[0] + ny * light[1] + nz * light[2]) / nlen;
                    if double_sided {
                        ndotl = ndotl.abs();
                    }
                    let shade = 0.35 + 0.65 * ndotl.max(0.0);
                    rgba[0] = (rgba[0] * shade).clamp(0.0, 1.0);
                    rgba[1] = (rgba[1] * shade).clamp(0.0, 1.0);
                    rgba[2] = (rgba[2] * shade).clamp(0.0, 1.0);

                    let dst = idx * 4;
                    if matches!(alpha_mode, AlphaModeIr::Blend) && rgba[3] < 0.99 {
                        let a = rgba[3].clamp(0.0, 1.0);
                        let inv_a = 1.0 - a;
                        color[dst] = ((rgba[0] * 255.0) * a + color[dst] as f32 * inv_a) as u8;
                        color[dst + 1] =
                            ((rgba[1] * 255.0) * a + color[dst + 1] as f32 * inv_a) as u8;
                        color[dst + 2] =
                            ((rgba[2] * 255.0) * a + color[dst + 2] as f32 * inv_a) as u8;
                        color[dst + 3] = 255;
                    } else {
                        zbuf[idx] = z;
                        color[dst] = (rgba[0] * 255.0) as u8;
                        color[dst + 1] = (rgba[1] * 255.0) as u8;
                        color[dst + 2] = (rgba[2] * 255.0) as u8;
                        color[dst + 3] = 255;
                    }
                }
            }
        }
    }

    color
}

/// Renders a contact sheet PNG of meshes, each showing `Front | Side | Top` orthographic views.
pub fn build_mesh_contact_sheet(
    meshes: &[StaticMeshIr],
    output: &Path,
    cols: usize,
    view_size: usize,
) -> Result<(), ConvertError> {
    let cols = cols.max(1);
    let rows = meshes.len().div_ceil(cols).max(1);
    let view_gap = 2usize;
    let tile_gap = 8usize;
    let tile_w = view_size * 3 + view_gap * 2;
    let tile_h = view_size;
    let sheet_w = cols * tile_w + (cols + 1) * tile_gap;
    let sheet_h = rows * tile_h + (rows + 1) * tile_gap;
    let mut canvas = vec![0u8; sheet_w * sheet_h * 4];

    for px in canvas.as_chunks_mut::<4>().0 {
        *px = [14, 17, 24, 255];
    }

    for (idx, mesh) in meshes.iter().enumerate() {
        let col = idx % cols;
        let row = idx / cols;
        let x0 = tile_gap + col * (tile_w + tile_gap);
        let y0 = tile_gap + row * (tile_h + tile_gap);
        let (min_p, max_p) = mesh_bounds(mesh);

        for (v_idx, view) in [ViewAxis::Front, ViewAxis::Side, ViewAxis::Top]
            .into_iter()
            .enumerate()
        {
            let img = render_view(mesh, view, view_size, view_size, min_p, max_p);
            let vx0 = x0 + v_idx * (view_size + view_gap);
            for y in 0..view_size {
                let src_row = &img[y * view_size * 4..(y + 1) * view_size * 4];
                let dst_off = ((y0 + y) * sheet_w + vx0) * 4;
                canvas[dst_off..dst_off + view_size * 4].copy_from_slice(src_row);
            }
        }
    }

    write_png_rgba(output, sheet_w as u32, sheet_h as u32, &canvas)
}

/// Renders a contact sheet PNG of `(bind_pose, posed_pose)` pairs, each tile showing
/// `Bind Front | Bind Side | Posed Front | Posed Side` using shared bind-pose bounds.
pub fn build_character_contact_sheet(
    pairs: &[(StaticMeshIr, StaticMeshIr)],
    output: &Path,
    cols: usize,
    view_size: usize,
) -> Result<(), ConvertError> {
    let cols = cols.max(1);
    let rows = pairs.len().div_ceil(cols).max(1);
    let view_gap = 2usize;
    let tile_gap = 8usize;
    let tile_w = view_size * 4 + view_gap * 3;
    let tile_h = view_size;
    let sheet_w = cols * tile_w + (cols + 1) * tile_gap;
    let sheet_h = rows * tile_h + (rows + 1) * tile_gap;
    let mut canvas = vec![0u8; sheet_w * sheet_h * 4];

    for px in canvas.as_chunks_mut::<4>().0 {
        *px = [14, 17, 24, 255];
    }

    for (idx, (bind, posed)) in pairs.iter().enumerate() {
        let col = idx % cols;
        let row = idx / cols;
        let x0 = tile_gap + col * (tile_w + tile_gap);
        let y0 = tile_gap + row * (tile_h + tile_gap);
        let (min_b, max_b) = mesh_bounds(bind);
        let (min_p, max_p) = mesh_bounds(posed);
        let min_all = [
            min_b[0].min(min_p[0]),
            min_b[1].min(min_p[1]),
            min_b[2].min(min_p[2]),
        ];
        let max_all = [
            max_b[0].max(max_p[0]),
            max_b[1].max(max_p[1]),
            max_b[2].max(max_p[2]),
        ];

        let views = [
            (bind, ViewAxis::Front),
            (bind, ViewAxis::Side),
            (posed, ViewAxis::Front),
            (posed, ViewAxis::Side),
        ];
        for (v_idx, (mesh, view)) in views.into_iter().enumerate() {
            let img = render_view(mesh, view, view_size, view_size, min_all, max_all);
            let vx0 = x0 + v_idx * (view_size + view_gap);
            for y in 0..view_size {
                let src_row = &img[y * view_size * 4..(y + 1) * view_size * 4];
                let dst_off = ((y0 + y) * sheet_w + vx0) * 4;
                canvas[dst_off..dst_off + view_size * 4].copy_from_slice(src_row);
            }
        }
    }

    write_png_rgba(output, sheet_w as u32, sheet_h as u32, &canvas)
}

/// Renders an animation filmstrip PNG where each row is a clip showing `N` sampled frames
/// side-by-side (front view) using shared bounds across all frames in the row.
pub fn build_animation_filmstrip(
    rows: &[Vec<StaticMeshIr>],
    output: &Path,
    frame_size: usize,
) -> Result<(), ConvertError> {
    let max_cols = rows.iter().map(|r| r.len()).max().unwrap_or(1).max(1);
    let num_rows = rows.len().max(1);
    let gap = 4usize;
    let sheet_w = max_cols * frame_size + (max_cols + 1) * gap;
    let sheet_h = num_rows * frame_size + (num_rows + 1) * gap;
    let mut canvas = vec![0u8; sheet_w * sheet_h * 4];

    for px in canvas.as_chunks_mut::<4>().0 {
        *px = [14, 17, 24, 255];
    }

    for (r_idx, frames) in rows.iter().enumerate() {
        if frames.is_empty() {
            continue;
        }
        let mut min_all = [f32::INFINITY; 3];
        let mut max_all = [f32::NEG_INFINITY; 3];
        for m in frames {
            let (mn, mx) = mesh_bounds(m);
            for k in 0..3 {
                min_all[k] = min_all[k].min(mn[k]);
                max_all[k] = max_all[k].max(mx[k]);
            }
        }
        let y0 = gap + r_idx * (frame_size + gap);
        for (c_idx, mesh) in frames.iter().enumerate() {
            let img = render_view(
                mesh,
                ViewAxis::Front,
                frame_size,
                frame_size,
                min_all,
                max_all,
            );
            let x0 = gap + c_idx * (frame_size + gap);
            for y in 0..frame_size {
                let src_row = &img[y * frame_size * 4..(y + 1) * frame_size * 4];
                let dst_off = ((y0 + y) * sheet_w + x0) * 4;
                canvas[dst_off..dst_off + frame_size * 4].copy_from_slice(src_row);
            }
        }
    }

    write_png_rgba(output, sheet_w as u32, sheet_h as u32, &canvas)
}
