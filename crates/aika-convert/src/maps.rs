//! Terrain and world map assembly (`Env/*` -> glTF 2.0 `.glb` + PNG + JSON).
//!
//! Assembles a sector from `.akm`/`.hgt` heightmaps, `.clr` RGB565 vertex lightmaps,
//! `LTile`/`MTile`/`STile` tile textures, `z*.dat` `.MS3` object placements (instanced via
//! glTF shared meshes), `.att` attribute maps, and `NaviMeshData.nvi` navigation meshes.

use crate::glb::{write_scene_glb, write_static_mesh_glb};
use crate::meshes::{ms3_to_static_ir, TextureResolver};
use crate::tables::TableKind;
use crate::ConvertError;
use aika_formats::jit::decode_jit;
use aika_formats::map::{
    att_flags, decode_akm_tile_id, decode_rgb565, parse_akm, parse_att, parse_clr, parse_hgt,
    parse_nvi, parse_scl, parse_zdat, AkmFile, AttFile, ClrFile, HgtFile, NviFile, AKM_HEIGHT_DIM,
    AKM_TILE_DIM, HEIGHT_SCALE, SECTOR_GRID_DIM, SECTOR_WORLD_SIZE,
};
use aika_formats::ms3::parse_ms3_with_profile;
use aika_formats::table::parse_mesh_list;
use aika_ir::{
    AlphaModeIr, MaterialIr, MeshPrimitiveIr, NavMeshIr, PlacedObjectIr, SceneIr, SceneNodeIr,
    StaticMeshIr, TextureIr,
};
use aika_profile::VersionProfile;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::{self, File};
use std::io::BufWriter;
use std::path::{Path, PathBuf};

/// Default `.glb` size guard limit (64 MiB).
pub const DEFAULT_MAX_GLB_BYTES: usize = 64 * 1024 * 1024;

/// Companion file inventory for one `z01XXYY` map sector.
#[derive(Debug, Clone, Serialize)]
pub struct SectorInventory {
    /// Sector name.
    pub name: String,
    /// Sector X coordinate.
    pub sector_x: u8,
    /// Sector Y coordinate.
    pub sector_y: u8,
    /// Whether the heightmap file is present.
    pub has_hgt: bool,
    /// Whether the AKM terrain file is present.
    pub has_akm: bool,
    /// Whether the attribute file is present.
    pub has_att: bool,
    /// Whether the color file is present.
    pub has_clr: bool,
    /// Whether the object placement file is present.
    pub has_dat: bool,
    /// Whether navigation data is available for the sector.
    pub has_nvi: bool,
    /// Number of objects discovered for the sector.
    pub object_count: usize,
}

/// Options controlling sector `.glb` export.
#[derive(Debug, Clone)]
pub struct SectorExportOptions {
    /// Whether to include placed objects in the sector scene.
    pub include_objects: bool,
    /// Whether to include navigation mesh output.
    pub include_navmesh: bool,
    /// Synthesize crossed-quad grass billboards for `Objects\GR*.MS3` entries from `Texture/GR*.jit`.
    pub include_grass: bool,
    /// Terrain LOD: `0` = `.hgt` `256x256`, `1` = `.akm` `129x129` (default, 0.00 seam), `2` = `65x65`.
    pub lod: u8,
    /// Pixels per tile when baking the `128x128` `.akm` splat atlas (default `8` -> `1024x1024`).
    pub tile_px: usize,
    /// Maximum `.glb` size in bytes before warning and decimating (default `64 MiB`).
    pub max_glb_bytes: usize,
}

impl Default for SectorExportOptions {
    fn default() -> Self {
        Self {
            include_objects: true,
            include_navmesh: true,
            include_grass: true,
            lod: 1,
            tile_px: 8,
            max_glb_bytes: DEFAULT_MAX_GLB_BYTES,
        }
    }
}

/// Summary of one exported sector.
#[derive(Debug, Clone, Serialize)]
pub struct SectorExportReport {
    /// Sector name.
    pub sector: String,
    /// Sector X coordinate.
    pub sector_x: u8,
    /// Sector Y coordinate.
    pub sector_y: u8,
    /// Terrain level of detail used for export.
    pub lod_used: u8,
    /// Pixels per tile used for the baked atlas.
    pub tile_px_used: usize,
    /// Number of terrain vertices.
    pub terrain_verts: usize,
    /// Number of terrain triangles.
    pub terrain_tris: usize,
    /// Mean Y component of the terrain normals.
    pub terrain_avg_normal_y: f32,
    /// Number of tile textures resolved.
    pub tile_textures_resolved: usize,
    /// Names of tile textures that could not be resolved.
    pub tile_textures_missing: Vec<String>,
    /// Number of source object instances.
    pub objects_total: usize,
    /// Number of object instances placed in the scene.
    pub objects_placed: usize,
    /// Number of grass instances placed in the scene.
    pub grass_instances_placed: usize,
    /// Number of distinct object meshes included.
    pub unique_object_meshes: usize,
    /// Mesh identifiers for objects that could not be resolved.
    pub objects_orphan_ids: Vec<u32>,
    /// Median object height offset from terrain, when available.
    pub object_height_offset_median: Option<f32>,
    /// Tenth percentile of object height offsets, when available.
    pub object_height_offset_p10: Option<f32>,
    /// Ninetieth percentile of object height offsets, when available.
    pub object_height_offset_p90: Option<f32>,
    /// Number of navigation mesh vertices.
    pub navmesh_verts: usize,
    /// Number of navigation mesh triangles.
    pub navmesh_tris: usize,
    /// Size of the exported GLB in bytes.
    pub glb_bytes: usize,
    /// Whether the GLB size guard was triggered.
    pub size_guard_triggered: bool,
}

/// Serialized JSON record for one placed object.
#[derive(Debug, Clone, Serialize)]
pub struct PlacedObjectJson {
    /// Source mesh identifier.
    pub mesh_id: u32,
    /// Resolved mesh name, if available.
    pub mesh_name: Option<String>,
    /// Whether the mesh reference was resolved.
    pub resolved: bool,
    /// Object translation in exported coordinates.
    pub translation: [f32; 3],
    /// Object rotation as an XYZW quaternion.
    pub rotation_xyzw: [f32; 4],
    /// Object scale along each axis.
    pub scale: [f32; 3],
    /// Object height offset from terrain in meters.
    pub height_offset_m: f32,
}

/// Serialized JSON summary for `.att`.
#[derive(Debug, Clone, Serialize)]
pub struct AttSummaryJson {
    /// Sector name.
    pub sector: String,
    /// Number of cells across the attribute grid.
    pub width: usize,
    /// Number of cells down the attribute grid.
    pub height: usize,
    /// Number of walkable cells.
    pub walkable_cells: usize,
    /// Number of blocked cells.
    pub blocked_cells: usize,
    /// Counts of each stored attribute value.
    pub value_histogram: BTreeMap<String, usize>,
    /// Counts of cells with each attribute bit set.
    pub bit_counts: BTreeMap<u8, usize>,
    /// Known names for attribute bits.
    pub bit_names: BTreeMap<u8, String>,
}

/// Serialized JSON export for sector NavMesh.
#[derive(Debug, Clone, Serialize)]
pub struct NavMeshJson {
    /// Sector name.
    pub sector: String,
    /// Sector X coordinate.
    pub sector_x: u32,
    /// Sector Y coordinate.
    pub sector_y: u32,
    /// Navigation mesh vertices in exported coordinates.
    pub vertices: Vec<[f32; 3]>,
    /// Triangle vertex indices.
    pub triangles: Vec<[u32; 3]>,
}

/// All in-memory outputs produced for a single sector export.
pub struct SectorExportBundle {
    /// Summary of the exported sector.
    pub report: SectorExportReport,
    /// Serialized sector GLB.
    pub glb_bytes: Vec<u8>,
    /// Placed-object records for JSON export.
    pub objects_json: Vec<PlacedObjectJson>,
    /// Optional attribute-grid summary.
    pub att_summary: Option<AttSummaryJson>,
    /// Optional attribute image as width, height and RGBA pixels.
    pub att_png_rgba: Option<(u32, u32, Vec<u8>)>,
    /// Optional navigation mesh data for JSON export.
    pub navmesh_json: Option<NavMeshJson>,
    /// Optional serialized navigation mesh GLB.
    pub navmesh_glb: Option<Vec<u8>>,
}

/// Parses a sector specifier such as `"z010808"`, `"0808"`, `"8,8"`, or `"8_8"` into `(sx, sy)`.
pub fn parse_sector_id(input: &str) -> Option<(u8, u8)> {
    let s = input.trim();
    let lower = s.to_ascii_lowercase();
    let trimmed = lower
        .strip_prefix("z01")
        .unwrap_or(&lower)
        .split('.')
        .next()
        .unwrap_or(&lower);
    if trimmed.len() == 4 && trimmed.bytes().all(|b| b.is_ascii_digit()) {
        let sx = trimmed[0..2].parse::<u8>().ok()?;
        let sy = trimmed[2..4].parse::<u8>().ok()?;
        return Some((sx, sy));
    }
    for sep in [',', '_', '-', ':'] {
        if let Some((a, b)) = trimmed.split_once(sep) {
            let sx = a.trim().parse::<u8>().ok()?;
            let sy = b.trim().parse::<u8>().ok()?;
            return Some((sx, sy));
        }
    }
    None
}

/// Formats `(sx, sy)` as canonical sector stem `"z01XXYY"`.
pub fn format_sector_name(sx: u8, sy: u8) -> String {
    format!("z01{sx:02}{sy:02}")
}

/// Lists all `z01XXYY` sectors in `<client>/Env/` with companion-file availability.
pub fn discover_sectors(client_dir: &Path) -> Result<Vec<SectorInventory>, ConvertError> {
    let env_dir = aika_profile::asset_layout::dir(client_dir, "Env");
    let entries = fs::read_dir(&env_dir).map_err(|source| ConvertError::Io {
        path: env_dir.clone(),
        source,
    })?;

    let mut coords: BTreeSet<(u8, u8)> = BTreeSet::new();
    for entry in entries.flatten() {
        let fname = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if let Some(rest) = fname.strip_prefix("z01") {
            if let Some((stem, _ext)) = rest.split_once('.') {
                if stem.len() == 4 && stem.bytes().all(|b| b.is_ascii_digit()) {
                    if let (Ok(sx), Ok(sy)) = (stem[0..2].parse::<u8>(), stem[2..4].parse::<u8>()) {
                        coords.insert((sx, sy));
                    }
                }
            }
        }
    }

    // Check which sectors appear in NaviMeshData.nvi (if present).
    let mut nvi_sectors: BTreeSet<(u8, u8)> = BTreeSet::new();
    let nvi_path = env_dir.join("NaviMeshData.nvi");
    if let Ok(raw) = fs::read(&nvi_path) {
        if let Ok(nvi) = parse_nvi(&raw) {
            for c in &nvi.cells {
                if c.sector_x <= 255 && c.sector_y <= 255 {
                    nvi_sectors.insert((c.sector_x as u8, c.sector_y as u8));
                }
            }
        }
    }

    let mut out = Vec::with_capacity(coords.len());
    for (sx, sy) in coords {
        let name = format_sector_name(sx, sy);
        let has_hgt = env_dir.join(format!("{name}.hgt")).is_file();
        let has_akm = env_dir.join(format!("{name}.akm")).is_file();
        let att_p = env_dir.join(format!("{name}.att"));
        let has_att = fs::metadata(&att_p)
            .map(|m| m.len() == 131_072)
            .unwrap_or(false);
        let has_clr = env_dir.join(format!("s{name}.clr")).is_file()
            || env_dir.join(format!("{name}.clr")).is_file();
        let dat_p = env_dir.join(format!("{name}.dat"));
        let (has_dat, object_count) = match fs::metadata(&dat_p) {
            Ok(m) if m.is_file() && m.len() >= 2 => {
                (true, ((m.len() as usize).saturating_sub(2)) / 40)
            }
            _ => (false, 0),
        };
        out.push(SectorInventory {
            name,
            sector_x: sx,
            sector_y: sy,
            has_hgt,
            has_akm,
            has_att,
            has_clr,
            has_dat,
            has_nvi: nvi_sectors.contains(&(sx, sy)),
            object_count,
        });
    }
    Ok(out)
}

