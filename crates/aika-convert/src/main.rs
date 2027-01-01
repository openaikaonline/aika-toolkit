//! CLI converter for Aika Online assets (`aika-convert`).

use aika_convert::{
    assemble_sector_scene, assemble_skinned_character, audit_client_an2, audit_client_bon_and_msh,
    audit_client_effects, audit_client_maps, build_animation_filmstrip,
    build_character_contact_sheet, build_contact_sheet, build_events_sidecar,
    build_mesh_contact_sheet, build_world_map_sheet, convert_client_to_pack_with_policy,
    convert_jit_to_png, convert_ms3_batch, convert_texture_dir, default_test_pose_rotations,
    discover_sectors, evaluate_animation_frame, evaluate_clip_motion_sanity, evaluate_skinned_pose,
    export_effect_samples, export_table_json_with_policy, export_ui_assets,
    extract_audio_and_inventory, load_animations_for_character,
    load_animations_for_character_with_fps, load_character_from_target, lock_root_clips,
    measure_bind_pose_error, measure_edge_stretch_ratio, ms3_to_static_ir, parse_bon,
    parse_ms3_with_profile, parse_sector_id, resolve_bon_path, resolve_mesh_target, run_batch_kind,
    to_snake_case, validate_cross_references_with_policy, write_manifest_json, write_rgba_png,
    write_skinned_character_glb, BatchKind, ChecksumPolicy, ConvertError, NameRegistry,
    SectorExportOptions, TableKind, TextureResolver, AN2_DEFAULT_FPS,
};
use aika_profile::{
    resolve_client, DetectionOutcome, ProfileRegistry, ResolvedClient, VersionProfile,
};
use clap::{Parser, Subcommand};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// Command-line arguments accepted by this executable.
#[derive(Parser, Debug)]
#[command(
    name = "aika-convert",
    version,
    about = "Convert Aika Online game assets into open formats (PNG, glTF 2.0, JSON)"
)]
struct Cli {
    /// Path to your game client directory (overrides --client, AIKA_CLIENT_DIR, and aika.toml).
    #[arg(long, global = true)]
    client_dir: Option<PathBuf>,

    /// Named client entry from `aika.toml` (`[[client]] name`).
    #[arg(long, global = true)]
    client: Option<String>,

    /// Override auto-detected profile with a specific profile ID.
    #[arg(long, global = true)]
    profile: Option<String>,

    /// Path to a custom `aika.toml` configuration file.
    #[arg(long, global = true)]
    config: Option<PathBuf>,

    /// Selected command.
    #[command(subcommand)]
    command: Commands,
}

/// Commands accepted by this executable.
#[derive(Subcommand, Debug)]
enum Commands {
    /// Convert a `.jit`, `.jit_old`, `.dds` or `.tga` texture file or directory to PNG.
    Texture {
        /// Single texture file or directory to convert (defaults to configured client dir).
        input: Option<PathBuf>,

        /// Output PNG file or directory (default: `out/textures/`).
        #[arg(short, long)]
        out: Option<PathBuf>,

        /// Maximum number of files to convert in directory mode.
        #[arg(long)]
        limit: Option<usize>,

        /// Decode in memory without writing PNG files (useful for full-client audits).
        #[arg(long)]
        dry_run: bool,

        /// Write a JSON conversion/audit report to this path.
        #[arg(long)]
        report_json: Option<PathBuf>,
    },

    /// Build a verification PNG contact sheet from a list of `.jit` files.
    ContactSheet {
        /// List of `.jit` files to include in the contact sheet.
        #[arg(required = true)]
        inputs: Vec<PathBuf>,

        /// Output PNG path (default: `<output_dir>/textures/contact_sheet.png`).
        #[arg(short, long)]
        out: Option<PathBuf>,

        /// Number of grid columns.
        #[arg(long, default_value_t = 6)]
        cols: usize,

        /// Square tile size in pixels.
        #[arg(long, default_value_t = 128)]
        tile_size: usize,
    },

    /// Decode and export one or all binary `.bin` tables to JSON.
    Table {
        /// Table name (`all`, `item_list`, `skill_data`, `sl`, `bone_ani_list`, `ani_table`,
        /// `valid_index`, `mesh_list`, `lod_list`, `mesh_texture_list`, `mob_pos`, `npc_pos`,
        /// `an2_info`, `pack_item`, `rand_item`, `map_att`, `zone_connect`, `setitem_effect`,
        /// `set_item`) or path to a `.bin` file.
        target: String,

        /// Output JSON file or directory (default: `out/tables/`).
        #[arg(short, long)]
        out: Option<PathBuf>,

        /// Verify decrypt/checksum/round-trip in memory without writing JSON files.
        #[arg(long)]
        dry_run: bool,

        /// Also run cross-reference checks across tables and client asset files.
        #[arg(long)]
        check_refs: bool,

        /// Warn instead of failing when an ItemList, SkillData, or SetItem checksum does not match.
        #[arg(long)]
        warn_checksum: bool,
    },

    /// Convert one or more static `.MS3` meshes into glTF 2.0 (`.glb`) with embedded PNG textures.
    Mesh {
        /// `.MS3` file, folder, `MeshList.bin` ID, or mesh name (defaults to configured client dir).
        target: Option<String>,

        /// Output `.glb` file or directory (default: `<output_dir>/meshes/`).
        #[arg(short, long)]
        out: Option<PathBuf>,

        /// Parse and build `.glb` in memory without writing files.
        #[arg(long)]
        dry_run: bool,

        /// Write a JSON conversion/audit report to this path.
        #[arg(long)]
        report_json: Option<PathBuf>,
    },

    /// Render a visual verification PNG contact sheet (Front | Side | Top) for `.MS3` meshes.
    MeshContactSheet {
        /// List of `.MS3` files or relative paths to include in the contact sheet.
        #[arg(required = true)]
        inputs: Vec<String>,

        /// Output PNG path (default: `<output_dir>/meshes/contact_sheet_m2.png`).
        #[arg(short, long)]
        out: Option<PathBuf>,

        /// Number of mesh columns (each tile renders Front | Side | Top side-by-side).
        #[arg(long, default_value_t = 3)]
        cols: usize,

        /// Square size in pixels for each orthographic view.
        #[arg(long, default_value_t = 160)]
        view_size: usize,
    },

    /// Export a `.bon` skeleton hierarchy to JSON or `.glb` (armature nodes).
    Skeleton {
        /// `.bon` file path or skeleton name (e.g. `ch_01`, `mt_01`).
        target: String,

        /// Output `.glb` or `.json` path (default: `out/characters/<name>_skeleton.glb`).
        #[arg(short, long)]
        out: Option<PathBuf>,
    },

    /// Assemble a skinned character, mob, NPC, item, or `.msh` part into a single `.glb` with armature.
    Character {
        /// Skeleton name (`ch_01`, `mt_01`, `pr_01`), `ItemList` ID, or `.msh` path.
        target: String,

        /// Output `.glb` file or directory (default: `out/characters/`).
        #[arg(short, long)]
        out: Option<PathBuf>,

        /// Also run the ±30° joint-rotation deformation test and print max edge stretch ratio.
        #[arg(long)]
        test_deform: bool,

        /// Embed matching `.an2` animations into the exported `.glb` (and write `.events.json`).
        #[arg(long)]
        animations: bool,

        /// Specific clip stem(s) or category filters (e.g. `idle`, `walk`, `CH010101`).
        #[arg(long)]
        clip: Vec<String>,

        /// Include all `.an2` clips for this skeleton instead of the default 6-clip core set.
        #[arg(long)]
        all_clips: bool,

        /// Lock root-bone translation to frame 0 so clips play in-place without drifting.
        #[arg(long)]
        lock_root: bool,

        /// Playback frame rate in FPS used to convert `.an2` integer frames to seconds (default: 30.0).
        #[arg(long, default_value_t = AN2_DEFAULT_FPS)]
        fps: f32,
    },

    /// Export a skinned character/skeleton `.glb` with `.an2` animations and event sidecar.
    Animation {
        /// Skeleton/character name (`ch_01`, `mt_01`, `pr_01`, etc.).
        target: String,

        /// Filter to specific clip stem(s) or category names (e.g. `idle`, `walk`, `attack`).
        #[arg(long)]
        clip: Vec<String>,

        /// Include all `.an2` clips for this skeleton (default: up to 6 core clips).
        #[arg(long)]
        all: bool,

        /// Lock root-bone translation to frame 0 so clips play in-place without drifting.
        #[arg(long)]
        lock_root: bool,

        /// Playback frame rate in FPS used to convert `.an2` integer frames to seconds (default: 30.0).
        #[arg(long, default_value_t = AN2_DEFAULT_FPS)]
        fps: f32,

        /// Output `.glb` file or directory (default: `out/animations/`).
        #[arg(short, long)]
        out: Option<PathBuf>,
    },

