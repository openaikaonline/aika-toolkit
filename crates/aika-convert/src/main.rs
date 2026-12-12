//! CLI converter for Aika Online assets (`aika-convert`).

use aika_convert::{
    build_contact_sheet, convert_jit_to_png, convert_texture_dir, export_table_json,
    validate_cross_references, ConvertError, TableKind,
};
use aika_profile::{resolve_client, DetectionOutcome, ProfileRegistry, VersionProfile};
use clap::{Parser, Subcommand};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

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

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Convert a `.jit` texture file or directory of `.jit` files to PNG.
    Texture {
        /// Single `.jit` file or directory to convert (defaults to configured client dir).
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

        /// Output PNG path (default: `out/textures/contact_sheet.png`).
        #[arg(short, long, default_value = "out/textures/contact_sheet.png")]
        out: PathBuf,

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
        /// `an2_info`) or path to a `.bin` file.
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
    },
}

fn default_textures_out() -> PathBuf {
    PathBuf::from("out").join("textures")
}

fn default_tables_out() -> PathBuf {
    PathBuf::from("out").join("tables")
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
            let input_path = match input {
                Some(p) => p,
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
                let target = match out {
                    Some(p) if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("png")) => p,
                    Some(dir) => {
                        let stem = input_path
                            .file_stem()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_else(|| "texture".to_string());
                        dir.join(format!("{stem}.png"))
                    }
                    None => {
                        let stem = input_path
                            .file_stem()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_else(|| "texture".to_string());
                        default_textures_out().join(format!("{stem}.png"))
                    }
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
                let out_dir = out.unwrap_or_else(default_textures_out);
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
            let labeled: Vec<(String, PathBuf)> = inputs
                .into_iter()
                .map(|p| {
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
        } => {
            let resolved = resolve_client(
                cli.client_dir.as_deref(),
                cli.client.as_deref(),
                cli.config.as_deref(),
            )?;
            let prof_override = cli.profile.as_deref().or(resolved.profile_hint.as_deref());
            let profile = resolve_profile(
                &resolved.path,
                prof_override,
                resolved.extra_profiles_dir.as_deref(),
            )?;

            let target_path = PathBuf::from(&target);
            if target.eq_ignore_ascii_case("all") {
                let out_dir = out.unwrap_or_else(default_tables_out);
                println!(
                    "Client: {} | Profile: {} [{}]",
                    resolved.path.display(),
                    profile.id,
                    profile.status
                );
                for &kind in TableKind::ALL {
                    let rel = kind.relative_path(&profile);
                    let full = resolved.path.join(&rel);
                    let raw = fs::read(&full).map_err(|source| ConvertError::Io {
                        path: full.clone(),
                        source,
                    })?;
                    let (meta, json_bytes) = export_table_json(kind, &raw, &profile, &full)?;
                    if !dry_run {
                        let dst = out_dir.join(format!("{}.json", kind.canonical_name()));
                        write_raw(&dst, &json_bytes)?;
                    }
                    println!(
                        "  {:<18} slots={:>6}  active={:>6}  rec={:>5}B  csum={:<10}  rt={}",
                        meta.table,
                        meta.total_slots,
                        meta.active_records,
                        meta.record_size,
                        meta.checksum_hex.as_deref().unwrap_or("none"),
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
                    let full = resolved.path.join(k.relative_path(&profile));
                    (k, full)
                };

                let raw = fs::read(&full_path).map_err(|source| ConvertError::Io {
                    path: full_path.clone(),
                    source,
                })?;
                let (meta, json_bytes) = export_table_json(kind, &raw, &profile, &full_path)?;
                let dst = match out {
                    Some(p)
                        if p.extension()
                            .is_some_and(|e| e.eq_ignore_ascii_case("json")) =>
                    {
                        p
                    }
                    Some(dir) => dir.join(format!("{}.json", kind.canonical_name())),
                    None => default_tables_out().join(format!("{}.json", kind.canonical_name())),
                };
                if !dry_run {
                    write_raw(&dst, &json_bytes)?;
                }
                println!(
                    "OK: {} -> {} (profile={}, slots={}, active={}, rec={}B, csum={}, rt={})",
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
                    if meta.roundtrip_ok { "OK" } else { "FAIL" }
                );
            }

            if check_refs {
                println!("\nCross-reference checks:");
                for c in validate_cross_references(&resolved.path, &profile)? {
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