fn find_clr_path(env_dir: &Path, name: &str) -> Option<PathBuf> {
    let p1 = env_dir.join(format!("s{name}.clr"));
    if p1.is_file() {
        return Some(p1);
    }
    let p2 = env_dir.join(format!("{name}.clr"));
    if p2.is_file() {
        return Some(p2);
    }
    None
}

/// Converts D3D9 LH Euler angles `[yaw_y, pitch_x, roll_z]` (radians) into a glTF RH unit
/// quaternion `[x, y, z, w]` matching the `(x, y, -z)` handedness reflection.
pub fn d3d9_euler_to_gltf_quat(rot_rad: [f32; 3]) -> [f32; 4] {
    // Under Z-reflection S = diag(1, 1, -1):
    // - Yaw around +Y flips sign (`-yaw`)
    // - Pitch around +X flips sign (`-pitch`)
    // - Roll around +Z keeps sign (`+roll`)
    let hy = -rot_rad[0] * 0.5;
    let hx = -rot_rad[1] * 0.5;
    let hz = rot_rad[2] * 0.5;

    let (sy, cy) = hy.sin_cos();
    let (sx, cx) = hx.sin_cos();
    let (sz, cz) = hz.sin_cos();

    // q = qy * qx * qz
    let q = [
        cy * sx * cz + sy * cx * sz,
        sy * cx * cz - cy * sx * sz,
        cy * cx * sz - sy * sx * cz,
        cy * cx * cz + sy * sx * sz,
    ];
    let len = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    if len > 1e-8 {
        [q[0] / len, q[1] / len, q[2] / len, q[3] / len]
    } else {
        [0.0, 0.0, 0.0, 1.0]
    }
}

/// Loads a downsampled `(tile_px x tile_px)` RGBA8 tile from `Env/LTile`, `Env/MTile`, or `Env/STile`.
///
/// Matches `AIKA.exe`:
/// - Layer 0 (`is_layer1 == false`, `FUN_004636d0`): `Tile%02d%02d%d.jit` (fallback `MTile`).
/// - Layer 1 (`is_layer1 == true`, `FUN_004639c0`): `MTile%02d%02d%d.jit` only (alpha-masked overlay).
/// - Samples the `[0.1, 0.9] x [0.1, 0.9]` UV inset from `DAT_00712390`.
fn load_tile_rgba<'a>(
    env_dir: &Path,
    tile_id: u16,
    is_layer1: bool,
    tile_px: usize,
    cache: &'a mut HashMap<(u16, bool), Option<Vec<[u8; 4]>>>,
    missing: &mut BTreeSet<String>,
) -> Option<&'a Vec<[u8; 4]>> {
    if let std::collections::hash_map::Entry::Vacant(e) = cache.entry((tile_id, is_layer1)) {
        let loaded = decode_akm_tile_id(tile_id).and_then(|(aa, bb, v)| {
            let l0_candidates = [
                format!("tile{aa:02}{bb:02}{v}.jit"),
                format!("MTile{aa:02}{bb:02}{v}.jit"),
            ];
            let l1_candidates = [format!("MTile{aa:02}{bb:02}{v}.jit")];
            let candidates: &[String] = if is_layer1 {
                &l1_candidates
            } else {
                &l0_candidates
            };
            let dir_order: [&str; 3] = if tile_px > 8 {
                ["LTile", "MTile", "STile"]
            } else {
                ["MTile", "STile", "LTile"]
            };
            for dir_name in dir_order {
                let dir = env_dir.join(dir_name);
                for cname in candidates {
                    let p = dir.join(cname);
                    if p.is_file() {
                        if let Ok(raw) = fs::read(&p) {
                            if let Ok(dec) = decode_jit(&raw) {
                                let w = dec.header.width as usize;
                                let h = dec.header.height as usize;
                                let mut out = Vec::with_capacity(tile_px * tile_px);
                                for py in 0..tile_px {
                                    let v0 = 0.1 + 0.8 * (py as f32 / tile_px as f32);
                                    let v1 = 0.1 + 0.8 * ((py + 1) as f32 / tile_px as f32);
                                    let y0 = ((v0 * h as f32).floor() as usize).min(h - 1);
                                    let y1 = ((v1 * h as f32).ceil() as usize).max(y0 + 1).min(h);
                                    for px in 0..tile_px {
                                        let u0 = 0.1 + 0.8 * (px as f32 / tile_px as f32);
                                        let u1 = 0.1 + 0.8 * ((px + 1) as f32 / tile_px as f32);
                                        let x0 = ((u0 * w as f32).floor() as usize).min(w - 1);
                                        let x1 =
                                            ((u1 * w as f32).ceil() as usize).max(x0 + 1).min(w);
                                        let mut sum = [0u32; 4];
                                        let mut cnt = 0u32;
                                        for sy in y0..y1 {
                                            for sx in x0..x1 {
                                                let idx = (sy * w + sx) * 4;
                                                sum[0] += dec.rgba[idx] as u32;
                                                sum[1] += dec.rgba[idx + 1] as u32;
                                                sum[2] += dec.rgba[idx + 2] as u32;
                                                sum[3] += dec.rgba[idx + 3] as u32;
                                                cnt += 1;
                                            }
                                        }
                                        out.push([
                                            (sum[0] / cnt) as u8,
                                            (sum[1] / cnt) as u8,
                                            (sum[2] / cnt) as u8,
                                            (sum[3] / cnt) as u8,
                                        ]);
                                    }
                                }
                                return Some(out);
                            }
                        }
                    }
                }
            }
            missing.insert(format!(
                "{}{aa:02}{bb:02}{v} (id={tile_id})",
                if is_layer1 { "MTile" } else { "tile" }
            ));
            None
        });
        e.insert(loaded);
    }
    cache.get(&(tile_id, is_layer1)).and_then(|o| o.as_ref())
}

fn sample_tile_rotated(tile: &[[u8; 4]], tile_px: usize, x: usize, y: usize, rot: u8) -> [u8; 4] {
    let m = tile_px - 1;
    let (rx, ry) = match rot & 7 {
        0 => (x, y),
        1 => (m - y, x),
        2 => (m - x, m - y),
        3 => (y, m - x),
        4 => (y, x),
        5 => (x, m - y),
        6 => (m - y, m - x),
        _ => (m - x, y),
    };
    tile[ry * tile_px + rx]
}

/// Returns `(u0, v0, u1, v1)` for `DAT_00711450` (`0..97` TTile sub-rect index).
fn ttile_uv_rect(idx: u8) -> [f32; 4] {
    let i = idx as usize;
    let (cols, rows, sub) = if i == 0 {
        (1, 1, 0)
    } else if i <= 4 {
        (2, 2, i - 1)
    } else if i <= 12 {
        (2, 4, i - 5)
    } else if i <= 20 {
        (4, 2, i - 13)
    } else if i <= 36 {
        (4, 4, i - 21)
    } else if i <= 61 {
        (5, 5, i - 37)
    } else if i <= 97 {
        (6, 6, i - 62)
    } else {
        (1, 1, 0)
    };
    let c = (sub % cols) as f32;
    let r = (sub / cols) as f32;
    [
        c / cols as f32,
        r / rows as f32,
        (c + 1.0) / cols as f32,
        (r + 1.0) / rows as f32,
    ]
}

type TTileRgba = (usize, usize, Vec<u8>);
type TTileCache = HashMap<u8, Option<TTileRgba>>;

fn load_ttile_rgba<'a>(
    env_dir: &Path,
    ttile_id: u8,
    tile_px: usize,
    cache: &'a mut TTileCache,
) -> Option<&'a TTileRgba> {
    if let std::collections::hash_map::Entry::Vacant(e) = cache.entry(ttile_id) {
        let dir_order: [&str; 3] = if tile_px > 8 {
            ["LTile", "MTile", "STile"]
        } else {
            ["MTile", "STile", "LTile"]
        };
        let fname = format!("TTile{ttile_id:02}.jit");
        let mut loaded = None;
        for dir_name in dir_order {
            let p = env_dir.join(dir_name).join(&fname);
            if p.is_file() {
                if let Ok(raw) = fs::read(&p) {
                    if let Ok(dec) = decode_jit(&raw) {
                        loaded = Some((
                            dec.header.width as usize,
                            dec.header.height as usize,
                            dec.rgba,
                        ));
                        break;
                    }
                }
            }
        }
        e.insert(loaded);
    }
    cache.get(&ttile_id).and_then(|o| o.as_ref())
}