    /// Audit 100% of `.an2` files, `Ani/An2Chunk.bin`, and `Ani/AniTable.bin` in the client.
    An2Audit {
        /// Write full JSON audit report to this path.
        #[arg(long)]
        report_json: Option<PathBuf>,
    },

    /// Render an animation filmstrip PNG and run rest-pose + motion-sanity checks across characters.
    AnimationFilmstrip {
        /// List of character/skeleton names (`ch_01`, `mt_01`, ...).
        #[arg(required = true)]
        inputs: Vec<String>,

        /// Output PNG path (default: `<output_dir>/animations/filmstrip_m4.png`).
        #[arg(short, long)]
        out: Option<PathBuf>,

        /// Number of evenly sampled frames per clip row.
        #[arg(long, default_value_t = 6)]
        frames: usize,

        /// Square size in pixels per frame tile.
        #[arg(long, default_value_t = 128)]
        frame_size: usize,

        /// Write per-clip motion sanity metrics to JSON.
        #[arg(long)]
        report_json: Option<PathBuf>,
    },

    /// Audit 100% of `.bon` and `.msh` files in the configured client (structural + bind-pose identity).
    SkinAudit {
        /// Write full JSON audit report to this path.
        #[arg(long)]
        report_json: Option<PathBuf>,
    },

    /// Render a visual verification contact sheet (`Bind Front|Side | Posed Front|Side`) for characters/mobs.
    CharacterContactSheet {
        /// List of skeleton names (`ch_01`, `mt_01`, ...) or `.msh` paths.
        #[arg(required = true)]
        inputs: Vec<String>,

        /// Output PNG path (default: `<output_dir>/characters/contact_sheet_m3.png`).
        #[arg(short, long)]
        out: Option<PathBuf>,

        /// Number of character columns.
        #[arg(long, default_value_t = 3)]
        cols: usize,

        /// Square size in pixels per orthographic view.
        #[arg(long, default_value_t = 144)]
        view_size: usize,
    },

    /// List available map sectors (`map list`) or export one sector (`map <z01XXYY|x,y>`) to glTF 2.0 + PNG + JSON.
    Map {
        /// `"list"` to enumerate all sectors, or a sector identifier (`z010808`, `0808`, `8,8`).
        target: String,

        /// Output `.glb` path or directory (default: `out/maps/`).
        #[arg(short, long)]
        out: Option<PathBuf>,

        /// Skip placing `.MS3` static objects from `z*.dat`.
        #[arg(long)]
        no_objects: bool,

        /// Skip synthesizing crossed-quad grass billboards for `Objects\GR*.MS3` placements.
        #[arg(long)]
        no_grass: bool,

        /// Skip extracting NavMesh JSON and debug `.glb`.
        #[arg(long)]
        no_navmesh: bool,

        /// Terrain LOD (`0` = 256x256 `.hgt`, `1` = 129x129 `.akm` default, `2` = 65x65).
        #[arg(long, default_value_t = 1)]
        lod: u8,

        /// Pixels per terrain tile when baking the 128x128 `.akm` splat texture (default: 8 -> 1024x1024; 16 -> 2048x2048; 32 -> 4096x4096).
        #[arg(long, default_value_t = 8)]
        tile_px: usize,

        /// Size guard threshold in MiB (decimates terrain if exceeded; default 64 MiB).
        #[arg(long, default_value_t = 64)]
        max_mb: usize,
    },

    /// Render a world overview PNG of all 16x16 sectors (shaded heightmap + attribute overlay).
    MapSheet {
        /// Output PNG path (default: `<output_dir>/maps/world_map_sheet.png`).
        #[arg(short, long)]
        out: Option<PathBuf>,

        /// Pixels per sector tile (default: 128 -> 2048x2048 overview).
        #[arg(long, default_value_t = 128)]
        sector_px: usize,
    },

    /// Audit 100% of terrain, placement, and navmesh files in the configured client.
    MapAudit {
        /// Write full JSON audit report to this path.
        #[arg(long)]
        report_json: Option<PathBuf>,
    },

    /// Audit and export visual effects (`Effect/*.bin` -> JSON + glTF 2.0 `.glb`).
    Effects {
        /// Output directory for exported effects (default: `<output_dir>/effects/`).
        #[arg(short, long)]
        out: Option<PathBuf>,

        /// Maximum number of `.glb` + JSON effect samples to export.
        #[arg(long, default_value_t = 30)]
        limit: usize,

        /// Run structural + cross-reference audit only (do not write `.glb` samples).
        #[arg(long)]
        audit_only: bool,

        /// Write JSON audit report to this path.
        #[arg(long)]
        report_json: Option<PathBuf>,
    },

    /// Export UI atlases, per-item icon crops, string tables, `.dat` files, and layout previews.
    Ui {
        /// Output directory (default: `<output_dir>/ui/`).
        #[arg(short, long)]
        out: Option<PathBuf>,

        /// Maximum number of individual per-item icon PNG crops to write (contact sheet always has 80).
        #[arg(long, default_value_t = 120)]
        max_icons: usize,
    },

    /// Inventory `Sound/`, `BGM/`, and `Shader/`, and optionally extract/rename raw MP3/WAV files.
    Audio {
        /// Output directory (default: `<output_dir>/audio/`).
        #[arg(short, long)]
        out: Option<PathBuf>,

        /// Inventory only without copying audio files.
        #[arg(long)]
        dry_run: bool,
    },

    /// Inventory the asset tree and optionally preserve source files byte-for-byte.
    Assets {
        /// Output directory (default: `<output_dir>/assets/`).
        #[arg(short, long)]
        out: Option<PathBuf>,

        /// Copy `raw`/`source` files to `<out>/raw/` preserving their paths.
        #[arg(long)]
        copy_raw: bool,

        /// Copy every regular source file to `<out>/raw/`, including metadata.
        #[arg(long)]
        copy_all: bool,

        /// Also copy metadata files (`desktop.ini`, `vssver.scc`).
        #[arg(long)]
        copy_metadata: bool,
    },

    /// Convert the whole client into a versioned runtime asset pack with a
    /// per-file failure report (`aika-pack.json` + `failures.json`).
    Convert {
        /// Output pack directory (default: `<output_dir>/pack`).
        #[arg(short, long)]
        out: Option<PathBuf>,

        /// Number of parallel worker threads (defaults to available CPU count).
        #[arg(long)]
        jobs: Option<usize>,

        /// Skip items whose output file already exists and is non-empty.
        #[arg(long)]
        resume: bool,

        /// Content version recorded in the pack manifest.
        #[arg(long, default_value = "dev")]
        content_version: String,

        /// Warn instead of failing when an ItemList, SkillData, or SetItem checksum does not match.
        #[arg(long)]
        warn_checksum: bool,
    },

    /// Parallel, resumable full-client batch conversion across one or more asset kinds.
    All {
        /// Asset kind(s): `textures`, `tables`, `meshes`, `characters`, `animations`, `maps`, `effects`, `ui`.
        #[arg(long, required = true)]
        kind: Vec<String>,

        /// Output root directory (default: `<output_dir>/batch/`).
        #[arg(short, long)]
        out: Option<PathBuf>,

        /// Number of parallel worker threads (defaults to available CPU count).
        #[arg(long)]
        jobs: Option<usize>,

        /// Skip items whose output file already exists and is non-empty.
        #[arg(long)]
        resume: bool,

        /// Warn instead of failing when an ItemList, SkillData, or SetItem checksum does not match.
        #[arg(long)]
        warn_checksum: bool,

        /// Write consolidated JSON batch report to this path.
        #[arg(long)]
        report_json: Option<PathBuf>,
    },
}

fn base_output_dir(resolved: Option<&ResolvedClient>) -> PathBuf {
    resolved
        .and_then(|r| r.output_dir.clone())
        .unwrap_or_else(|| PathBuf::from("out"))
}

fn resolve_relative_input(path: PathBuf, resolved: Option<&ResolvedClient>) -> PathBuf {
    if !path.exists() {
        if let Some(rc) = resolved {
            let candidate = aika_profile::asset_layout::resolve(&rc.path, &path.to_string_lossy());
            if candidate.exists() {
                return candidate;
            }
        }
    }
    path
}

fn effective_profile_override<'a>(
    cli_profile: Option<&'a str>,
    resolved: &'a ResolvedClient,
) -> Option<&'a str> {
    cli_profile.or(resolved.profile_hint.as_deref())
}

