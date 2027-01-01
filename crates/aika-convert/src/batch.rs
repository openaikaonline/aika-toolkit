//! Parallel, resumable full-client batch converter (`aika-convert all`).
//!
//! Uses `std::thread::scope` with an atomic work queue so zero extra threading
//! dependencies are needed. Supports `--resume` (skips already-written non-empty outputs)
//! and writes a consolidated JSON report per kind.

use crate::animations::{build_events_sidecar, load_animations_for_character};
use crate::character::{assemble_skinned_character, load_character_from_target};
use crate::effects::{audit_client_effects, export_effect_samples};
use crate::glb::write_skinned_character_glb;
use crate::maps::{SectorExportOptions, assemble_sector_scene, discover_sectors, write_rgba_png};
use crate::meshes::{TextureResolver, collect_ms3_files, convert_ms3_bytes_to_glb};
use crate::tables::{TableKind, export_table_json_with_policy};
use crate::ui::export_ui_assets;
use crate::{ConvertError, convert_jit_to_png, write_manifest_json};
use aika_formats::naming::{NameCollision, NameRegistry, to_snake_case};
use aika_formats::table::ChecksumPolicy;
use aika_profile::VersionProfile;
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

/// Category of assets processed by the full-client batch converter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum BatchKind {
    /// Texture images.
    Textures,
    /// Structured client tables.
    Tables,
    /// Static meshes.
    Meshes,
    /// Assembled skinned characters.
    Characters,
    /// Skeletal animations.
    Animations,
    /// Map sectors.
    Maps,
    /// Visual effects.
    Effects,
    /// User-interface assets.
    Ui,
}

impl BatchKind {
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "textures" | "texture" => Some(Self::Textures),
            "tables" | "table" => Some(Self::Tables),
            "meshes" | "mesh" => Some(Self::Meshes),
            "characters" | "character" => Some(Self::Characters),
            "animations" | "animation" => Some(Self::Animations),
            "maps" | "map" => Some(Self::Maps),
            "effects" | "effect" => Some(Self::Effects),
            "ui" => Some(Self::Ui),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Textures => "textures",
            Self::Tables => "tables",
            Self::Meshes => "meshes",
            Self::Characters => "characters",
            Self::Animations => "animations",
            Self::Maps => "maps",
            Self::Effects => "effects",
            Self::Ui => "ui",
        }
    }
}

/// One item that failed batch conversion.
#[derive(Debug, Clone, Serialize)]
pub struct BatchFailure {
    /// Source item that could not be converted.
    pub item: String,
    /// Error reported for the item.
    pub error: String,
}

/// Outcome and measurements for one batch category.
#[derive(Debug, Clone, Serialize)]
pub struct BatchKindReport {
    /// Batch category represented by this report.
    pub kind: String,
    /// Number of items considered.
    pub total: usize,
    /// Number of items converted successfully.
    pub converted: usize,
    /// Number of items skipped.
    pub skipped: usize,
    /// Number of items that failed conversion.
    pub failed: usize,
    /// Total size in bytes of files present in the category output directory.
    pub output_bytes: u64,
    /// Elapsed processing time in seconds.
    pub elapsed_secs: f64,
    /// Exported-name collisions resolved during the batch.
    pub collisions: Vec<NameCollision>,
    /// Per-item conversion failures.
    pub failures: Vec<BatchFailure>,
}

fn dir_bytes(path: &Path) -> u64 {
    let mut sum = 0u64;
    if let Ok(rd) = fs::read_dir(path) {
        for ent in rd.flatten() {
            let p = ent.path();
            if p.is_dir() {
                sum += dir_bytes(&p);
            } else if let Ok(m) = p.metadata() {
                sum += m.len();
            }
        }
    }
    sum
}

fn is_nonempty_file(p: &Path) -> bool {
    fs::metadata(p)
        .map(|m| m.is_file() && m.len() > 0)
        .unwrap_or(false)
}