/// Bakes the `128 x 128` `.akm` two-layer tile grid into a single per-sector RGBA8 texture.
///
/// Layer 1 overlays layer 0 using the decoded `JT33`/`JT35` texture alpha channel (D3D9
/// `SRCALPHA` / `INVSRCALPHA`), rather than the uninitialized `pad_0x09` struct padding byte.
pub fn bake_akm_splat_texture(
    client_dir: &Path,
    akm: &AkmFile,
    tile_px: usize,
) -> (TextureIr, usize, Vec<String>) {
    let env_dir = aika_profile::asset_layout::dir(client_dir, "Env");
    let tex_dim = AKM_TILE_DIM * tile_px;
    let mut rgba = vec![0u8; tex_dim * tex_dim * 4];
    let mut cache: HashMap<(u16, bool), Option<Vec<[u8; 4]>>> = HashMap::new();
    let mut ttile_cache: HashMap<u8, Option<(usize, usize, Vec<u8>)>> = HashMap::new();
    let mut missing: BTreeSet<String> = BTreeSet::new();

    // Preload all referenced tile IDs first so we can borrow `cache` immutably in the inner loop.
    for cell in &akm.tiles {
        if cell.layer0_tile_id < 4095 {
            let _ = load_tile_rgba(
                &env_dir,
                cell.layer0_tile_id,
                false,
                tile_px,
                &mut cache,
                &mut missing,
            );
        }
        if cell.layer1_tile_id != 0 {
            let _ = load_tile_rgba(
                &env_dir,
                cell.layer1_tile_id,
                true,
                tile_px,
                &mut cache,
                &mut missing,
            );
        }
        if (1..=39).contains(&cell.pad_0x07) {
            let _ = load_ttile_rgba(&env_dir, cell.pad_0x07, tile_px, &mut ttile_cache);
        }
    }

    for ty in 0..AKM_TILE_DIM {
        for tx in 0..AKM_TILE_DIM {
            let cell = &akm.tiles[ty * AKM_TILE_DIM + tx];
            let mut t0 = cache
                .get(&(cell.layer0_tile_id, false))
                .and_then(|o| o.as_ref());
            if t0.is_none() {
                'neighbor_search: for r in 1..=3isize {
                    for (dx, dy) in [
                        (-r, 0),
                        (r, 0),
                        (0, -r),
                        (0, r),
                        (-r, -r),
                        (r, -r),
                        (-r, r),
                        (r, r),
                    ] {
                        let nx = tx as isize + dx;
                        let ny = ty as isize + dy;
                        if nx >= 0
                            && ny >= 0
                            && (nx as usize) < AKM_TILE_DIM
                            && (ny as usize) < AKM_TILE_DIM
                        {
                            let ncell = &akm.tiles[ny as usize * AKM_TILE_DIM + nx as usize];
                            if let Some(nt) = cache
                                .get(&(ncell.layer0_tile_id, false))
                                .and_then(|o| o.as_ref())
                            {
                                t0 = Some(nt);
                                break 'neighbor_search;
                            }
                        }
                    }
                }
            }
            let t1 = if cell.layer1_tile_id != 0 {
                cache
                    .get(&(cell.layer1_tile_id, true))
                    .and_then(|o| o.as_ref())
            } else {
                None
            };
            let t2 = if (1..=39).contains(&cell.pad_0x07) {
                ttile_cache.get(&cell.pad_0x07).and_then(|o| o.as_ref())
            } else {
                None
            };
            let t2_rect = if t2.is_some() {
                ttile_uv_rect(cell.pad_0x08)
            } else {
                [0.0; 4]
            };

            for py in 0..tile_px {
                let gy = ty * tile_px + py;
                for px in 0..tile_px {
                    let gx = tx * tile_px + px;
                    let c0 = t0
                        .map(|t| sample_tile_rotated(t, tile_px, px, py, cell.layer0_rot))
                        .unwrap_or([96, 108, 92, 255]);
                    let mut final_rgb = if let Some(t1_buf) = t1 {
                        let c1 = sample_tile_rotated(t1_buf, tile_px, px, py, cell.layer1_rot);
                        let alpha1 = c1[3] as f32 / 255.0;
                        let inv = 1.0 - alpha1;
                        [
                            (c0[0] as f32 * inv + c1[0] as f32 * alpha1).round() as u8,
                            (c0[1] as f32 * inv + c1[1] as f32 * alpha1).round() as u8,
                            (c0[2] as f32 * inv + c1[2] as f32 * alpha1).round() as u8,
                        ]
                    } else {
                        [c0[0], c0[1], c0[2]]
                    };
                    if let Some((tw, th, t2_rgba)) = t2 {
                        let u = t2_rect[0]
                            + (t2_rect[2] - t2_rect[0]) * ((px as f32 + 0.5) / tile_px as f32);
                        let v = t2_rect[1]
                            + (t2_rect[3] - t2_rect[1]) * ((py as f32 + 0.5) / tile_px as f32);
                        let sx = ((u * *tw as f32).floor() as usize).min(tw.saturating_sub(1));
                        let sy = ((v * *th as f32).floor() as usize).min(th.saturating_sub(1));
                        let ti = (sy * *tw + sx) * 4;
                        let alpha2 = t2_rgba[ti + 3] as f32 / 255.0;
                        if alpha2 > 0.0 {
                            let inv2 = 1.0 - alpha2;
                            final_rgb = [
                                (final_rgb[0] as f32 * inv2 + t2_rgba[ti] as f32 * alpha2).round()
                                    as u8,
                                (final_rgb[1] as f32 * inv2 + t2_rgba[ti + 1] as f32 * alpha2)
                                    .round() as u8,
                                (final_rgb[2] as f32 * inv2 + t2_rgba[ti + 2] as f32 * alpha2)
                                    .round() as u8,
                            ];
                        }
                    }
                    let out_i = (gy * tex_dim + gx) * 4;
                    rgba[out_i] = final_rgb[0];
                    rgba[out_i + 1] = final_rgb[1];
                    rgba[out_i + 2] = final_rgb[2];
                    rgba[out_i + 3] = 255;
                }
            }
        }
    }

    let resolved_count = cache.values().filter(|v| v.is_some()).count();
    let tex = TextureIr {
        name: format!("{}_splat", format_sector_name(akm.sector_x, akm.sector_y)),
        width: tex_dim as u32,
        height: tex_dim as u32,
        rgba8: rgba,
    };
    (tex, resolved_count, missing.into_iter().collect())
}

/// Builds a right-handed (`+Y` up, `Z` negated) terrain [`MeshPrimitiveIr`] with smooth
/// upward-facing normals, `[0, 1]` UVs, and optional `.clr` vertex colors (`MODULATE2X` clamped).
pub fn build_terrain_primitive(
    akm: Option<&AkmFile>,
    hgt: Option<&HgtFile>,
    clr: Option<&ClrFile>,
    lod: u8,
    material_index: usize,
) -> (MeshPrimitiveIr, f32) {
    // Choose grid dimension from LOD and available height source.
    let (grid_dim, sample_h): (usize, Box<dyn Fn(usize, usize) -> f32 + '_>) = match lod {
        0 => {
            if let Some(h) = hgt {
                (
                    SECTOR_GRID_DIM,
                    Box::new(move |x, z| h.heights[z * SECTOR_GRID_DIM + x] as f32 * HEIGHT_SCALE),
                )
            } else if let Some(a) = akm {
                (
                    AKM_HEIGHT_DIM,
                    Box::new(move |x, z| {
                        a.vertex_heights[z * AKM_HEIGHT_DIM + x] as f32 * HEIGHT_SCALE
                    }),
                )
            } else {
                (65, Box::new(|_, _| 0.0))
            }
        }
        1 => {
            if let Some(a) = akm {
                (
                    AKM_HEIGHT_DIM,
                    Box::new(move |x, z| {
                        a.vertex_heights[z * AKM_HEIGHT_DIM + x] as f32 * HEIGHT_SCALE
                    }),
                )
            } else if let Some(h) = hgt {
                (
                    AKM_HEIGHT_DIM,
                    Box::new(move |x, z| {
                        let hx = (x * 2).min(SECTOR_GRID_DIM - 1);
                        let hz = (z * 2).min(SECTOR_GRID_DIM - 1);
                        h.heights[hz * SECTOR_GRID_DIM + hx] as f32 * HEIGHT_SCALE
                    }),
                )
            } else {
                (65, Box::new(|_, _| 0.0))
            }
        }
        _ => {
            let dim = 65usize;
            if let Some(a) = akm {
                (
                    dim,
                    Box::new(move |x, z| {
                        let ax = (x * 2).min(AKM_HEIGHT_DIM - 1);
                        let az = (z * 2).min(AKM_HEIGHT_DIM - 1);
                        a.vertex_heights[az * AKM_HEIGHT_DIM + ax] as f32 * HEIGHT_SCALE
                    }),
                )
            } else if let Some(h) = hgt {
                (
                    dim,
                    Box::new(move |x, z| {
                        let hx = (x * 4).min(SECTOR_GRID_DIM - 1);
                        let hz = (z * 4).min(SECTOR_GRID_DIM - 1);
                        h.heights[hz * SECTOR_GRID_DIM + hx] as f32 * HEIGHT_SCALE
                    }),
                )
            } else {
                (dim, Box::new(|_, _| 0.0))
            }
        }
    };

    let cell_size = SECTOR_WORLD_SIZE / (grid_dim - 1) as f32;
    let vcount = grid_dim * grid_dim;
    let mut heights = Vec::with_capacity(vcount);
    for z in 0..grid_dim {
        for x in 0..grid_dim {
            heights.push(sample_h(x, z));
        }
    }

    let mut positions = Vec::with_capacity(vcount);
    let mut normals = Vec::with_capacity(vcount);
    let mut uvs = Vec::with_capacity(vcount);
    let mut colors = clr.map(|_| Vec::with_capacity(vcount));
    let mut sum_ny = 0.0f64;

    for z in 0..grid_dim {
        let wz = z as f32 * cell_size;
        let v = z as f32 / (grid_dim - 1) as f32;
        for x in 0..grid_dim {
            let wx = x as f32 * cell_size;
            let u = x as f32 / (grid_dim - 1) as f32;
            let y = heights[z * grid_dim + x];
            positions.push([wx, y, -wz]);
            uvs.push([u, v]);

            let xm = x.saturating_sub(1);
            let xp = (x + 1).min(grid_dim - 1);
            let zm = z.saturating_sub(1);
            let zp = (z + 1).min(grid_dim - 1);
            let dx = (xp - xm).max(1) as f32 * cell_size;
            let dz = (zp - zm).max(1) as f32 * cell_size;
            let dhdx = (heights[z * grid_dim + xp] - heights[z * grid_dim + xm]) / dx;
            let dhdz = (heights[zp * grid_dim + x] - heights[zm * grid_dim + x]) / dz;
            // Surface is y = h(x, -z_gltf) => normal = (-dh/dx, 1, +dh/dz) normalized.
            let nx = -dhdx;
            let ny = 1.0f32;
            let nz = dhdz;
            let len = (nx * nx + ny * ny + nz * nz).sqrt();
            normals.push([nx / len, ny / len, nz / len]);
            sum_ny += (ny / len) as f64;

            if let (Some(c_file), Some(col_vec)) = (clr, colors.as_mut()) {
                let cx =
                    ((u * (SECTOR_GRID_DIM - 1) as f32).round() as usize).min(SECTOR_GRID_DIM - 1);
                let cz =
                    ((v * (SECTOR_GRID_DIM - 1) as f32).round() as usize).min(SECTOR_GRID_DIM - 1);
                let [r, g, b] = decode_rgb565(c_file.rgb565[cz * SECTOR_GRID_DIM + cx]);
                // Scale by 2x (clamped) to match D3D9 MODULATE2X neutral grey (0x8430 -> white).
                col_vec.push([
                    r.saturating_mul(2),
                    g.saturating_mul(2),
                    b.saturating_mul(2),
                    255,
                ]);
            }
        }
    }

    let cells = grid_dim - 1;
    let mut indices = Vec::with_capacity(cells * cells * 6);
    for z in 0..cells {
        for x in 0..cells {
            let v00 = (z * grid_dim + x) as u32;
            let v10 = (z * grid_dim + x + 1) as u32;
            let v01 = ((z + 1) * grid_dim + x) as u32;
            let v11 = ((z + 1) * grid_dim + x + 1) as u32;
            // CCW in glTF RH with Z = -wz -> faces +Y up.
            indices.push(v00);
            indices.push(v10);
            indices.push(v11);
            indices.push(v00);
            indices.push(v11);
            indices.push(v01);
        }
    }

    let avg_ny = (sum_ny / vcount.max(1) as f64) as f32;
    (
        MeshPrimitiveIr {
            positions,
            normals,
            uvs,
            uvs1: None,
            colors_rgba8: colors,
            indices,
            material_index,
        },
        avg_ny,
    )
}