fn default_textures_out(base: &Path) -> PathBuf {
    base.join("textures")
}

fn default_tables_out(base: &Path) -> PathBuf {
    base.join("tables")
}

fn default_meshes_out(base: &Path) -> PathBuf {
    base.join("meshes")
}

fn resolve_profile(
    client_root: &Path,
    override_id: Option<&str>,
    extra_dir: Option<&Path>,
) -> Result<VersionProfile, ConvertError> {
    let reg = ProfileRegistry::load_with_extra_dir(extra_dir)?;
    if let Some(id) = override_id {
        return reg.get(id).cloned().ok_or_else(|| {
            ConvertError::InvalidArgument(format!(
                "unknown profile '{id}' (see `aika-inspect profile`)"
            ))
        });
    }
    let rep = reg.detect(client_root)?;
    match rep.outcome {
        DetectionOutcome::Matched(p) => Ok(*p),
        DetectionOutcome::Ambiguous { tied_ids, score } => Err(ConvertError::InvalidArgument(
            format!(
                "ambiguous client profile (tie at score={score} between {}); specify --profile <id>",
                tied_ids.join(", ")
            ),
        )),
        DetectionOutcome::Unknown => Err(ConvertError::InvalidArgument(
            "unknown client profile (no candidate reached min_score); specify --profile <id>"
                .into(),
        )),
    }
}