fn run_parallel<T, F>(
    items: &[T],
    jobs: usize,
    label_of: impl Fn(&T) -> String + Sync,
    f: F,
) -> (usize, usize, Vec<BatchFailure>)
where
    T: Sync,
    F: Fn(&T) -> Result<bool, String> + Sync,
{
    let workers = jobs.max(1).min(items.len().max(1));
    let next = AtomicUsize::new(0);
    let converted = AtomicUsize::new(0);
    let skipped = AtomicUsize::new(0);
    let failures: Mutex<Vec<BatchFailure>> = Mutex::new(Vec::new());

    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                loop {
                    let idx = next.fetch_add(1, Ordering::Relaxed);
                    if idx >= items.len() {
                        break;
                    }
                    let item = &items[idx];
                    match f(item) {
                        Ok(true) => {
                            converted.fetch_add(1, Ordering::Relaxed);
                        }
                        Ok(false) => {
                            skipped.fetch_add(1, Ordering::Relaxed);
                        }
                        Err(err) => {
                            if let Ok(mut guard) = failures.lock() {
                                guard.push(BatchFailure {
                                    item: label_of(item),
                                    error: err,
                                });
                            }
                        }
                    }
                }
            });
        }
    });

    let fails = failures.into_inner().unwrap_or_default();
    (
        converted.load(Ordering::Relaxed),
        skipped.load(Ordering::Relaxed),
        fails,
    )
}