/// Renders a `256 x 256` RGBA8 color-coded attribute visualization PNG buffer.
pub fn render_att_rgba(att: &AttFile) -> (u32, u32, Vec<u8>) {
    let mut rgba = Vec::with_capacity(att.width * att.height * 4);
    for &v in &att.cells {
        let [r, g, b] = if (v & att_flags::FISHING_ALLOWED) != 0 {
            [18, 42, 128] // Fishing-allowed cells (empirically correlated with deep water)
        } else if (v & att_flags::SUBMERGED_BASIN) != 0 {
            [36, 118, 206] // Submerged basin / shallow water
        } else if (v & att_flags::SPECIAL_WAR_PAD) != 0 {
            [236, 210, 54] // Special war-gate / arena pad
        } else if !att_flags::is_walkable(v) {
            [118, 46, 46] // Blocked / impassable (bit 0 == 1)
        } else if (v & att_flags::TOWN_SAFE_ZONE) != 0 {
            [72, 214, 180] // Walkable town safe zone
        } else if (v & att_flags::DUNGEON_OR_INDOOR) != 0 {
            [142, 112, 210] // Walkable dungeon / indoor cell
        } else {
            [76, 178, 86] // Walkable open terrain (bit 0 == 0)
        };
        rgba.extend_from_slice(&[r, g, b, 255]);
    }
    (att.width as u32, att.height as u32, rgba)
}

/// Summarizes an `.att` grid into a JSON-serializable histogram + bit count map.
pub fn summarize_att(sector: &str, att: &AttFile) -> AttSummaryJson {
    let mut hist: BTreeMap<u16, usize> = BTreeMap::new();
    let mut bit_counts: BTreeMap<u8, usize> = BTreeMap::new();
    let mut walkable_cells = 0usize;
    let mut blocked_cells = 0usize;
    for &v in &att.cells {
        if att_flags::is_walkable(v) {
            walkable_cells += 1;
        } else {
            blocked_cells += 1;
        }
        *hist.entry(v).or_insert(0) += 1;
        for b in 0..16u8 {
            if (v & (1u16 << b)) != 0 {
                *bit_counts.entry(b).or_insert(0) += 1;
            }
        }
    }
    let bit_names = bit_counts
        .keys()
        .map(|&b| (b, att_flags::bit_name(b).to_string()))
        .collect();
    let value_histogram = hist
        .into_iter()
        .map(|(k, v)| (format!("0x{k:04X}"), v))
        .collect();
    AttSummaryJson {
        sector: sector.to_string(),
        width: att.width,
        height: att.height,
        walkable_cells,
        blocked_cells,
        value_histogram,
        bit_counts,
        bit_names,
    }
}

/// Extracts and converts the NavMesh for `(sx, sy)` into glTF RH [`NavMeshIr`].
pub fn extract_sector_navmesh(nvi: &NviFile, sx: u8, sy: u8) -> Option<NavMeshIr> {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    for cell in &nvi.cells {
        if cell.sector_x == sx as u32 && cell.sector_y == sy as u32 {
            let base = vertices.len() as u32;
            for &[x, y, z] in &cell.vertices {
                vertices.push([x, y, -z]);
            }
            for &[i0, i1, i2] in &cell.triangles {
                // Flip winding for Z negation.
                indices.push(base + i0 as u32);
                indices.push(base + i2 as u32);
                indices.push(base + i1 as u32);
            }
        }
    }
    if vertices.is_empty() || indices.is_empty() {
        return None;
    }
    Some(NavMeshIr {
        sector_x: sx as u32,
        sector_y: sy as u32,
        vertices,
        indices,
    })
}

fn navmesh_to_debug_glb(nav: &NavMeshIr) -> Result<Vec<u8>, ConvertError> {
    let nverts = nav.vertices.len();
    let mesh = StaticMeshIr {
        name: format!("navmesh_{:02}_{:02}", nav.sector_x, nav.sector_y),
        primitives: vec![MeshPrimitiveIr {
            positions: nav.vertices.clone(),
            normals: vec![[0.0, 1.0, 0.0]; nverts],
            uvs: Vec::new(),
            uvs1: None,
            colors_rgba8: None,
            indices: nav.indices.clone(),
            material_index: 0,
        }],
        materials: vec![MaterialIr {
            name: "navmesh_walkable".into(),
            base_color_factor: [0.15, 0.85, 0.35, 0.55],
            base_color_texture: None,
            double_sided: true,
            alpha_mode: AlphaModeIr::Blend,
            unresolved_texture: None,
        }],
        textures: Vec::new(),
    };
    write_static_mesh_glb(&mesh).map_err(|source| ConvertError::Glb {
        path: PathBuf::from(format!(
            "navmesh_{:02}_{:02}.glb",
            nav.sector_x, nav.sector_y
        )),
        source,
    })
}

fn load_mesh_id_map(client_dir: &Path, profile: &VersionProfile) -> HashMap<u32, String> {
    let rel = TableKind::MeshList.resolve_path(client_dir, profile);
    let p = aika_profile::asset_layout::resolve(client_dir, &rel.to_string_lossy());
    let mut map = HashMap::new();
    if let Ok(raw) = fs::read(&p) {
        if let Ok(tbl) = parse_mesh_list(&raw, "MeshList") {
            for e in tbl.records {
                map.insert(e.id as u32, e.path);
            }
        }
    }
    map
}

fn build_msh_index(client_dir: &Path) -> HashMap<String, PathBuf> {
    let mut map = HashMap::new();
    let dir = aika_profile::asset_layout::dir(client_dir, "Mesh");
    if let Ok(rd) = fs::read_dir(&dir) {
        for ent in rd.flatten() {
            let p = ent.path();
            if p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("msh")) {
                if let Some(stem) = p.file_stem() {
                    map.entry(stem.to_string_lossy().to_ascii_lowercase())
                        .or_insert(p);
                }
            }
        }
    }
    map
}

fn find_msh_part<'a>(stem: &str, msh_index: &'a HashMap<String, PathBuf>) -> Option<&'a PathBuf> {
    if let Some(p) = msh_index.get(stem) {
        return Some(p);
    }
    if stem.len() == 10 {
        let base = format!("{}0101", &stem[..6]);
        if let Some(p) = msh_index.get(&base) {
            return Some(p);
        }
    }
    None
}

fn load_msh_tree_ir(
    stem: &str,
    msh_index: &HashMap<String, PathBuf>,
    resolver: &TextureResolver,
    profile: &VersionProfile,
) -> Option<StaticMeshIr> {
    let part_stems: Vec<(String, bool)> = if stem.len() == 10
        && (stem.starts_with("tr") || stem.starts_with("fl") || stem.starts_with("gr"))
    {
        ["01", "02", "03", "04"]
            .iter()
            .map(|p| {
                let ps = format!("{}{}{}", &stem[..4], p, &stem[6..]);
                let is_foliage = *p != "01" || stem.starts_with("fl") || stem.starts_with("gr");
                (ps, is_foliage)
            })
            .collect()
    } else {
        vec![(
            stem.to_string(),
            stem.starts_with("fl") || stem.starts_with("gr"),
        )]
    };

    let mut textures = Vec::new();
    let mut materials = Vec::new();
    let mut primitives = Vec::new();

    for (pstem, is_foliage) in part_stems {
        let Some(msh_path) = find_msh_part(&pstem, msh_index) else {
            continue;
        };
        let Ok(raw) = fs::read(msh_path) else {
            continue;
        };
        let Ok(msh) = aika_formats::msh::parse_msh_with_profile(&raw, profile) else {
            continue;
        };
        if msh.vertices.is_empty() || msh.indices.is_empty() {
            continue;
        }
        let mut positions = Vec::with_capacity(msh.vertices.len());
        let mut normals = Vec::with_capacity(msh.vertices.len());
        let mut uvs = Vec::with_capacity(msh.vertices.len());
        for v in &msh.vertices {
            positions.push([v.position[0], v.position[1], -v.position[2]]);
            normals.push([v.normal[0], v.normal[1], -v.normal[2]]);
            uvs.push(v.uv);
        }
        let mut indices = Vec::with_capacity(msh.indices.len());
        for tri in msh.indices.as_chunks::<3>().0 {
            indices.push(tri[0] as u32);
            indices.push(tri[2] as u32);
            indices.push(tri[1] as u32);
        }

        let tex_candidates = if pstem.len() == 10 {
            vec![
                pstem.clone(),
                format!("{}0101", &pstem[..6]),
                stem.to_string(),
            ]
        } else {
            vec![pstem.clone(), stem.to_string()]
        };
        let mut tex_idx = None;
        for tc in &tex_candidates {
            if let Some(tp) = resolver.resolve_slot(tc) {
                if let Ok(traw) = fs::read(tp) {
                    if let Ok(dec) = aika_formats::jit::decode_jit(&traw) {
                        let ti = textures.len();
                        textures.push(TextureIr {
                            name: tc.clone(),
                            width: dec.header.width,
                            height: dec.header.height,
                            rgba8: dec.rgba,
                        });
                        tex_idx = Some(ti);
                        break;
                    }
                }
            }
        }
        let mat_idx = materials.len();
        materials.push(MaterialIr {
            name: pstem.clone(),
            base_color_texture: tex_idx,
            base_color_factor: [1.0, 1.0, 1.0, 1.0],
            alpha_mode: if is_foliage {
                AlphaModeIr::Mask { cutoff: 0.5 }
            } else {
                AlphaModeIr::Opaque
            },
            double_sided: is_foliage,
            unresolved_texture: if tex_idx.is_none() {
                Some(pstem.clone())
            } else {
                None
            },
        });
        primitives.push(aika_ir::MeshPrimitiveIr {
            positions,
            normals,
            uvs,
            uvs1: None,
            colors_rgba8: None,
            indices,
            material_index: mat_idx,
        });
    }

    if primitives.is_empty() {
        return None;
    }
    Some(StaticMeshIr {
        name: stem.to_string(),
        primitives,
        materials,
        textures,
    })
}