fn run(cli: Cli) -> Result<(), ConvertError> {
    match cli.command {
        Commands::Texture {
            input,
            out,
            limit,
            dry_run,
            report_json,
        } => {
            let resolved_client = resolve_client(
                cli.client_dir.as_deref(),
                cli.client.as_deref(),
                cli.config.as_deref(),
            )
            .ok();
            let base_out = base_output_dir(resolved_client.as_ref());
            let input_path = match input {
                Some(p) => resolve_relative_input(p, resolved_client.as_ref()),
                None => {
                    resolve_client(
                        cli.client_dir.as_deref(),
                        cli.client.as_deref(),
                        cli.config.as_deref(),
                    )?
                    .path
                }
            };

            if input_path.is_file() {
                let stem_orig = input_path
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "texture".to_string());
                let stem = to_snake_case(&stem_orig);
                let target = match out {
                    Some(p) if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("png")) => p,
                    Some(dir) => dir.join(format!("{stem}.png")),
                    None => default_textures_out(&base_out).join(format!("{stem}.png")),
                };

                let hdr = if dry_run {
                    let (h, _ir) = aika_convert::decode_jit_file(&input_path)?;
                    h
                } else {
                    convert_jit_to_png(&input_path, &target)?
                };
                tracing::info!(
                    variant = hdr.variant.as_str(),
                    width = hdr.width,
                    height = hdr.height,
                    "decoded .jit texture"
                );
                println!(
                    "OK: {} -> {} ({}, {}x{}{})",
                    input_path.display(),
                    if dry_run {
                        "<dry-run>".to_string()
                    } else {
                        target.display().to_string()
                    },
                    hdr.variant.as_str(),
                    hdr.width,
                    hdr.height,
                    if hdr.tga_rle { ", TGA RLE" } else { "" }
                );
                Ok(())
            } else {
                let out_dir = out.unwrap_or_else(|| default_textures_out(&base_out));
                let report = convert_texture_dir(&input_path, &out_dir, !dry_run, limit)?;
                println!(
                    "Directory: {} | Total: {} | OK: {} ({:.2}%) | Failed: {}",
                    report.input_root,
                    report.total,
                    report.ok,
                    if report.total > 0 {
                        (report.ok as f64 * 100.0) / (report.total as f64)
                    } else {
                        100.0
                    },
                    report.failed
                );
                println!("By variant:");
                for (variant, st) in &report.by_variant {
                    let pct = if st.total > 0 {
                        (st.ok as f64 * 100.0) / (st.total as f64)
                    } else {
                        0.0
                    };
                    println!(
                        "  {:<10} total={:>5}  ok={:>5}  failed={:>3}  ({:>6.2}%)",
                        variant, st.total, st.ok, st.failed, pct
                    );
                }
                if !report.failures.is_empty() {
                    println!("Failure details (up to 10):");
                    for f in report.failures.iter().take(10) {
                        println!("  [{}] {}: {}", f.magic, f.rel_path, f.reason);
                    }
                }
                if let Some(json_path) = report_json {
                    write_json(&json_path, &report)?;
                    println!("JSON report written to: {}", json_path.display());
                }
                Ok(())
            }
        }
        Commands::ContactSheet {
            inputs,
            out,
            cols,
            tile_size,
        } => {
            let resolved_client = resolve_client(
                cli.client_dir.as_deref(),
                cli.client.as_deref(),
                cli.config.as_deref(),
            )
            .ok();
            let out = out.unwrap_or_else(|| {
                base_output_dir(resolved_client.as_ref())
                    .join("textures")
                    .join("contact_sheet.png")
            });
            let labeled: Vec<(String, PathBuf)> = inputs
                .into_iter()
                .map(|p| {
                    let p = resolve_relative_input(p, resolved_client.as_ref());
                    let lbl = p
                        .file_name()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    (lbl, p)
                })
                .collect();
            build_contact_sheet(&labeled, &out, cols, tile_size)?;
            println!(
                "Contact sheet saved to: {} ({} textures, {} cols, {}px/tile)",
                out.display(),
                labeled.len(),
                cols,
                tile_size
            );
            Ok(())
        }
        Commands::Table {
            target,
            out,
            dry_run,
            check_refs,
            warn_checksum,
        } => {
            let resolved = resolve_client(
                cli.client_dir.as_deref(),
                cli.client.as_deref(),
                cli.config.as_deref(),
            )?;
            let base_out = base_output_dir(Some(&resolved));
            let prof_override = effective_profile_override(cli.profile.as_deref(), &resolved);
            let profile = resolve_profile(
                &resolved.path,
                prof_override,
                resolved.extra_profiles_dir.as_deref(),
            )?;
            let policy = if warn_checksum {
                ChecksumPolicy::Warn
            } else {
                ChecksumPolicy::Required
            };

            let target_path = PathBuf::from(&target);
            if target.eq_ignore_ascii_case("all") {
                let out_dir = out.unwrap_or_else(|| default_tables_out(&base_out));
                println!(
                    "Client: {} | Profile: {} [{}]",
                    resolved.path.display(),
                    profile.id,
                    profile.status
                );
                for &kind in TableKind::ALL {
                    let rel = kind.resolve_path(&resolved.path, &profile);
                    let full =
                        aika_profile::asset_layout::resolve(&resolved.path, &rel.to_string_lossy());
                    if kind.is_optional() && !full.exists() {
                        continue;
                    }
                    let raw = fs::read(&full).map_err(|source| ConvertError::Io {
                        path: full.clone(),
                        source,
                    })?;
                    let (meta, json_bytes) =
                        export_table_json_with_policy(kind, &raw, &profile, &full, policy)?;
                    if !dry_run {
                        let dst = out_dir.join(format!("{}.json", kind.canonical_name()));
                        write_raw(&dst, &json_bytes)?;
                    }
                    println!(
                        "  {:<18} slots={:>6}  active={:>6}  rec={:>5}B  csum={:<10}{}  rt={}",
                        meta.table,
                        meta.total_slots,
                        meta.active_records,
                        meta.record_size,
                        meta.checksum_hex.as_deref().unwrap_or("none"),
                        if meta.checksum_ok { "" } else { " (WARN)" },
                        if meta.roundtrip_ok { "OK" } else { "FAIL" }
                    );
                }
            } else {
                let (kind, full_path) = if target_path.is_file() {
                    let stem = target_path
                        .file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let k = TableKind::from_name(&stem).ok_or_else(|| {
                        ConvertError::InvalidArgument(format!(
                            "cannot infer table type from filename '{}'",
                            target_path.display()
                        ))
                    })?;
                    (k, target_path)
                } else {
                    let k = TableKind::from_name(&target).ok_or_else(|| {
                        ConvertError::InvalidArgument(format!(
                            "unknown table name '{target}' (use `all` or a valid table name/file)"
                        ))
                    })?;
                    let full = aika_profile::asset_layout::resolve(
                        &resolved.path,
                        &k.resolve_path(&resolved.path, &profile).to_string_lossy(),
                    );
                    (k, full)
                };

                let raw = fs::read(&full_path).map_err(|source| ConvertError::Io {
                    path: full_path.clone(),
                    source,
                })?;
                let (meta, json_bytes) =
                    export_table_json_with_policy(kind, &raw, &profile, &full_path, policy)?;
                let dst = match out {
                    Some(p)
                        if p.extension()
                            .is_some_and(|e| e.eq_ignore_ascii_case("json")) =>
                    {
                        p
                    }
                    Some(dir) => dir.join(format!("{}.json", kind.canonical_name())),
                    None => default_tables_out(&base_out)
                        .join(format!("{}.json", kind.canonical_name())),
                };
                if !dry_run {
                    write_raw(&dst, &json_bytes)?;
                }
                println!(
                    "OK: {} -> {} (profile={}, slots={}, active={}, rec={}B, csum={}{}, rt={})",
                    full_path.display(),
                    if dry_run {
                        "<dry-run>".to_string()
                    } else {
                        dst.display().to_string()
                    },
                    profile.id,
                    meta.total_slots,
                    meta.active_records,
                    meta.record_size,
                    meta.checksum_hex.as_deref().unwrap_or("none"),
                    if meta.checksum_ok { "" } else { " (WARN)" },
                    if meta.roundtrip_ok { "OK" } else { "FAIL" }
                );
            }

            if check_refs {
                println!("\nCross-reference checks:");
                for c in validate_cross_references_with_policy(&resolved.path, &profile, policy)? {
                    println!(
                        "  {:<62} resolved={:>5}/{:<5}  unresolved={}",
                        c.check, c.resolved, c.total_refs, c.unresolved
                    );
                    if !c.sample_orphans.is_empty() {
                        println!("    sample orphans: {}", c.sample_orphans.join(", "));
                    }
                }
            }
            Ok(())
        }
        Commands::Mesh {
            target,
            out,
            dry_run,
            report_json,
        } => {
            let resolved_client = resolve_client(
                cli.client_dir.as_deref(),
                cli.client.as_deref(),
                cli.config.as_deref(),
            )
            .ok();

            let (client_root, profile) = if let Some(ref rc) = resolved_client {
                let prof = resolve_profile(
                    &rc.path,
                    effective_profile_override(cli.profile.as_deref(), rc),
                    rc.extra_profiles_dir.as_deref(),
                )?;
                (Some(rc.path.clone()), prof)
            } else {
                let reg = ProfileRegistry::load_builtins()?;
                let prof = if let Some(ref id) = cli.profile {
                    reg.get(id).cloned().ok_or_else(|| {
                        ConvertError::InvalidArgument(format!("unknown profile ID '{id}'"))
                    })?
                } else {
                    reg.get("header12_suffix6_sl304").cloned().ok_or_else(|| {
                        ConvertError::InvalidArgument(
                            "no client configured and no built-in default profile available".into(),
                        )
                    })?
                };
                (None, prof)
            };

            let files = match target {
                Some(ref t) => resolve_mesh_target(t, client_root.as_deref())?,
                None => {
                    let root = client_root.as_deref().ok_or_else(|| {
                        ConvertError::InvalidArgument(
                            "no mesh target given and no client configured (use --client-dir, AIKA_CLIENT_DIR, or aika.toml)".into(),
                        )
                    })?;
                    let mut all = Vec::new();
                    for sub in ["Objects", "Effect", "Mesh"] {
                        let d = root.join(sub);
                        if d.is_dir() {
                            all.extend(aika_convert::collect_ms3_files(&d)?);
                        }
                    }
                    all
                }
            };

            if files.is_empty() {
                return Err(ConvertError::InvalidArgument(
                    "no .MS3 files matched the specified target".into(),
                ));
            }

            let resolver = client_root
                .as_deref()
                .map(TextureResolver::from_client_dir)
                .unwrap_or_else(TextureResolver::empty);

            let base_out = base_output_dir(resolved_client.as_ref());
            let out_dir = out.unwrap_or_else(|| default_meshes_out(&base_out));
            let report = convert_ms3_batch(
                &files,
                client_root.as_deref(),
                &out_dir,
                &profile,
                &resolver,
                !dry_run,
            );

            println!(
                "MS3 {} summary (profile {} [{}]):",
                if dry_run { "dry-run" } else { "export" },
                profile.id,
                profile.status
            );
            println!(
                "  total={}  ok={}  empty_placeholders={}  failed={}",
                report.total, report.ok, report.empty_placeholders, report.failed
            );
            println!(
                "  textures: resolved={}  unresolved={} ({} unique)",
                report.total_textures_resolved,
                report.total_textures_unresolved,
                report.unresolved_texture_counts.len()
            );
            for (vf, cnt) in &report.by_vertex_format {
                println!("  format {:<22}: {}", vf, cnt);
            }
            if !report.unresolved_texture_counts.is_empty() {
                println!("  unresolved textures (placeholder grey applied):");
                for (name, cnt) in report.unresolved_texture_counts.iter().take(15) {
                    println!("    {name} (x{cnt})");
                }
                if report.unresolved_texture_counts.len() > 15 {
                    println!(
                        "    ... and {} more (use --report-json for full list)",
                        report.unresolved_texture_counts.len() - 15
                    );
                }
            }
            if !report.failures.is_empty() {
                println!("  failures:");
                for f in report.failures.iter().take(15) {
                    println!(
                        "    {} : {}",
                        f.rel_path,
                        f.error.as_deref().unwrap_or("unknown error")
                    );
                }
            }

            if let Some(rpath) = report_json {
                write_json(&rpath, &report)?;
                println!("  report written to {}", rpath.display());
            }

            if report.failed > 0 {
                return Err(ConvertError::InvalidArgument(format!(
                    "{} .MS3 file(s) failed conversion",
                    report.failed
                )));
            }
            Ok(())
        }
        Commands::MeshContactSheet {
            inputs,
            out,
            cols,
            view_size,
        } => {
            let resolved_client = resolve_client(
                cli.client_dir.as_deref(),
                cli.client.as_deref(),
                cli.config.as_deref(),
            )
            .ok();
            let (client_root, profile) = if let Some(ref rc) = resolved_client {
                let prof = resolve_profile(
                    &rc.path,
                    effective_profile_override(cli.profile.as_deref(), rc),
                    rc.extra_profiles_dir.as_deref(),
                )?;
                (Some(rc.path.clone()), prof)
            } else {
                let reg = ProfileRegistry::load_builtins()?;
                let prof = reg
                    .get("header12_suffix6_sl304")
                    .cloned()
                    .ok_or_else(|| ConvertError::InvalidArgument("no profile available".into()))?;
                (None, prof)
            };

            let resolver = client_root
                .as_deref()
                .map(TextureResolver::from_client_dir)
                .unwrap_or_else(TextureResolver::empty);

            let mut meshes = Vec::new();
            for item in &inputs {
                let paths = resolve_mesh_target(item, client_root.as_deref())?;
                for path in paths {
                    let raw = fs::read(&path).map_err(|source| ConvertError::Io {
                        path: path.clone(),
                        source,
                    })?;
                    let ms3 = parse_ms3_with_profile(&raw, &profile).map_err(|source| {
                        ConvertError::Ms3 {
                            path: path.clone(),
                            source,
                        }
                    })?;
                    if ms3.is_empty_placeholder {
                        continue;
                    }
                    let stem = path
                        .file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "mesh".into());
                    let (ir, _, _) = ms3_to_static_ir(&ms3, &stem, &resolver);
                    meshes.push(ir);
                }
            }

            if meshes.is_empty() {
                return Err(ConvertError::InvalidArgument(
                    "no renderable .MS3 meshes found for contact sheet".into(),
                ));
            }
            let out = out.unwrap_or_else(|| {
                base_output_dir(resolved_client.as_ref())
                    .join("meshes")
                    .join("contact_sheet_m2.png")
            });
            build_mesh_contact_sheet(&meshes, &out, cols, view_size)?;
            println!(
                "Wrote mesh contact sheet ({} meshes, Front|Side|Top) -> {}",
                meshes.len(),
                out.display()
            );
            Ok(())
        }
        Commands::Skeleton { target, out } => {
            let resolved_client = resolve_client(
                cli.client_dir.as_deref(),
                cli.client.as_deref(),
                cli.config.as_deref(),
            )
            .ok();
            let client_root = resolved_client.as_ref().map(|r| r.path.as_path());
            let bon_path = resolve_bon_path(&target, client_root)?;
            let raw = fs::read(&bon_path).map_err(|source| ConvertError::Io {
                path: bon_path.clone(),
                source,
            })?;
            let bon = parse_bon(&raw).map_err(|source| ConvertError::Bon {
                path: bon_path.clone(),
                source,
            })?;
            let stem = bon_path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "skeleton".into());
            let snake_stem = to_snake_case(&stem);
            let out_path = out.unwrap_or_else(|| {
                base_output_dir(resolved_client.as_ref())
                    .join("characters")
                    .join(format!("{snake_stem}_skeleton.glb"))
            });
            if out_path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("json"))
            {
                write_json(&out_path, &bon)?;
            } else {
                let ch = assemble_skinned_character(&stem, Some(&bon), &[]);
                let glb = write_skinned_character_glb(&ch).map_err(|source| ConvertError::Glb {
                    path: out_path.clone(),
                    source,
                })?;
                write_raw(&out_path, &glb)?;
            }
            println!(
                "Exported skeleton {} ({} bones, {} root(s)) -> {}",
                stem,
                bon.bones.len(),
                bon.root_indices.len(),
                out_path.display()
            );
            Ok(())
        }
        Commands::Character {
            target,
            out,
            test_deform,
            animations,
            clip,
            all_clips,
            lock_root,
            fps,
        } => {
            let resolved = resolve_client(
                cli.client_dir.as_deref(),
                cli.client.as_deref(),
                cli.config.as_deref(),
            )?;
            let profile = resolve_profile(
                &resolved.path,
                effective_profile_override(cli.profile.as_deref(), &resolved),
                resolved.extra_profiles_dir.as_deref(),
            )?;
            let resolver = TextureResolver::from_client_dir(&resolved.path);
            let (name, bon, parts) =
                load_character_from_target(&target, &resolved.path, &profile, &resolver)?;
            let mut ch = assemble_skinned_character(&name, bon.as_ref(), &parts);
            if animations {
                let prefix = if name.len() >= 4 { &name[..4] } else { &name };
                let filter = if clip.is_empty() {
                    None
                } else {
                    Some(clip.as_slice())
                };
                ch.animations = load_animations_for_character_with_fps(
                    &resolved.path,
                    prefix,
                    &profile,
                    ch.bones.len(),
                    filter,
                    all_clips,
                    fps,
                )?;
                if lock_root {
                    lock_root_clips(&mut ch.animations, &ch.bones);
                }
            }
            let (bind_max_err, bind_mean_err) = measure_bind_pose_error(&ch);

            let snake_name = to_snake_case(&name);
            let out_path = match out {
                Some(p) if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("glb")) => p,
                Some(dir) => dir.join(format!("{snake_name}.glb")),
                None => base_output_dir(Some(&resolved))
                    .join("characters")
                    .join(format!("{snake_name}.glb")),
            };

            let glb = write_skinned_character_glb(&ch).map_err(|source| ConvertError::Glb {
                path: out_path.clone(),
                source,
            })?;
            write_raw(&out_path, &glb)?;
            let mut reg = NameRegistry::new();
            reg.register_path(&format!("{name}.glb"), Some("glb"), "character");
            if let Some(parent) = out_path.parent() {
                let _ = write_manifest_json(&reg, parent);
            }
            if !ch.animations.is_empty() {
                let sidecar = build_events_sidecar(&ch.animations);
                let ev_path = out_path.with_extension("events.json");
                write_json(&ev_path, &sidecar)?;
            }

            let total_verts: usize = ch.primitives.iter().map(|p| p.positions.len()).sum();
            let total_tris: usize = ch.primitives.iter().map(|p| p.indices.len() / 3).sum();
            let unres: Vec<&str> = ch
                .materials
                .iter()
                .filter_map(|m| m.unresolved_texture.as_deref())
                .collect();

            println!(
                "Exported character {} -> {} ({} B, {} bones, {} parts, {} clips, {} verts, {} tris, bind_err max={:.5} mean={:.5})",
                name,
                out_path.display(),
                glb.len(),
                ch.bones.len(),
                ch.primitives.len(),
                ch.animations.len(),
                total_verts,
                total_tris,
                bind_max_err,
                bind_mean_err
            );
            if !unres.is_empty() {
                println!(
                    "  unresolved textures (grey placeholder): {}",
                    unres.join(", ")
                );
            }
            if test_deform && !ch.primitives.is_empty() {
                let rest = evaluate_skinned_pose(&ch, &[]);
                let rots = default_test_pose_rotations(&ch);
                let posed = evaluate_skinned_pose(&ch, &rots);
                let stretch = measure_edge_stretch_ratio(&rest, &posed);
                println!(
                    "  deformation test (+/-30 deg on {} joints): max_edge_stretch={:.3}",
                    rots.len(),
                    stretch
                );
            }
            Ok(())
        }
        Commands::SkinAudit { report_json } => {
            let resolved = resolve_client(
                cli.client_dir.as_deref(),
                cli.client.as_deref(),
                cli.config.as_deref(),
            )?;
            let profile = resolve_profile(
                &resolved.path,
                effective_profile_override(cli.profile.as_deref(), &resolved),
                resolved.extra_profiles_dir.as_deref(),
            )?;
            let rep = audit_client_bon_and_msh(&resolved.path, &profile);
            println!("Skin audit (profile {} [{}]):", profile.id, profile.status);
            println!(
                "  .bon: total={} ok={} self_parent_root={} multi_root={} failed={}",
                rep.bon_total,
                rep.bon_ok,
                rep.bon_self_parent_root,
                rep.bon_multi_root,
                rep.bon_failed
            );
            println!(
                "  .msh: total={} ok={} failed={} weights_norm_files={} weights_norm_verts={}",
                rep.msh_total,
                rep.msh_ok,
                rep.msh_failed,
                rep.msh_weights_normalized_files,
                rep.msh_weights_normalized_verts
            );
            for (fvf, cnt) in &rep.msh_by_fvf {
                println!("    FVF {fvf}: {cnt}");
            }
            println!(
                "  bind-pose identity: max_err={:.6} failures(>1e-2)={}",
                rep.bind_pose_max_err, rep.bind_pose_failures
            );
            if let Some(rpath) = report_json {
                write_json(&rpath, &rep)?;
                println!("  report written to {}", rpath.display());
            }
            if rep.bon_failed > 0 || rep.msh_failed > 0 || rep.bind_pose_failures > 0 {
                return Err(ConvertError::InvalidArgument(
                    "skin audit reported failures".into(),
                ));
            }
            Ok(())
        }
        Commands::CharacterContactSheet {
            inputs,
            out,
            cols,
            view_size,
        } => {
            let resolved = resolve_client(
                cli.client_dir.as_deref(),
                cli.client.as_deref(),
                cli.config.as_deref(),
            )?;
            let profile = resolve_profile(
                &resolved.path,
                effective_profile_override(cli.profile.as_deref(), &resolved),
                resolved.extra_profiles_dir.as_deref(),
            )?;
            let resolver = TextureResolver::from_client_dir(&resolved.path);
            let mut pairs = Vec::new();
            for item in &inputs {
                let (name, bon, parts) =
                    load_character_from_target(item, &resolved.path, &profile, &resolver)?;
                if parts.is_empty() {
                    continue;
                }
                let ch = assemble_skinned_character(&name, bon.as_ref(), &parts);
                let rest = evaluate_skinned_pose(&ch, &[]);
                let rots = default_test_pose_rotations(&ch);
                let posed = evaluate_skinned_pose(&ch, &rots);
                let stretch = measure_edge_stretch_ratio(&rest, &posed);
                let (bind_err, _) = measure_bind_pose_error(&ch);
                println!(
                    "  {:<22} bones={:>3} parts={:>2} bind_err={:.5} stretch(+-30d)={:.3}{}",
                    name,
                    ch.bones.len(),
                    ch.primitives.len(),
                    bind_err,
                    stretch,
                    if stretch > 2.0 { " [OUTLIER]" } else { "" }
                );
                pairs.push((rest, posed));
            }
            let out = out.unwrap_or_else(|| {
                base_output_dir(Some(&resolved))
                    .join("characters")
                    .join("contact_sheet_m3.png")
            });
            build_character_contact_sheet(&pairs, &out, cols, view_size)?;
            println!(
                "Wrote character contact sheet ({} assets, Bind|Posed) -> {}",
                pairs.len(),
                out.display()
            );
            Ok(())
        }
        Commands::Animation {
            target,
            clip,
            all,
            lock_root,
            fps,
            out,
        } => {
            let resolved = resolve_client(
                cli.client_dir.as_deref(),
                cli.client.as_deref(),
                cli.config.as_deref(),
            )?;
            let profile = resolve_profile(
                &resolved.path,
                effective_profile_override(cli.profile.as_deref(), &resolved),
                resolved.extra_profiles_dir.as_deref(),
            )?;
            let resolver = TextureResolver::from_client_dir(&resolved.path);
            let (name, bon, parts) =
                load_character_from_target(&target, &resolved.path, &profile, &resolver)?;
            let mut ch = assemble_skinned_character(&name, bon.as_ref(), &parts);
            let prefix = if name.len() >= 4 { &name[..4] } else { &name };
            let filter = if clip.is_empty() {
                None
            } else {
                Some(clip.as_slice())
            };
            ch.animations = load_animations_for_character_with_fps(
                &resolved.path,
                prefix,
                &profile,
                ch.bones.len(),
                filter,
                all,
                fps,
            )?;
            if lock_root {
                lock_root_clips(&mut ch.animations, &ch.bones);
            }

            let snake_name = to_snake_case(&name);
            let out_path = match out {
                Some(p) if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("glb")) => p,
                Some(dir) => dir.join(format!("{snake_name}.glb")),
                None => base_output_dir(Some(&resolved))
                    .join("animations")
                    .join(format!("{snake_name}.glb")),
            };

            let glb = write_skinned_character_glb(&ch).map_err(|source| ConvertError::Glb {
                path: out_path.clone(),
                source,
            })?;
            write_raw(&out_path, &glb)?;
            let mut reg = NameRegistry::new();
            reg.register_path(&format!("{name}.glb"), Some("glb"), "animation");
            if let Some(parent) = out_path.parent() {
                let _ = write_manifest_json(&reg, parent);
            }

            let sidecar = build_events_sidecar(&ch.animations);
            let ev_path = out_path.with_extension("events.json");
            write_json(&ev_path, &sidecar)?;

            println!(
                "Exported animated {} -> {} ({} B, {} bones, {} parts, {} clips, events -> {})",
                name,
                out_path.display(),
                glb.len(),
                ch.bones.len(),
                ch.primitives.len(),
                ch.animations.len(),
                ev_path.display()
            );
            Ok(())
        }
        Commands::An2Audit { report_json } => {
            let resolved = resolve_client(
                cli.client_dir.as_deref(),
                cli.client.as_deref(),
                cli.config.as_deref(),
            )?;
            let profile = resolve_profile(
                &resolved.path,
                effective_profile_override(cli.profile.as_deref(), &resolved),
                resolved.extra_profiles_dir.as_deref(),
            )?;
            let rep = audit_client_an2(&resolved.path, &profile);
            println!("AN2 audit (profile {} [{}]):", profile.id, profile.status);
            println!(
                "  loose .an2: total={} ok={} failed={} with_events={} norm_quats={}",
                rep.loose_total,
                rep.loose_ok,
                rep.loose_failed,
                rep.loose_with_events,
                rep.loose_normalized_quats
            );
            for (v, c) in &rep.loose_by_version {
                println!("    v{v}: {c}");
            }
            if let Some(ref cs) = rep.chunk_summary {
                println!(
                    "  An2Chunk.bin: slots={} active={} (v2={}, v3={}) clips={} frames={} bytes={}",
                    cs.total_slots,
                    cs.active_skeletons,
                    cs.v2_skeletons,
                    cs.v3_skeletons,
                    cs.total_clips,
                    cs.total_frames,
                    cs.bytes_consumed
                );
            } else if let Some(ref e) = rep.chunk_error {
                println!("  An2Chunk.bin ERROR: {e}");
            }
            println!(
                "  AniTable.bin: total={} zero_placeholders={} unique_non_zero={} resolved_loose={} unresolved_matrix={}",
                rep.anitable_total_records,
                rep.anitable_zero_placeholders,
                rep.anitable_unique_non_zero,
                rep.anitable_resolved_loose,
                rep.anitable_unresolved_matrix_slots
            );
            if let Some(rpath) = report_json {
                write_json(&rpath, &rep)?;
                println!("  report written to {}", rpath.display());
            }
            if rep.loose_failed > 0 || rep.chunk_error.is_some() {
                return Err(ConvertError::InvalidArgument(
                    "an2 audit reported failures".into(),
                ));
            }
            Ok(())
        }
        Commands::AnimationFilmstrip {
            inputs,
            out,
            frames,
            frame_size,
            report_json,
        } => {
            let resolved = resolve_client(
                cli.client_dir.as_deref(),
                cli.client.as_deref(),
                cli.config.as_deref(),
            )?;
            let profile = resolve_profile(
                &resolved.path,
                effective_profile_override(cli.profile.as_deref(), &resolved),
                resolved.extra_profiles_dir.as_deref(),
            )?;
            let resolver = TextureResolver::from_client_dir(&resolved.path);
            let mut rows = Vec::new();
            let mut sanity_list = Vec::new();

            for item in &inputs {
                let (name, bon, parts) =
                    load_character_from_target(item, &resolved.path, &profile, &resolver)?;
                if parts.is_empty() {
                    continue;
                }
                let ch = assemble_skinned_character(&name, bon.as_ref(), &parts);
                let prefix = if name.len() >= 4 { &name[..4] } else { &name };
                let clips = load_animations_for_character(
                    &resolved.path,
                    prefix,
                    &profile,
                    ch.bones.len(),
                    None,
                    false,
                )?;
                // Evaluate motion sanity on up to 3 core clips (idle/walk/attack) per character.
                for clip in clips.iter().take(3) {
                    let s = evaluate_clip_motion_sanity(&ch, clip);
                    println!(
                        "  {:<8} {:<26} f={:>3} rest_mean={:.3} stretch={:.2} root_disp={:.2} jump={:.2}",
                        s.character,
                        s.clip_name,
                        s.frames,
                        s.rest_pose_mean_dev,
                        s.max_stretch_ratio,
                        s.max_root_displacement,
                        s.max_frame_jump
                    );
                    sanity_list.push(s);
                }
                // Pick the most dynamic clip (prefer walk/run/attack, else first) for the filmstrip row.
                if let Some(clip) = clips
                    .iter()
                    .find(|c| c.name.starts_with("walk") || c.name.starts_with("attack"))
                    .or_else(|| clips.first())
                {
                    let n = clip.timestamps.len().max(1);
                    let mut row_frames = Vec::with_capacity(frames);
                    for k in 0..frames {
                        let fi = if frames <= 1 {
                            0
                        } else {
                            (k * (n - 1)) / (frames - 1)
                        };
                        row_frames.push(evaluate_animation_frame(&ch, clip, fi));
                    }
                    rows.push(row_frames);
                }
            }

            let out = out.unwrap_or_else(|| {
                base_output_dir(Some(&resolved))
                    .join("animations")
                    .join("filmstrip_m4.png")
            });
            build_animation_filmstrip(&rows, &out, frame_size)?;
            println!(
                "Wrote animation filmstrip ({} rows x {} frames) -> {}",
                rows.len(),
                frames,
                out.display()
            );
            if let Some(rpath) = report_json {
                write_json(&rpath, &sanity_list)?;
                println!("  motion sanity report written to {}", rpath.display());
            }
            Ok(())
        }
        Commands::Map {
            target,
            out,
            no_objects,
            no_grass,
            no_navmesh,
            lod,
            tile_px,
            max_mb,
        } => {
            let resolved = resolve_client(
                cli.client_dir.as_deref(),
                cli.client.as_deref(),
                cli.config.as_deref(),
            )?;
            let profile = resolve_profile(
                &resolved.path,
                effective_profile_override(cli.profile.as_deref(), &resolved),
                resolved.extra_profiles_dir.as_deref(),
            )?;

            if target.eq_ignore_ascii_case("list") {
                let sectors = discover_sectors(&resolved.path)?;
                println!(
                    "Found {} sectors in {} (profile {} [{}]):",
                    sectors.len(),
                    aika_profile::asset_layout::dir(&resolved.path, "Env").display(),
                    profile.id,
                    profile.status
                );
                println!("  SECTOR   X  Y  HGT AKM ATT CLR DAT NVI   OBJS");
                for s in &sectors {
                    println!(
                        "  {} {:2} {:2}   {}   {}   {}   {}   {}   {}  {:>5}",
                        s.name,
                        s.sector_x,
                        s.sector_y,
                        if s.has_hgt { "Y" } else { "." },
                        if s.has_akm { "Y" } else { "." },
                        if s.has_att { "Y" } else { "." },
                        if s.has_clr { "Y" } else { "." },
                        if s.has_dat { "Y" } else { "." },
                        if s.has_nvi { "Y" } else { "." },
                        s.object_count
                    );
                }
                return Ok(());
            }

            let (sx, sy) = parse_sector_id(&target).ok_or_else(|| {
                ConvertError::InvalidArgument(format!(
                    "invalid sector identifier '{target}' (expected e.g. z010808, 0808, or 8,8)"
                ))
            })?;
            let opts = SectorExportOptions {
                include_objects: !no_objects,
                include_navmesh: !no_navmesh,
                include_grass: !no_grass,
                lod,
                tile_px: tile_px.clamp(4, 64),
                max_glb_bytes: max_mb.saturating_mul(1024 * 1024),
            };
            let bundle = assemble_sector_scene(&resolved.path, &profile, sx, sy, &opts)?;
            let sec_name = to_snake_case(&bundle.report.sector);

            let (glb_path, aux_dir) = match out {
                Some(p) if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("glb")) => {
                    let dir = p
                        .parent()
                        .map(Path::to_path_buf)
                        .unwrap_or_else(|| PathBuf::from("."));
                    (p, dir)
                }
                Some(dir) => (dir.join(format!("{sec_name}.glb")), dir),
                None => {
                    let dir = base_output_dir(Some(&resolved)).join("maps");
                    (dir.join(format!("{sec_name}.glb")), dir)
                }
            };

            write_raw(&glb_path, &bundle.glb_bytes)?;
            write_json(
                &aux_dir.join(format!("{sec_name}_objects.json")),
                &bundle.objects_json,
            )?;
            write_json(
                &aux_dir.join(format!("{sec_name}_report.json")),
                &bundle.report,
            )?;
            if let Some(ref att_sum) = bundle.att_summary {
                write_json(&aux_dir.join(format!("{sec_name}_att.json")), att_sum)?;
            }
            if let Some((w, h, ref rgba)) = bundle.att_png_rgba {
                write_rgba_png(&aux_dir.join(format!("{sec_name}_att.png")), w, h, rgba)?;
            }
            if let Some(ref nj) = bundle.navmesh_json {
                write_json(&aux_dir.join(format!("{sec_name}_navmesh.json")), nj)?;
            }
            if let Some(ref nglb) = bundle.navmesh_glb {
                write_raw(&aux_dir.join(format!("{sec_name}_navmesh.glb")), nglb)?;
            }

            if bundle.report.size_guard_triggered {
                eprintln!(
                    "warning: sector {sec_name} exceeded {} MiB size guard; decimated to LOD {}",
                    max_mb, bundle.report.lod_used
                );
            }
            println!(
                "Exported sector {} -> {} ({:.2} MiB, lod={}, terrain={}v/{}t, avg_ny={:.3}, objs={}/{} [{} unique], nav={}t)",
                sec_name,
                glb_path.display(),
                bundle.report.glb_bytes as f64 / (1024.0 * 1024.0),
                bundle.report.lod_used,
                bundle.report.terrain_verts,
                bundle.report.terrain_tris,
                bundle.report.terrain_avg_normal_y,
                bundle.report.objects_placed,
                bundle.report.objects_total,
                bundle.report.unique_object_meshes,
                bundle.report.navmesh_tris,
            );
            Ok(())
        }
        Commands::MapSheet { out, sector_px } => {
            let resolved = resolve_client(
                cli.client_dir.as_deref(),
                cli.client.as_deref(),
                cli.config.as_deref(),
            )?;
            let out = out.unwrap_or_else(|| {
                base_output_dir(Some(&resolved))
                    .join("maps")
                    .join("world_map_sheet.png")
            });
            let (w, h, count) = build_world_map_sheet(&resolved.path, &out, sector_px)?;
            println!(
                "Wrote world map overview ({w}x{h}, {count} sectors) -> {}",
                out.display()
            );
            Ok(())
        }
        Commands::MapAudit { report_json } => {
            let resolved = resolve_client(
                cli.client_dir.as_deref(),
                cli.client.as_deref(),
                cli.config.as_deref(),
            )?;
            let profile = resolve_profile(
                &resolved.path,
                effective_profile_override(cli.profile.as_deref(), &resolved),
                resolved.extra_profiles_dir.as_deref(),
            )?;
            let rep = audit_client_maps(&resolved.path, &profile);
            println!("Map audit (profile {} [{}]):", profile.id, profile.status);
            println!(
                "  .hgt: {}/{} ok ({} fail) | .akm: {}/{} ok ({} fail)",
                rep.hgt_ok,
                rep.hgt_total,
                rep.hgt_failed,
                rep.akm_ok,
                rep.akm_total,
                rep.akm_failed
            );
            println!(
                "  .att: {}/{} ok ({} empty skipped, {} fail) | .clr: {}/{} ok ({} fail)",
                rep.att_ok,
                rep.att_total,
                rep.att_skipped_empty,
                rep.att_failed,
                rep.clr_ok,
                rep.clr_total,
                rep.clr_failed
            );
            println!(
                "  z*.dat: {}/{} ok ({} fail) | .nvi: ok={} ({} cells, {} verts, {} tris)",
                rep.zdat_ok,
                rep.zdat_total,
                rep.zdat_failed,
                rep.nvi_ok,
                rep.nvi_cells,
                rep.nvi_verts,
                rep.nvi_tris
            );
            println!(
                "  AKM seams: EW {} pairs (median={:.3}m, exact_zero={}), NS {} pairs (median={:.3}m, exact_zero={})",
                rep.akm_ew_pairs,
                rep.akm_ew_seam_median_m,
                rep.akm_ew_seam_exact_zero,
                rep.akm_ns_pairs,
                rep.akm_ns_seam_median_m,
                rep.akm_ns_seam_exact_zero
            );
            println!(
                "  Objects: {}/{} resolved ({} orphans, {} unique orphan IDs) | height offset p10={:+.2}m med={:+.2}m p90={:+.2}m",
                rep.resolved_placed_objects,
                rep.total_placed_objects,
                rep.orphan_placed_objects,
                rep.orphan_mesh_ids_unique,
                rep.object_height_offset_p10_m,
                rep.object_height_offset_median_m,
                rep.object_height_offset_p90_m
            );
            println!(
                "  Tiles: {}/{} unique non-void IDs resolved ({} orphans) | sectors missing >=1 companion: {}",
                rep.akm_resolved_tile_ids,
                rep.akm_unique_tile_ids,
                rep.akm_orphan_tile_ids,
                rep.sectors_missing_companions
            );
            println!(
                "  NavMesh vs .att: {} rasterized cells -> {:.1}% on walkable/safe/special, {:.3}% on deep-water-blocked (0x1000)",
                rep.nvi_cells_rasterized,
                rep.nvi_on_att_walkable_or_safe_pct,
                rep.nvi_on_att_deep_water_pct
            );
            if let Some(rpath) = report_json {
                write_json(&rpath, &rep)?;
                println!("  report written to {}", rpath.display());
            }
            if rep.hgt_failed > 0
                || rep.akm_failed > 0
                || rep.att_failed > 0
                || rep.clr_failed > 0
                || rep.zdat_failed > 0
                || !rep.nvi_ok
            {
                return Err(ConvertError::InvalidArgument(
                    "map audit reported parse failures".into(),
                ));
            }
            Ok(())
        }
        Commands::Effects {
            out,
            limit,
            audit_only,
            report_json,
        } => {
            let resolved = resolve_client(
                cli.client_dir.as_deref(),
                cli.client.as_deref(),
                cli.config.as_deref(),
            )?;
            let profile = resolve_profile(
                &resolved.path,
                effective_profile_override(cli.profile.as_deref(), &resolved),
                resolved.extra_profiles_dir.as_deref(),
            )?;
            let audit = audit_client_effects(&resolved.path);
            println!(
                "Effects audit (profile {} [{}]): {}/{} tables OK ({} fail)",
                profile.id,
                profile.status,
                audit.tables_ok,
                audit.tables_total,
                audit.tables_failed
            );
            println!(
                "  MeshEffects: {} active (mesh resolved={}, tex resolved={})",
                audit.mesh_effects_active,
                audit.mesh_effects_mesh_resolved,
                audit.mesh_effects_tex_resolved
            );
            println!(
                "  BillEffect: {} active (tex resolved={}) | PartEffect: {} active",
                audit.bill_effects_active,
                audit.bill_effects_tex_resolved,
                audit.part_effects_active
            );
            println!(
                "  SkillEffect: {} active (links resolved={}/{}, unknown type={}) | JT30 BC7 decoded={}, JT3\\0 corrupt={}",
                audit.skill_effects_active,
                audit.skill_effect_links_resolved,
                audit.skill_effect_links_total,
                audit.skill_effect_links_unknown_type,
                audit.jt30_bc7_decoded,
                audit.jt3_null_corrupt
            );
            println!(
                "  MobEffect: SkillEffect links resolved={}/{}",
                audit.mob_effect_links_resolved, audit.mob_effect_links_total
            );
            println!(
                "  ContainEffect: child links resolved={}/{}, unknown type={}",
                audit.contain_effect_links_resolved,
                audit.contain_effect_links_total,
                audit.contain_effect_links_unknown_type
            );
            if let Some(rp) = report_json {
                write_json(&rp, &audit)?;
            }
            let out = out.unwrap_or_else(|| base_output_dir(Some(&resolved)).join("effects"));
            if !audit_only {
                let exported = export_effect_samples(&resolved.path, &profile, &out, limit)?;
                println!(
                    "Exported {} effect samples (.glb + .json) -> {}",
                    exported.len(),
                    out.display()
                );
            }
            Ok(())
        }
        Commands::Ui { out, max_icons } => {
            let resolved = resolve_client(
                cli.client_dir.as_deref(),
                cli.client.as_deref(),
                cli.config.as_deref(),
            )?;
            let profile = resolve_profile(
                &resolved.path,
                effective_profile_override(cli.profile.as_deref(), &resolved),
                resolved.extra_profiles_dir.as_deref(),
            )?;
            let out = out.unwrap_or_else(|| base_output_dir(Some(&resolved)).join("ui"));
            let rep = export_ui_assets(&resolved.path, &profile, &out, max_icons)?;
            println!(
                "UI export (profile {}): {} atlases, icons resolved {}/{} (total items={}, crops={}), strdef={}, UITextureList={}, .dat={}, layouts={:?}",
                profile.id,
                rep.atlases_exported,
                rep.items_icon_resolved,
                rep.items_with_icon_id,
                rep.items_total,
                rep.icon_crops_written,
                rep.strdef_entries,
                rep.ui_textures_listed,
                rep.dat_files_exported,
                rep.scene_layouts_exported
            );
            write_json(&out.join("ui_report.json"), &rep)?;
            Ok(())
        }
        Commands::Audio { out, dry_run } => {
            let resolved = resolve_client(
                cli.client_dir.as_deref(),
                cli.client.as_deref(),
                cli.config.as_deref(),
            )?;
            let out = out.unwrap_or_else(|| base_output_dir(Some(&resolved)).join("audio"));
            let rep = extract_audio_and_inventory(&resolved.path, &out, !dry_run)?;
            println!(
                "Audio/Shader inventory: Sound MP3={}, WAV={}, other_skipped={} | BGM MP3={} | Shader .bin={}",
                rep.sound_mp3,
                rep.sound_wav,
                rep.sound_other_skipped,
                rep.bgm_mp3,
                rep.shader_bins_inventoried
            );
            if !dry_run {
                write_json(&out.join("audio_inventory.json"), &rep)?;
            }
            Ok(())
        }
        Commands::Assets {
            out,
            copy_raw,
            copy_all,
            copy_metadata,
        } => {
            let resolved = resolve_client(
                cli.client_dir.as_deref(),
                cli.client.as_deref(),
                cli.config.as_deref(),
            )?;
            let out = out.unwrap_or_else(|| base_output_dir(Some(&resolved)).join("assets"));
            let rep = aika_convert::assets::export_asset_coverage_with_copy_all(
                &resolved.path,
                &out,
                copy_raw,
                copy_metadata,
                copy_all,
            )?;
            let report_path = out.join("assets-coverage.json");
            write_json(&report_path, &rep)?;
            println!(
            "Assets coverage: {} files, {} bytes | handlers={:?} | actions={:?} | unclassified={}",
            rep.total_files, rep.total_bytes, rep.by_handler, rep.by_action, rep.unclassified
        );
            println!("Report: {}", report_path.display());
            if copy_raw || copy_all || copy_metadata {
                println!("Raw copies: {}", out.join("raw").display());
            }
            Ok(())
        }
        Commands::Convert {
            out,
            jobs,
            resume,
            content_version,
            warn_checksum,
        } => {
            let resolved = resolve_client(
                cli.client_dir.as_deref(),
                cli.client.as_deref(),
                cli.config.as_deref(),
            )?;
            let profile = resolve_profile(
                &resolved.path,
                effective_profile_override(cli.profile.as_deref(), &resolved),
                resolved.extra_profiles_dir.as_deref(),
            )?;
            let workers = jobs.unwrap_or_else(|| {
                std::thread::available_parallelism()
                    .map(|n| n.get())
                    .unwrap_or(4)
            });
            let out = out.unwrap_or_else(|| base_output_dir(Some(&resolved)).join("pack"));
            let policy = if warn_checksum {
                ChecksumPolicy::Warn
            } else {
                ChecksumPolicy::Required
            };
            let report = convert_client_to_pack_with_policy(
                &resolved.path,
                &profile,
                &out,
                workers,
                resume,
                &content_version,
                policy,
            )?;
            println!(
                "Runtime pack written to {}: {} assets, {} failures, content hash {}",
                report.manifest_path.display(),
                report.assets,
                report.failures,
                report.content_hash
            );
            Ok(())
        }
        Commands::All {
            kind,
            out,
            jobs,
            resume,
            warn_checksum,
            report_json,
        } => {
            let resolved = resolve_client(
                cli.client_dir.as_deref(),
                cli.client.as_deref(),
                cli.config.as_deref(),
            )?;
            let out = out.unwrap_or_else(|| base_output_dir(Some(&resolved)).join("batch"));
            let profile = resolve_profile(
                &resolved.path,
                effective_profile_override(cli.profile.as_deref(), &resolved),
                resolved.extra_profiles_dir.as_deref(),
            )?;
            let workers = jobs.unwrap_or_else(|| {
                std::thread::available_parallelism()
                    .map(|n| n.get())
                    .unwrap_or(4)
            });
            let policy = if warn_checksum {
                ChecksumPolicy::Warn
            } else {
                ChecksumPolicy::Required
            };
            let mut reports = Vec::new();
            for kstr in &kind {
                let bk = BatchKind::parse(kstr).ok_or_else(|| {
                    ConvertError::InvalidArgument(format!("unknown batch kind '{kstr}'"))
                })?;
                let rep =
                    run_batch_kind(bk, &resolved.path, &profile, &out, workers, resume, policy)?;
                println!(
                    "Batch [{}] ({} threads): total={} converted={} skipped={} failed={} size={:.2} MiB time={:.2}s",
                    rep.kind,
                    workers,
                    rep.total,
                    rep.converted,
                    rep.skipped,
                    rep.failed,
                    rep.output_bytes as f64 / (1024.0 * 1024.0),
                    rep.elapsed_secs
                );
                reports.push(rep);
            }
            if let Some(rp) = report_json {
                write_json(&rp, &reports)?;
                println!("Batch report written to {}", rp.display());
            }
            Ok(())
        }
    }
}