/// Runs batch conversion for one [`BatchKind`] with `jobs` worker threads and optional `--resume`.
pub fn run_batch_kind(
    kind: BatchKind,
    client_dir: &Path,
    profile: &VersionProfile,
    out_root: &Path,
    jobs: usize,
    resume: bool,
    table_policy: ChecksumPolicy,
) -> Result<BatchKindReport, ConvertError> {
    let t0 = Instant::now();
    let kind_dir = out_root.join(kind.as_str());
    fs::create_dir_all(&kind_dir).map_err(|source| ConvertError::Io {
        path: kind_dir.clone(),
        source,
    })?;

    let mut registry = NameRegistry::new();

    let (total, converted, skipped, failures) = match kind {
        BatchKind::Textures => {
            let mut jits = crate::collect_jit_files(client_dir)?;
            jits.sort();
            let items: Vec<(String, String)> = jits
                .iter()
                .filter_map(|p| {
                    p.strip_prefix(client_dir).ok().map(|r| {
                        let orig = r.to_string_lossy().replace('\\', "/");
                        let exported = registry.register_path(&orig, Some("png"), "texture");
                        (orig, exported)
                    })
                })
                .collect();
            let (c, s, f) = run_parallel(
                &items,
                jobs,
                |(rel, _)| rel.clone(),
                |(rel, exported)| {
                    let dst = kind_dir.join(exported);
                    let src = client_dir.join(rel);
                    if resume && is_nonempty_file(&dst) {
                        return Ok(false);
                    }
                    convert_jit_to_png(&src, &dst)
                        .map(|_| true)
                        .map_err(|e| e.to_string())
                },
            );
            let _ = write_manifest_json(&registry, &kind_dir);
            (items.len(), c, s, f)
        }
        BatchKind::Tables => {
            let items: Vec<String> = TableKind::ALL
                .iter()
                .map(|k| {
                    let cname = k.canonical_name();
                    registry.register_path(
                        &k.resolve_path(client_dir, profile)
                            .to_string_lossy()
                            .replace('\\', "/"),
                        Some("json"),
                        "table",
                    );
                    cname.to_string()
                })
                .collect();
            let (c, s, f) = run_parallel(
                &items,
                jobs,
                |name| name.clone(),
                |name| {
                    let Some(tk) = TableKind::ALL.iter().find(|k| k.canonical_name() == name)
                    else {
                        return Err(format!("unknown table {name}"));
                    };
                    let dst = kind_dir.join(format!("{name}.json"));
                    if resume && is_nonempty_file(&dst) {
                        return Ok(false);
                    }
                    let src = aika_profile::asset_layout::resolve(
                        client_dir,
                        &tk.resolve_path(client_dir, profile).to_string_lossy(),
                    );
                    let raw = fs::read(&src).map_err(|e| format!("{}: {e}", src.display()))?;
                    let (_meta, bytes) =
                        export_table_json_with_policy(*tk, &raw, profile, &src, table_policy)
                            .map_err(|e| e.to_string())?;
                    fs::write(&dst, bytes).map_err(|e| format!("{}: {e}", dst.display()))?;
                    Ok(true)
                },
            );
            let _ = write_manifest_json(&registry, &kind_dir);
            (items.len(), c, s, f)
        }
        BatchKind::Meshes => {
            let mut ms3s = Vec::new();
            for sub in ["Objects", "Effect", "Mesh"] {
                let d = aika_profile::asset_layout::dir(client_dir, sub);
                if d.is_dir()
                    && let Ok(found) = collect_ms3_files(&d)
                {
                    ms3s.extend(found);
                }
            }
            ms3s.sort();
            let items: Vec<(String, String)> = ms3s
                .iter()
                .filter_map(|p| {
                    p.strip_prefix(client_dir).ok().map(|r| {
                        let orig = r.to_string_lossy().replace('\\', "/");
                        let exported = registry.register_path(&orig, Some("glb"), "mesh");
                        (orig, exported)
                    })
                })
                .collect();
            let resolver = TextureResolver::from_client_dir(client_dir);
            let (c, s, f) = run_parallel(
                &items,
                jobs,
                |(rel, _)| rel.clone(),
                |(rel, exported)| {
                    let src = client_dir.join(rel);
                    let dst = kind_dir.join(exported);
                    if resume && is_nonempty_file(&dst) {
                        return Ok(false);
                    }
                    let raw = fs::read(&src).map_err(|e| format!("{}: {e}", src.display()))?;
                    let stem = src
                        .file_stem()
                        .map(|x| x.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "mesh".into());
                    let (glb_opt, _rec) =
                        convert_ms3_bytes_to_glb(&raw, rel, &stem, profile, &resolver)
                            .map_err(|e| e.to_string())?;
                    let Some(glb) = glb_opt else {
                        return Ok(false);
                    };
                    if let Some(p) = dst.parent() {
                        let _ = fs::create_dir_all(p);
                    }
                    fs::write(&dst, glb).map_err(|e| format!("{}: {e}", dst.display()))?;
                    Ok(true)
                },
            );
            let _ = write_manifest_json(&registry, &kind_dir);
            (items.len(), c, s, f)
        }
        BatchKind::Characters | BatchKind::Animations => {
            let mut bons = Vec::new();
            collect_ext_files(
                &aika_profile::asset_layout::dir(client_dir, "Ani"),
                "bon",
                &mut bons,
            );
            bons.sort();
            let mut pairs: Vec<(String, String)> = bons
                .iter()
                .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
                .map(|skel| {
                    let exp =
                        registry.register_path(&format!("{skel}.bon"), Some("glb"), kind.as_str());
                    (skel, exp)
                })
                .collect();
            pairs.sort_by(|a, b| a.0.cmp(&b.0));
            let resolver = TextureResolver::from_client_dir(client_dir);
            let with_anims = kind == BatchKind::Animations;
            let (c, s, f) = run_parallel(
                &pairs,
                jobs,
                |(skel, _)| skel.clone(),
                |(skel, exported)| {
                    let dst = kind_dir.join(exported);
                    if resume && is_nonempty_file(&dst) {
                        return Ok(false);
                    }
                    let (name, bon, parts) = load_character_from_target(
                        &to_snake_case(skel),
                        client_dir,
                        profile,
                        &resolver,
                    )
                    .map_err(|e| e.to_string())?;
                    if parts.is_empty() {
                        return Ok(false);
                    }
                    let mut ch = assemble_skinned_character(&name, bon.as_ref(), &parts);
                    if with_anims {
                        let prefix = if name.len() >= 4 { &name[..4] } else { &name };
                        ch.animations = load_animations_for_character(
                            client_dir,
                            prefix,
                            profile,
                            ch.bones.len(),
                            None,
                            false,
                        )
                        .map_err(|e| e.to_string())?;
                    }
                    let glb = write_skinned_character_glb(&ch).map_err(|e| e.to_string())?;
                    fs::write(&dst, glb).map_err(|e| format!("{}: {e}", dst.display()))?;
                    if with_anims && !ch.animations.is_empty() {
                        let ev = build_events_sidecar(&ch.animations);
                        if let Ok(txt) = serde_json::to_string_pretty(&ev) {
                            let _ = fs::write(dst.with_extension("events.json"), txt);
                        }
                    }
                    Ok(true)
                },
            );
            let _ = write_manifest_json(&registry, &kind_dir);
            (pairs.len(), c, s, f)
        }
        BatchKind::Maps => {
            let sectors = discover_sectors(client_dir)?;
            let mut pairs: Vec<(String, String)> = sectors
                .iter()
                .map(|s| {
                    let exp = registry.register(&s.name, "map");
                    (s.name.clone(), exp)
                })
                .collect();
            pairs.sort_by(|a, b| a.0.cmp(&b.0));
            let opts = SectorExportOptions::default();
            let (c, s, f) = run_parallel(
                &pairs,
                jobs,
                |(sec_name, _)| sec_name.clone(),
                |(sec_name, out_stem)| {
                    let dst = kind_dir.join(format!("{out_stem}.glb"));
                    if resume && is_nonempty_file(&dst) {
                        return Ok(false);
                    }
                    let Some((sx, sy)) = crate::maps::parse_sector_id(sec_name) else {
                        return Err(format!("invalid sector {sec_name}"));
                    };
                    let bundle = assemble_sector_scene(client_dir, profile, sx, sy, &opts)
                        .map_err(|e| e.to_string())?;
                    fs::write(&dst, &bundle.glb_bytes)
                        .map_err(|e| format!("{}: {e}", dst.display()))?;
                    if let Ok(txt) = serde_json::to_string_pretty(&bundle.objects_json) {
                        let _ = fs::write(kind_dir.join(format!("{out_stem}_objects.json")), txt);
                    }
                    if let Some(ref att_sum) = bundle.att_summary
                        && let Ok(txt) = serde_json::to_string_pretty(att_sum)
                    {
                        let _ = fs::write(kind_dir.join(format!("{out_stem}_att.json")), txt);
                    }
                    if let Some((w, h, ref rgba)) = bundle.att_png_rgba {
                        let _ = write_rgba_png(
                            &kind_dir.join(format!("{out_stem}_att.png")),
                            w,
                            h,
                            rgba,
                        );
                    }
                    Ok(true)
                },
            );
            let _ = write_manifest_json(&registry, &kind_dir);
            (pairs.len(), c, s, f)
        }
        BatchKind::Effects => {
            let audit = audit_client_effects(client_dir);
            let _ = fs::write(
                kind_dir.join("effects_audit.json"),
                serde_json::to_string_pretty(&audit).unwrap_or_default(),
            );
            let exported = export_effect_samples(client_dir, profile, &kind_dir, 40)?;
            (exported.len(), exported.len(), 0, Vec::new())
        }
        BatchKind::Ui => {
            let rep = export_ui_assets(client_dir, profile, &kind_dir, 200)?;
            let _ = fs::write(
                kind_dir.join("ui_report.json"),
                serde_json::to_string_pretty(&rep).unwrap_or_default(),
            );
            let count =
                rep.atlases_exported + rep.dat_files_exported + rep.scene_layouts_exported.len();
            (count, count, 0, Vec::new())
        }
    };

    let output_bytes = dir_bytes(&kind_dir);
    let elapsed_secs = t0.elapsed().as_secs_f64();

    Ok(BatchKindReport {
        kind: kind.as_str().to_string(),
        total,
        converted,
        skipped,
        failed: failures.len(),
        output_bytes,
        elapsed_secs,
        collisions: registry.into_manifest().collisions,
        failures,
    })
}

fn collect_ext_files(root: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    if let Ok(rd) = fs::read_dir(root) {
        for ent in rd.flatten() {
            let p = ent.path();
            if p.is_dir() {
                if let Some(name) = ent.file_name().to_str()
                    && aika_profile::is_skipped_dir_name(name)
                {
                    continue;
                }
                collect_ext_files(&p, ext, out);
            } else if p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext)) {
                out.push(p);
            }
        }
    }
}