fn build_water_plane_ir(mname: &str, resolver: &TextureResolver) -> StaticMeshIr {
    let mut textures = Vec::new();
    let mut tex_idx = None;
    for cand in ["water3", "water00001", "water1", "water"] {
        if let Some(tp) = resolver.resolve_slot(cand) {
            if let Ok(raw) = fs::read(tp) {
                if let Ok(dec) = aika_formats::jit::decode_jit(&raw) {
                    textures.push(TextureIr {
                        name: cand.to_string(),
                        width: dec.header.width,
                        height: dec.header.height,
                        rgba8: dec.rgba,
                    });
                    tex_idx = Some(0);
                    break;
                }
            }
        }
    }
    if tex_idx.is_none() {
        textures.push(TextureIr {
            name: "water_fallback".to_string(),
            width: 1,
            height: 1,
            rgba8: vec![40, 120, 190, 160],
        });
        tex_idx = Some(0);
    }
    StaticMeshIr {
        name: mname.to_string(),
        primitives: vec![aika_ir::MeshPrimitiveIr {
            positions: vec![
                [-4.0, 0.0, -4.0],
                [4.0, 0.0, -4.0],
                [4.0, 0.0, 4.0],
                [-4.0, 0.0, 4.0],
            ],
            normals: vec![[0.0, 1.0, 0.0]; 4],
            uvs: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
            uvs1: None,
            colors_rgba8: None,
            indices: vec![0, 2, 1, 0, 3, 2],
            material_index: 0,
        }],
        materials: vec![MaterialIr {
            name: "water_mat".to_string(),
            base_color_texture: tex_idx,
            base_color_factor: [1.0, 1.0, 1.0, 0.85],
            alpha_mode: AlphaModeIr::Blend,
            double_sided: true,
            unresolved_texture: None,
        }],
        textures,
    }
}

pub fn build_objects_index_public(client_dir: &Path) -> HashMap<String, PathBuf> {
    build_objects_index(client_dir)
}

fn build_objects_index(client_dir: &Path) -> HashMap<String, PathBuf> {
    let mut map = HashMap::new();
    for dir_name in ["Objects", "Effect", "Mesh"] {
        let dir = aika_profile::asset_layout::dir(client_dir, dir_name);
        if let Ok(rd) = fs::read_dir(&dir) {
            for ent in rd.flatten() {
                let p = ent.path();
                if p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("ms3")) {
                    if let Some(stem) = p.file_stem() {
                        map.entry(stem.to_string_lossy().to_ascii_lowercase())
                            .or_insert(p);
                    }
                }
            }
        }
    }
    map
}