fn write_raw(path: &Path, bytes: &[u8]) -> Result<(), ConvertError> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|source| ConvertError::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }
    }
    fs::write(path, bytes).map_err(|source| ConvertError::Io {
        path: path.to_path_buf(),
        source,
    })
}

fn write_json<T: serde::Serialize>(path: &Path, val: &T) -> Result<(), ConvertError> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|source| ConvertError::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }
    }
    let text = serde_json::to_string_pretty(val).expect("serialize report");
    fs::write(path, text).map_err(|source| ConvertError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    Ok(())
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_version_prints_package_version() {
        let err = Cli::try_parse_from(["aika-convert", "--version"]).unwrap_err();
        assert_eq!(err.kind(), clap::error::ErrorKind::DisplayVersion);
        assert_eq!(
            err.to_string().trim(),
            format!("aika-convert {}", env!("CARGO_PKG_VERSION"))
        );
    }

    #[test]
    fn parses_sheet_and_convert_warn_checksum_flags() {
        assert!(Cli::try_parse_from(["aika-convert", "contact-sheet", "a.jit"]).is_ok());
        assert!(Cli::try_parse_from(["aika-convert", "map-sheet"]).is_ok());
        assert!(Cli::try_parse_from(["aika-convert", "convert", "--warn-checksum"]).is_ok());
    }

    #[test]
    fn resolve_relative_input_falls_back_to_client_dir() {
        let base = std::env::temp_dir().join(format!("aika-cli-rel-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("UI")).unwrap();
        fs::write(base.join("UI").join("Logo.jit"), b"stub").unwrap();
        let rc = ResolvedClient {
            path: base.clone(),
            profile_hint: None,
            extra_profiles_dir: None,
            output_dir: None,
        };
        let resolved = resolve_relative_input(PathBuf::from("UI/Logo.jit"), Some(&rc));
        assert_eq!(resolved, base.join("UI/Logo.jit"));
        let _ = fs::remove_dir_all(&base);
    }
}