/// Assembles a full map sector into glTF 2.0 `.glb` + auxiliary PNG/JSON outputs.
pub fn assemble_sector_scene(
    client_dir: &Path,
    profile: &VersionProfile,
    sx: u8,
    sy: u8,
    opts: &SectorExportOptions,
) -> Result<SectorExportBundle, ConvertError> {
    let name = format_sector_name(sx, sy);
    let env_dir = aika_profile::asset_layout::dir(client_dir, "Env");

    let akm_path = env_dir.join(format!("{name}.akm"));
    let akm = if akm_path.is_file() {
        let raw = fs::read(&akm_path).map_err(|source| ConvertError::Io {
            path: akm_path.clone(),
            source,
        })?;
        Some(parse_akm(&raw).map_err(|source| ConvertError::Map {
            path: akm_path.clone(),
            source,
        })?)
    } else {
        None
    };

    let hgt_path = env_dir.join(format!("{name}.hgt"));
    let hgt = if hgt_path.is_file() {
        let raw = fs::read(&hgt_path).map_err(|source| ConvertError::Io {
            path: hgt_path.clone(),
            source,
        })?;
        Some(parse_hgt(&raw).map_err(|source| ConvertError::Map {
            path: hgt_path.clone(),
            source,
        })?)
    } else {
        None
    };

    if akm.is_none() && hgt.is_none() {
        return Err(ConvertError::InvalidArgument(format!(
            "sector {name} has neither .akm nor .hgt in {}",
            env_dir.display()
        )));
    }

    let clr = find_clr_path(&env_dir, &name)
        .and_then(|p| fs::read(&p).ok())
        .and_then(|raw| parse_clr(&raw).ok());

    let att_path = env_dir.join(format!("{name}.att"));
    let att = if att_path.is_file() {
        fs::read(&att_path)
            .ok()
            .and_then(|raw| parse_att(&raw).ok())
    } else {
        None
    };
    let att_summary = att.as_ref().map(|a| summarize_att(&name, a));
    let att_png_rgba = att.as_ref().map(render_att_rgba);

    // Optional NavMesh extraction
    let (navmesh_json, navmesh_glb, nav_verts, nav_tris) = if opts.include_navmesh {
        let nvi_path = env_dir.join("NaviMeshData.nvi");
        if let Ok(raw) = fs::read(&nvi_path) {
            if let Ok(nvi) = parse_nvi(&raw) {
                if let Some(nav) = extract_sector_navmesh(&nvi, sx, sy) {
                    let nv = nav.vertices.len();
                    let nt = nav.indices.len() / 3;
                    let tris: Vec<[u32; 3]> = nav.indices.as_chunks::<3>().0.to_vec();
                    let nj = NavMeshJson {
                        sector: name.clone(),
                        sector_x: nav.sector_x,
                        sector_y: nav.sector_y,
                        vertices: nav.vertices.clone(),
                        triangles: tris,
                    };
                    let nglb = navmesh_to_debug_glb(&nav)?;
                    (Some(nj), Some(nglb), nv, nt)
                } else {
                    (None, None, 0, 0)
                }
            } else {
                (None, None, 0, 0)
            }
        } else {
            (None, None, 0, 0)
        }
    } else {
        (None, None, 0, 0)
    };

    // Helper to build the SceneIr at a given (lod, tile_px) for size-guard retry.
    let build_scene =
        |lod: u8,
         tile_px: usize|
         -> Result<(SceneIr, SectorExportReport, Vec<PlacedObjectJson>), ConvertError> {
            let mut meshes: Vec<(String, Vec<MeshPrimitiveIr>)> = Vec::new();
            let mut nodes: Vec<SceneNodeIr> = Vec::new();
            let mut materials: Vec<MaterialIr> = Vec::new();
            let mut textures: Vec<TextureIr> = Vec::new();

            // 1. Terrain texture & material
            let (tile_resolved, tile_missing) = if let Some(ref a) = akm {
                let (tex, res_cnt, miss) = bake_akm_splat_texture(client_dir, a, tile_px);
                let ti = textures.len();
                textures.push(tex);
                materials.push(MaterialIr {
                    name: format!("{name}_terrain_mat"),
                    base_color_factor: [1.0, 1.0, 1.0, 1.0],
                    base_color_texture: Some(ti),
                    double_sided: false,
                    alpha_mode: AlphaModeIr::Opaque,
                    unresolved_texture: None,
                });
                (res_cnt, miss)
            } else {
                materials.push(MaterialIr {
                    name: format!("{name}_terrain_mat"),
                    base_color_factor: [0.45, 0.52, 0.42, 1.0],
                    base_color_texture: None,
                    double_sided: false,
                    alpha_mode: AlphaModeIr::Opaque,
                    unresolved_texture: None,
                });
                (0, Vec::new())
            };

            let (terrain_prim, avg_ny) =
                build_terrain_primitive(akm.as_ref(), hgt.as_ref(), clr.as_ref(), lod, 0);
            let terrain_verts = terrain_prim.positions.len();
            let terrain_tris = terrain_prim.indices.len() / 3;
            meshes.push((format!("{name}_terrain"), vec![terrain_prim]));
            nodes.push(SceneNodeIr {
                name: format!("{name}_terrain"),
                mesh_index: 0,
                translation: [0.0, 0.0, 0.0],
                rotation_xyzw: [0.0, 0.0, 0.0, 1.0],
                scale: [1.0, 1.0, 1.0],
            });

            // 2. Placed static objects from z01XXYY.dat (glTF node instancing).
            let mut objects_json = Vec::new();
            let mut orphan_ids: BTreeSet<u32> = BTreeSet::new();
            let mut height_offsets: Vec<f32> = Vec::new();
            let mut objects_total = 0usize;
            let mut objects_placed = 0usize;
            let mut grass_instances_placed = 0usize;
            let mut unique_object_meshes = 0usize;

            let dat_path = env_dir.join(format!("{name}.dat"));
            if opts.include_objects && dat_path.is_file() {
                let raw = fs::read(&dat_path).map_err(|source| ConvertError::Io {
                    path: dat_path.clone(),
                    source,
                })?;
                let zdat = parse_zdat(&raw).map_err(|source| ConvertError::Map {
                    path: dat_path.clone(),
                    source,
                })?;
                objects_total = zdat.objects.len();

                // Load optional companion `Env/<sector>.scl` water-plane scale overrides.
                let scl_path = env_dir.join(format!("{name}.scl"));
                let scl_scales: Vec<[f32; 2]> = if scl_path.is_file() {
                    fs::read(&scl_path)
                        .ok()
                        .and_then(|b| parse_scl(&b).ok())
                        .map(|s| s.scales)
                        .unwrap_or_default()
                } else {
                    Vec::new()
                };
                let mut water_scl_idx = 0usize;

                let mesh_id_map = load_mesh_id_map(client_dir, profile);
                let obj_files = build_objects_index(client_dir);
                let msh_files = build_msh_index(client_dir);
                let resolver = TextureResolver::from_client_dir(client_dir);
                let mut loaded_mesh_idx: HashMap<u32, Option<(usize, bool)>> = HashMap::new();
                let mut tex_by_name: HashMap<String, usize> = HashMap::new();
                let grass_tex_dir = aika_profile::asset_layout::dir(client_dir, "Texture");

                for (inst_i, obj) in zdat.objects.iter().enumerate() {
                    let terrain_y = if let Some(ref h) = hgt {
                        h.sample_bilinear_y(obj.pos_x, obj.pos_z)
                    } else if let Some(ref a) = akm {
                        a.sample_bilinear_y(obj.pos_x, obj.pos_z)
                    } else {
                        0.0
                    };
                    let h_off = obj.pos_y - terrain_y;
                    height_offsets.push(h_off);

                    let mesh_name = mesh_id_map.get(&obj.mesh_id).cloned();
                    let is_water = obj.mesh_id == 5202
                        || obj.mesh_id == 5203
                        || mesh_name
                            .as_deref()
                            .is_some_and(|n| n.to_ascii_uppercase().contains("WATER"));
                    let (scl_mul_x, scl_mul_z) = if is_water && water_scl_idx < scl_scales.len() {
                        let [sx, sz] = scl_scales[water_scl_idx];
                        water_scl_idx += 1;
                        (sx.clamp(0.01, 100.0), sz.clamp(0.01, 100.0))
                    } else {
                        (1.0, 1.0)
                    };

                    let placed = PlacedObjectIr {
                        mesh_id: obj.mesh_id,
                        mesh_name,
                        translation: [obj.pos_x, obj.pos_y, -obj.pos_z],
                        rotation_xyzw: d3d9_euler_to_gltf_quat(obj.rot_rad),
                        scale: if is_water {
                            [
                                (obj.scale_xz.abs() * scl_mul_x).clamp(0.001, 500.0),
                                1.0,
                                (obj.scale_y.abs() * scl_mul_z).clamp(0.001, 500.0),
                            ]
                        } else {
                            // The client's generic placement path copies +0x20 into both mesh
                            // scale fields and ignores +0x24, yielding a uniform scale.
                            let s = (obj.scale_xz * scl_mul_x).clamp(0.001, 100.0);
                            [s, s, s]
                        },
                    };

                    let mesh_idx_opt = if let Some(&cached) = loaded_mesh_idx.get(&obj.mesh_id) {
                        cached
                    } else {
                        let loaded = placed.mesh_name.as_ref().and_then(|mname| {
                            let key = Path::new(mname)
                                .file_stem()
                                .map(|s| s.to_string_lossy().to_ascii_lowercase())
                                .unwrap_or_else(|| mname.to_ascii_lowercase());
                            let ir_opt = if let Some(ms3_path) = obj_files.get(&key) {
                                let ms3_raw = fs::read(ms3_path).ok()?;
                                let ms3 = parse_ms3_with_profile(&ms3_raw, profile).ok()?;
                                let (ir, _nan_uvs, _unresolved) =
                                    ms3_to_static_ir(&ms3, mname, &resolver);
                                Some(ir)
                            } else if is_water {
                                Some(build_water_plane_ir(mname, &resolver))
                            } else if find_msh_part(&key, &msh_files).is_some() {
                                load_msh_tree_ir(&key, &msh_files, &resolver, profile)
                            } else {
                                None
                            };
                            if let Some(ir) = ir_opt {
                                // Merge textures (deduplicated by name) & materials into scene arrays.
                                let mut local_tex_map: Vec<usize> =
                                    Vec::with_capacity(ir.textures.len());
                                for t in ir.textures {
                                    if let Some(&existing) = tex_by_name.get(&t.name) {
                                        local_tex_map.push(existing);
                                    } else {
                                        let idx = textures.len();
                                        tex_by_name.insert(t.name.clone(), idx);
                                        textures.push(t);
                                        local_tex_map.push(idx);
                                    }
                                }
                                let mat_base = materials.len();
                                for mut m in ir.materials {
                                    m.base_color_texture = m
                                        .base_color_texture
                                        .and_then(|ti| local_tex_map.get(ti).copied());
                                    materials.push(m);
                                }
                                let mut remapped_prims = Vec::with_capacity(ir.primitives.len());
                                for mut pr in ir.primitives {
                                    pr.material_index += mat_base;
                                    remapped_prims.push(pr);
                                }
                                if remapped_prims.is_empty() {
                                    return None;
                                }
                                let mi = meshes.len();
                                meshes.push((mname.clone(), remapped_prims));
                                unique_object_meshes += 1;
                                return Some((mi, false));
                            }

                            // Procedural ground grass: `Objects\GR*.MS3` -> `Texture/<stem>.jit`
                            // synthesized as a double-sided crossed-quad (X-card) MASK mesh.
                            if opts.include_grass && key.starts_with("gr") {
                                let jit_path = grass_tex_dir.join(format!("{key}.jit"));
                                if jit_path.is_file() {
                                    let raw_jit = fs::read(&jit_path).ok()?;
                                    let dec = decode_jit(&raw_jit).ok()?;
                                    let tex_idx = if let Some(&existing) = tex_by_name.get(&key) {
                                        existing
                                    } else {
                                        let idx = textures.len();
                                        tex_by_name.insert(key.clone(), idx);
                                        textures.push(TextureIr {
                                            name: key.clone(),
                                            width: dec.header.width,
                                            height: dec.header.height,
                                            rgba8: dec.rgba,
                                        });
                                        idx
                                    };
                                    let mat_idx = materials.len();
                                    materials.push(MaterialIr {
                                        name: format!("{key}_grass_mat"),
                                        base_color_factor: [1.0, 1.0, 1.0, 1.0],
                                        base_color_texture: Some(tex_idx),
                                        double_sided: true,
                                        alpha_mode: AlphaModeIr::Mask { cutoff: 0.5 },
                                        unresolved_texture: None,
                                    });
                                    let grass_prim = MeshPrimitiveIr {
                                        material_index: mat_idx,
                                        // Two intersecting vertical quads (X-card), 1.0 m wide x 1.0 m tall
                                        positions: vec![
                                            [-0.5, 0.0, 0.0],
                                            [0.5, 0.0, 0.0],
                                            [0.5, 1.0, 0.0],
                                            [-0.5, 1.0, 0.0],
                                            [0.0, 0.0, -0.5],
                                            [0.0, 0.0, 0.5],
                                            [0.0, 1.0, 0.5],
                                            [0.0, 1.0, -0.5],
                                        ],
                                        normals: vec![[0.0, 1.0, 0.0]; 8],
                                        uvs: vec![
                                            [0.0, 1.0],
                                            [1.0, 1.0],
                                            [1.0, 0.0],
                                            [0.0, 0.0],
                                            [0.0, 1.0],
                                            [1.0, 1.0],
                                            [1.0, 0.0],
                                            [0.0, 0.0],
                                        ],
                                        uvs1: None,
                                        colors_rgba8: None,
                                        indices: vec![0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7],
                                    };
                                    let mi = meshes.len();
                                    meshes.push((mname.clone(), vec![grass_prim]));
                                    unique_object_meshes += 1;
                                    return Some((mi, true));
                                }
                            }
                            None
                        });
                        loaded_mesh_idx.insert(obj.mesh_id, loaded);
                        loaded
                    };

                    let resolved = mesh_idx_opt.is_some();
                    if let Some((mi, is_grass)) = mesh_idx_opt {
                        objects_placed += 1;
                        if is_grass {
                            grass_instances_placed += 1;
                        }
                        let node_name = format!(
                            "{}_{:04}",
                            placed.mesh_name.as_deref().unwrap_or("obj"),
                            inst_i
                        );
                        nodes.push(SceneNodeIr {
                            name: node_name,
                            mesh_index: mi,
                            translation: placed.translation,
                            rotation_xyzw: placed.rotation_xyzw,
                            scale: placed.scale,
                        });
                    } else {
                        orphan_ids.insert(obj.mesh_id);
                    }

                    objects_json.push(PlacedObjectJson {
                        mesh_id: placed.mesh_id,
                        mesh_name: placed.mesh_name,
                        resolved,
                        translation: placed.translation,
                        rotation_xyzw: placed.rotation_xyzw,
                        scale: placed.scale,
                        height_offset_m: h_off,
                    });
                }
            }

            height_offsets.sort_by(|a, b| a.total_cmp(b));
            let (off_p10, off_med, off_p90) = if !height_offsets.is_empty() {
                let n = height_offsets.len();
                (
                    Some(height_offsets[n / 10]),
                    Some(height_offsets[n / 2]),
                    Some(height_offsets[(n * 9) / 10]),
                )
            } else {
                (None, None, None)
            };

            let scene = SceneIr {
                name: name.clone(),
                meshes,
                nodes,
                materials,
                textures,
            };
            let report = SectorExportReport {
                sector: name.clone(),
                sector_x: sx,
                sector_y: sy,
                lod_used: lod,
                tile_px_used: tile_px,
                terrain_verts,
                terrain_tris,
                terrain_avg_normal_y: avg_ny,
                tile_textures_resolved: tile_resolved,
                tile_textures_missing: tile_missing,
                objects_total,
                objects_placed,
                grass_instances_placed,
                unique_object_meshes,
                objects_orphan_ids: orphan_ids.into_iter().collect(),
                object_height_offset_median: off_med,
                object_height_offset_p10: off_p10,
                object_height_offset_p90: off_p90,
                navmesh_verts: nav_verts,
                navmesh_tris: nav_tris,
                glb_bytes: 0,
                size_guard_triggered: false,
            };
            Ok((scene, report, objects_json))
        };

    let (scene, mut report, objects_json) = build_scene(opts.lod, opts.tile_px)?;
    let mut glb_bytes = write_scene_glb(&scene).map_err(|source| ConvertError::Glb {
        path: PathBuf::from(format!("{name}.glb")),
        source,
    })?;

    // Size guard: if the sector .glb exceeds `max_glb_bytes`, decimate terrain to LOD 2 + 4px tiles.
    if glb_bytes.len() > opts.max_glb_bytes && (opts.lod < 2 || opts.tile_px > 4) {
        let (scene2, mut report2, objects_json2) = build_scene(2, opts.tile_px.min(4))?;
        let glb2 = write_scene_glb(&scene2).map_err(|source| ConvertError::Glb {
            path: PathBuf::from(format!("{name}.glb")),
            source,
        })?;
        report2.glb_bytes = glb2.len();
        report2.size_guard_triggered = true;
        return Ok(SectorExportBundle {
            report: report2,
            glb_bytes: glb2,
            objects_json: objects_json2,
            att_summary,
            att_png_rgba,
            navmesh_json,
            navmesh_glb,
        });
    }

    report.glb_bytes = glb_bytes.len();
    // Ensure glb_bytes is returned cleanly.
    let _ = &mut glb_bytes;

    Ok(SectorExportBundle {
        report,
        glb_bytes,
        objects_json,
        att_summary,
        att_png_rgba,
        navmesh_json,
        navmesh_glb,
    })
}

/// Writes an RGBA8 buffer to a PNG file.
pub fn write_rgba_png(
    path: &Path,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<(), ConvertError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|source| ConvertError::Io {
            path: parent.to_path_buf(),
            source,
        })?;
    }
    let file = File::create(path).map_err(|source| ConvertError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let mut enc = png::Encoder::new(BufWriter::new(file), width, height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc
        .write_header()
        .map_err(|source| ConvertError::PngEncode {
            path: path.to_path_buf(),
            source,
        })?;
    writer
        .write_image_data(rgba)
        .map_err(|source| ConvertError::PngEncode {
            path: path.to_path_buf(),
            source,
        })?;
    Ok(())
}

/// Renders a world overview PNG (`16x16` sectors × `tile_size` px) with hill-shaded heightmap
/// and `.att` water/blocked overlay.
pub fn build_world_map_sheet(
    client_dir: &Path,
    out_path: &Path,
    sector_px: usize,
) -> Result<(u32, u32, usize), ConvertError> {
    let env_dir = aika_profile::asset_layout::dir(client_dir, "Env");
    let grid = 16usize;
    let img_dim = grid * sector_px;
    let mut rgba = vec![0u8; img_dim * img_dim * 4];
    for p in rgba.as_chunks_mut::<4>().0 {
        p.copy_from_slice(&[18, 22, 28, 255]);
    }

    let mut rendered_sectors = 0usize;
    for sy in 0..grid {
        for sx in 0..grid {
            let name = format_sector_name(sx as u8, sy as u8);
            let hp = env_dir.join(format!("{name}.hgt"));
            let Ok(raw_h) = fs::read(&hp) else { continue };
            let Ok(hgt) = parse_hgt(&raw_h) else { continue };
            let att = fs::read(env_dir.join(format!("{name}.att")))
                .ok()
                .and_then(|r| parse_att(&r).ok());
            rendered_sectors += 1;

            for py in 0..sector_px {
                let hz = (py * SECTOR_GRID_DIM) / sector_px;
                let hzm = hz.saturating_sub(1);
                let hzp = (hz + 1).min(SECTOR_GRID_DIM - 1);
                // Flip Y in image so North (+Z or sy+1) is upward.
                let gy = (grid - 1 - sy) * sector_px + (sector_px - 1 - py);
                for px in 0..sector_px {
                    let hx = (px * SECTOR_GRID_DIM) / sector_px;
                    let hxm = hx.saturating_sub(1);
                    let hxp = (hx + 1).min(SECTOR_GRID_DIM - 1);
                    let gx = sx * sector_px + px;

                    let h = hgt.heights[hz * SECTOR_GRID_DIM + hx] as f32 * HEIGHT_SCALE;
                    let dhdx = (hgt.heights[hz * SECTOR_GRID_DIM + hxp]
                        - hgt.heights[hz * SECTOR_GRID_DIM + hxm])
                        as f32
                        * HEIGHT_SCALE;
                    let dhdz = (hgt.heights[hzp * SECTOR_GRID_DIM + hx]
                        - hgt.heights[hzm * SECTOR_GRID_DIM + hx])
                        as f32
                        * HEIGHT_SCALE;
                    let nx = -dhdx;
                    let ny = 2.0f32;
                    let nz = -dhdz;
                    let nlen = (nx * nx + ny * ny + nz * nz).sqrt();
                    let shade = ((nx * 0.55 + ny * 0.72 + nz * 0.42) / nlen).clamp(0.25, 1.15);

                    // Hypsometric base tint
                    let (mut r, mut g, mut b) = if h < -0.5 {
                        (32.0, 76.0, 148.0)
                    } else if h < 15.0 {
                        (76.0, 132.0, 74.0)
                    } else if h < 45.0 {
                        (134.0, 126.0, 88.0)
                    } else {
                        (182.0, 178.0, 172.0)
                    };

                    if let Some(ref a) = att {
                        let av = a.cells[hz * SECTOR_GRID_DIM + hx];
                        if (av & att_flags::FISHING_ALLOWED) != 0 {
                            r = 16.0;
                            g = 48.0;
                            b = 132.0;
                        } else if (av & att_flags::SUBMERGED_BASIN) != 0 {
                            r = r * 0.4 + 32.0;
                            g = g * 0.5 + 80.0;
                            b = b * 0.5 + 120.0;
                        } else if !att_flags::is_walkable(av) {
                            r *= 0.65;
                            g *= 0.65;
                            b *= 0.65;
                        }
                    }

                    let idx = (gy * img_dim + gx) * 4;
                    rgba[idx] = (r * shade).clamp(0.0, 255.0) as u8;
                    rgba[idx + 1] = (g * shade).clamp(0.0, 255.0) as u8;
                    rgba[idx + 2] = (b * shade).clamp(0.0, 255.0) as u8;
                    rgba[idx + 3] = 255;
                }
            }
        }
    }

    write_rgba_png(out_path, img_dim as u32, img_dim as u32, &rgba)?;
    Ok((img_dim as u32, img_dim as u32, rendered_sectors))
}

/// Full-client map structural + continuity + objects-on-terrain + navmesh/att audit report.
#[derive(Debug, Default, Clone, Serialize)]
pub struct ClientMapAuditReport {
    /// Number of HGT files examined.
    pub hgt_total: usize,
    /// Number of HGT files parsed successfully.
    pub hgt_ok: usize,
    /// Number of HGT files that failed parsing.
    pub hgt_failed: usize,
    /// Number of ATT files examined.
    pub att_total: usize,
    /// Number of ATT files parsed successfully.
    pub att_ok: usize,
    /// Number of empty ATT files skipped.
    pub att_skipped_empty: usize,
    /// Number of ATT files that failed parsing.
    pub att_failed: usize,
    /// Number of CLR files examined.
    pub clr_total: usize,
    /// Number of CLR files parsed successfully.
    pub clr_ok: usize,
    /// Number of CLR files that failed parsing.
    pub clr_failed: usize,
    /// Number of AKM files examined.
    pub akm_total: usize,
    /// Number of AKM files parsed successfully.
    pub akm_ok: usize,
    /// Number of AKM files that failed parsing.
    pub akm_failed: usize,
    /// Number of object placement files examined.
    pub zdat_total: usize,
    /// Number of object placement files parsed successfully.
    pub zdat_ok: usize,
    /// Number of object placement files that failed parsing.
    pub zdat_failed: usize,
    /// Whether the navigation file parsed successfully.
    pub nvi_ok: bool,
    /// Number of navigation cells.
    pub nvi_cells: usize,
    /// Number of navigation vertices.
    pub nvi_verts: usize,
    /// Number of navigation triangles.
    pub nvi_tris: usize,
    /// Number of east-west terrain seam pairs examined.
    pub akm_ew_pairs: usize,
    /// Median east-west terrain seam difference in meters.
    pub akm_ew_seam_median_m: f32,
    /// Number of east-west seam measurements equal to zero.
    pub akm_ew_seam_exact_zero: usize,
    /// Number of north-south terrain seam pairs examined.
    pub akm_ns_pairs: usize,
    /// Median north-south terrain seam difference in meters.
    pub akm_ns_seam_median_m: f32,
    /// Number of north-south seam measurements equal to zero.
    pub akm_ns_seam_exact_zero: usize,
    /// Number of source object placements.
    pub total_placed_objects: usize,
    /// Number of placements with resolved mesh references.
    pub resolved_placed_objects: usize,
    /// Number of placements with unresolved mesh references.
    pub orphan_placed_objects: usize,
    /// Number of distinct unresolved mesh identifiers.
    pub orphan_mesh_ids_unique: usize,
    /// Tenth percentile of object height offsets in meters.
    pub object_height_offset_p10_m: f32,
    /// Median object height offset in meters.
    pub object_height_offset_median_m: f32,
    /// Ninetieth percentile of object height offsets in meters.
    pub object_height_offset_p90_m: f32,
    /// Number of distinct AKM tile identifiers.
    pub akm_unique_tile_ids: usize,
    /// Number of distinct tile identifiers resolved to textures.
    pub akm_resolved_tile_ids: usize,
    /// Number of distinct tile identifiers without resolved textures.
    pub akm_orphan_tile_ids: usize,
    /// Number of covered attribute-grid cells in rasterized navigation data.
    pub nvi_cells_rasterized: usize,
    /// Percentage of covered attribute-grid cells accepted by `att_flags::is_walkable`.
    pub nvi_on_att_walkable_or_safe_pct: f32,
    /// Percentage of covered attribute-grid cells with `FISHING_ALLOWED` set.
    pub nvi_on_att_deep_water_pct: f32,
    /// Number of sectors missing companion files.
    pub sectors_missing_companions: usize,
}

fn rasterize_nvi_tri(v0: [f32; 3], v1: [f32; 3], v2: [f32; 3], mask: &mut [u8]) {
    let (x0, z0) = (v0[0], v0[2]);
    let (x1, z1) = (v1[0], v1[2]);
    let (x2, z2) = (v2[0], v2[2]);
    let minx = x0.min(x1).min(x2).floor().max(0.0) as usize;
    let maxx = (x0.max(x1).max(x2).ceil().min(255.0) as isize).max(0) as usize;
    let minz = z0.min(z1).min(z2).floor().max(0.0) as usize;
    let maxz = (z0.max(z1).max(z2).ceil().min(255.0) as isize).max(0) as usize;
    let denom = (z1 - z2) * (x0 - x2) + (x2 - x1) * (z0 - z2);
    if denom.abs() < 1e-6 {
        return;
    }
    let inv_d = 1.0 / denom;
    for z in minz..=maxz.min(255) {
        let pz = z as f32 + 0.5;
        for x in minx..=maxx.min(255) {
            let px = x as f32 + 0.5;
            let a = ((z1 - z2) * (px - x2) + (x2 - x1) * (pz - z2)) * inv_d;
            let b = ((z2 - z0) * (px - x2) + (x0 - x2) * (pz - z2)) * inv_d;
            let c = 1.0 - a - b;
            if a >= -1e-4 && b >= -1e-4 && c >= -1e-4 {
                mask[z * SECTOR_GRID_DIM + x] = 1;
            }
        }
    }
}

/// Runs a 100% client-wide audit of all map/terrain/placement/navmesh files.
pub fn audit_client_maps(client_dir: &Path, profile: &VersionProfile) -> ClientMapAuditReport {
    let mut rep = ClientMapAuditReport::default();
    let env_dir = aika_profile::asset_layout::dir(client_dir, "Env");
    let Ok(rd) = fs::read_dir(&env_dir) else {
        return rep;
    };

    let mut hgts: HashMap<(u8, u8), HgtFile> = HashMap::new();
    let mut akms: HashMap<(u8, u8), AkmFile> = HashMap::new();
    let mut atts: HashMap<(u8, u8), AttFile> = HashMap::new();
    let mut zdats: Vec<((u8, u8), aika_formats::map::ZDatFile)> = Vec::new();
    let mut seen_tile_ids: BTreeSet<u16> = BTreeSet::new();

    for ent in rd.flatten() {
        let p = ent.path();
        if !p.is_file() {
            continue;
        }
        let fname = p
            .file_name()
            .map(|s| s.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        let ext = p
            .extension()
            .map(|s| s.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        match ext.as_str() {
            "hgt" => {
                rep.hgt_total += 1;
                if let Ok(raw) = fs::read(&p) {
                    if let Ok(h) = parse_hgt(&raw) {
                        rep.hgt_ok += 1;
                        if h.width == SECTOR_GRID_DIM {
                            if let Some(c) = parse_sector_id(&fname) {
                                hgts.insert(c, h);
                            }
                        }
                    } else {
                        rep.hgt_failed += 1;
                    }
                } else {
                    rep.hgt_failed += 1;
                }
            }
            "att" => {
                rep.att_total += 1;
                if let Ok(raw) = fs::read(&p) {
                    if raw.is_empty() {
                        rep.att_skipped_empty += 1;
                    } else if let Ok(a) = parse_att(&raw) {
                        rep.att_ok += 1;
                        if let Some(c) = parse_sector_id(&fname) {
                            atts.insert(c, a);
                        }
                    } else {
                        rep.att_failed += 1;
                    }
                } else {
                    rep.att_failed += 1;
                }
            }
            "clr" => {
                rep.clr_total += 1;
                if let Ok(raw) = fs::read(&p) {
                    if parse_clr(&raw).is_ok() {
                        rep.clr_ok += 1;
                    } else {
                        rep.clr_failed += 1;
                    }
                } else {
                    rep.clr_failed += 1;
                }
            }
            "akm" => {
                rep.akm_total += 1;
                if let Ok(raw) = fs::read(&p) {
                    if let Ok(a) = parse_akm(&raw) {
                        rep.akm_ok += 1;
                        for t in &a.tiles {
                            if t.layer0_tile_id != 0 && t.layer0_tile_id < 4095 {
                                seen_tile_ids.insert(t.layer0_tile_id);
                            }
                            if t.layer1_tile_id != 0 && t.layer1_tile_id < 4095 {
                                seen_tile_ids.insert(t.layer1_tile_id);
                            }
                        }
                        if let Some(c) = parse_sector_id(&fname) {
                            akms.insert(c, a);
                        }
                    } else {
                        rep.akm_failed += 1;
                    }
                } else {
                    rep.akm_failed += 1;
                }
            }
            "dat" if fname.starts_with("z01") => {
                rep.zdat_total += 1;
                if let Ok(raw) = fs::read(&p) {
                    if let Ok(z) = parse_zdat(&raw) {
                        rep.zdat_ok += 1;
                        if let Some(c) = parse_sector_id(&fname) {
                            zdats.push((c, z));
                        }
                    } else {
                        rep.zdat_failed += 1;
                    }
                } else {
                    rep.zdat_failed += 1;
                }
            }
            _ => {}
        }
    }

    // Tile ID resolution check against LTile/MTile/STile.
    let mut tile_stems: BTreeSet<String> = BTreeSet::new();
    for dir_name in ["LTile", "MTile", "STile"] {
        if let Ok(trd) = fs::read_dir(env_dir.join(dir_name)) {
            for e in trd.flatten() {
                if let Some(st) = e.path().file_stem() {
                    tile_stems.insert(st.to_string_lossy().to_ascii_lowercase());
                }
            }
        }
    }
    rep.akm_unique_tile_ids = seen_tile_ids.len();
    for tid in &seen_tile_ids {
        if let Some((aa, bb, v)) = decode_akm_tile_id(*tid) {
            if tile_stems.contains(&format!("tile{aa:02}{bb:02}{v}"))
                || tile_stems.contains(&format!("mtile{aa:02}{bb:02}{v}"))
            {
                rep.akm_resolved_tile_ids += 1;
            } else {
                rep.akm_orphan_tile_ids += 1;
            }
        } else {
            rep.akm_orphan_tile_ids += 1;
        }
    }

    // Adjacent-sector AKM 129x129 seam check.
    let mut ew_seams: Vec<f32> = Vec::new();
    let mut ns_seams: Vec<f32> = Vec::new();
    for (&(sx, sy), a1) in &akms {
        if let Some(a2) = akms.get(&(sx + 1, sy)) {
            let mean_m: f32 = (0..AKM_HEIGHT_DIM)
                .map(|r| {
                    (a1.vertex_heights[r * AKM_HEIGHT_DIM + 128]
                        - a2.vertex_heights[r * AKM_HEIGHT_DIM])
                        .abs() as f32
                        * HEIGHT_SCALE
                })
                .sum::<f32>()
                / AKM_HEIGHT_DIM as f32;
            if mean_m == 0.0 {
                rep.akm_ew_seam_exact_zero += 1;
            }
            ew_seams.push(mean_m);
        }
        if let Some(a2) = akms.get(&(sx, sy + 1)) {
            let mean_m: f32 = (0..AKM_HEIGHT_DIM)
                .map(|c| {
                    (a1.vertex_heights[128 * AKM_HEIGHT_DIM + c] - a2.vertex_heights[c]).abs()
                        as f32
                        * HEIGHT_SCALE
                })
                .sum::<f32>()
                / AKM_HEIGHT_DIM as f32;
            if mean_m == 0.0 {
                rep.akm_ns_seam_exact_zero += 1;
            }
            ns_seams.push(mean_m);
        }
    }
    ew_seams.sort_by(|a, b| a.total_cmp(b));
    ns_seams.sort_by(|a, b| a.total_cmp(b));
    rep.akm_ew_pairs = ew_seams.len();
    rep.akm_ns_pairs = ns_seams.len();
    if !ew_seams.is_empty() {
        rep.akm_ew_seam_median_m = ew_seams[ew_seams.len() / 2];
    }
    if !ns_seams.is_empty() {
        rep.akm_ns_seam_median_m = ns_seams[ns_seams.len() / 2];
    }

    // Objects-on-terrain + orphan check.
    let mesh_id_map = load_mesh_id_map(client_dir, profile);
    let obj_files = build_objects_index(client_dir);
    let msh_files = build_msh_index(client_dir);
    let mut orphan_ids: BTreeSet<u32> = BTreeSet::new();
    let mut offsets: Vec<f32> = Vec::new();
    for ((sx, sy), zd) in &zdats {
        let h_opt = hgts.get(&(*sx, *sy));
        for obj in &zd.objects {
            rep.total_placed_objects += 1;
            let resolved = mesh_id_map.get(&obj.mesh_id).is_some_and(|mname| {
                let key = Path::new(mname)
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_ascii_lowercase())
                    .unwrap_or_else(|| mname.to_ascii_lowercase());
                obj_files.contains_key(&key)
                    || obj.mesh_id == 5202
                    || obj.mesh_id == 5203
                    || mname.to_ascii_uppercase().contains("WATER")
                    || find_msh_part(&key, &msh_files).is_some()
                    || (key.starts_with("gr")
                        && aika_profile::asset_layout::dir(client_dir, "Texture")
                            .join(format!("{key}.jit"))
                            .is_file())
            });
            if resolved {
                rep.resolved_placed_objects += 1;
            } else {
                rep.orphan_placed_objects += 1;
                orphan_ids.insert(obj.mesh_id);
            }
            if let Some(h) = h_opt {
                offsets.push(obj.pos_y - h.sample_bilinear_y(obj.pos_x, obj.pos_z));
            }
        }
    }
    rep.orphan_mesh_ids_unique = orphan_ids.len();
    offsets.sort_by(|a, b| a.total_cmp(b));
    if !offsets.is_empty() {
        let n = offsets.len();
        rep.object_height_offset_p10_m = offsets[n / 10];
        rep.object_height_offset_median_m = offsets[n / 2];
        rep.object_height_offset_p90_m = offsets[(n * 9) / 10];
    }

    // NaviMeshData.nvi audit + .att overlap.
    let nvi_path = env_dir.join("NaviMeshData.nvi");
    if let Ok(raw) = fs::read(&nvi_path) {
        if let Ok(nvi) = parse_nvi(&raw) {
            rep.nvi_ok = true;
            rep.nvi_cells = nvi.cells.len();
            rep.nvi_verts = nvi.cells.iter().map(|c| c.vertices.len()).sum();
            rep.nvi_tris = nvi.cells.iter().map(|c| c.triangles.len()).sum();

            let mut by_sec: HashMap<(u8, u8), Vec<usize>> = HashMap::new();
            for (ci, c) in nvi.cells.iter().enumerate() {
                if c.sector_x <= 255 && c.sector_y <= 255 {
                    by_sec
                        .entry((c.sector_x as u8, c.sector_y as u8))
                        .or_default()
                        .push(ci);
                }
            }
            let mut nvi_total_px = 0usize;
            let mut nvi_walk_px = 0usize;
            let mut nvi_deep_water_px = 0usize;
            for ((sx, sy), cell_idxs) in by_sec {
                let Some(att) = atts.get(&(sx, sy)) else {
                    continue;
                };
                let mut mask = vec![0u8; SECTOR_GRID_DIM * SECTOR_GRID_DIM];
                for ci in cell_idxs {
                    let c = &nvi.cells[ci];
                    for &[i0, i1, i2] in &c.triangles {
                        rasterize_nvi_tri(
                            c.vertices[i0 as usize],
                            c.vertices[i1 as usize],
                            c.vertices[i2 as usize],
                            &mut mask,
                        );
                    }
                }
                for (i, &m) in mask.iter().enumerate() {
                    if m != 0 {
                        nvi_total_px += 1;
                        let av = att.cells[i];
                        if att_flags::is_walkable(av) {
                            nvi_walk_px += 1;
                        }
                        if (av & att_flags::FISHING_ALLOWED) != 0 {
                            nvi_deep_water_px += 1;
                        }
                    }
                }
            }
            rep.nvi_cells_rasterized = nvi_total_px;
            if nvi_total_px > 0 {
                rep.nvi_on_att_walkable_or_safe_pct =
                    (nvi_walk_px as f32 * 100.0) / nvi_total_px as f32;
                rep.nvi_on_att_deep_water_pct =
                    (nvi_deep_water_px as f32 * 100.0) / nvi_total_px as f32;
            }
        }
    }

    if let Ok(invs) = discover_sectors(client_dir) {
        rep.sectors_missing_companions = invs
            .iter()
            .filter(|s| !(s.has_hgt && s.has_akm && s.has_att && s.has_clr && s.has_dat))
            .count();
    }

    rep
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_tile_rotated_matches_aika_dat_00712390() {
        // 2x2 tile with distinct corners: TL=1, TR=2, BL=3, BR=4
        let tile = [
            [1, 0, 0, 255],
            [2, 0, 0, 255],
            [3, 0, 0, 255],
            [4, 0, 0, 255],
        ];
        let expected: [(u8, [u8; 4]); 8] = [
            (0, [1, 3, 2, 4]), // identity
            (1, [2, 1, 4, 3]), // 90 deg CCW
            (2, [4, 2, 3, 1]), // 180 deg
            (3, [3, 4, 1, 2]), // 270 deg CCW
            (4, [1, 2, 3, 4]), // transpose
            (5, [3, 1, 4, 2]), // 90 deg CW + flip
            (6, [4, 3, 2, 1]), // anti-transpose
            (7, [2, 4, 1, 3]), // H-flip
        ];
        for (rot, exp) in expected {
            let v00 = sample_tile_rotated(&tile, 2, 0, 0, rot)[0];
            let v01 = sample_tile_rotated(&tile, 2, 0, 1, rot)[0];
            let v10 = sample_tile_rotated(&tile, 2, 1, 0, rot)[0];
            let v11 = sample_tile_rotated(&tile, 2, 1, 1, rot)[0];
            assert_eq!([v00, v01, v10, v11], exp, "mismatch for rot={rot}");
        }
    }

    #[test]
    fn ttile_uv_rect_matches_aika_dat_00711450() {
        assert_eq!(ttile_uv_rect(0), [0.0, 0.0, 1.0, 1.0]);
        assert_eq!(ttile_uv_rect(1), [0.0, 0.0, 0.5, 0.5]);
        assert_eq!(ttile_uv_rect(5), [0.0, 0.0, 0.5, 0.25]);
        assert_eq!(ttile_uv_rect(13), [0.0, 0.0, 0.25, 0.5]);
        assert_eq!(ttile_uv_rect(21), [0.0, 0.0, 0.25, 0.25]);
        assert_eq!(ttile_uv_rect(37), [0.0, 0.0, 0.2, 0.2]);
        assert_eq!(ttile_uv_rect(62), [0.0, 0.0, 1.0 / 6.0, 1.0 / 6.0]);
        let r97 = ttile_uv_rect(97);
        assert!((r97[0] - 5.0 / 6.0).abs() < 1e-5 && (r97[2] - 1.0).abs() < 1e-5);
    }
}
