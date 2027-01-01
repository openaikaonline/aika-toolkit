//! Read-only CLI inspector (`list`, `info`, `hex`, `profile`) for Aika Online assets.

use aika_formats::{classify_entropy, magic_tag, probe_asset, shannon_entropy};
use aika_profile::{is_skipped_dir_name, resolve_client, DetectionOutcome, ProfileRegistry};
use clap::{Parser, Subcommand};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// Command-line arguments accepted by this executable.
#[derive(Parser, Debug)]
#[command(
    name = "aika-inspect",
    version,
    about = "Read-only inspector for Aika Online asset files and client profiles"
)]
struct Cli {
    /// Path to your game client directory (overrides --client, AIKA_CLIENT_DIR, and aika.toml).
    #[arg(long, global = true)]
    client_dir: Option<PathBuf>,

    /// Named client entry from `aika.toml` (`[[client]] name`).
    #[arg(long, global = true)]
    client: Option<String>,

    /// Override automatic profile detection with a specific profile ID.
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
    /// List asset files or print a grouped folder/extension summary.
    List {
        /// Directory to inspect (defaults to configured client dir).
        dir: Option<PathBuf>,

        /// Filter by file extension (e.g. `jit`, `msh`, `bin`).
        #[arg(long)]
        ext: Option<String>,

        /// Maximum directory recursion depth.
        #[arg(long, default_value_t = 4)]
        depth: usize,

        /// Print a grouped summary with counts, total size, entropy, and primary magic.
        #[arg(short, long)]
        summary: bool,
    },

    /// Inspect a single asset file header/entropy or detect a client directory profile.
    Info {
        /// File or client directory to inspect (defaults to configured client dir).
        path: Option<PathBuf>,
    },

    /// Print a canonical hexadecimal + ASCII dump of a file slice.
    Hex {
        /// File to inspect.
        file: PathBuf,

        /// Starting byte offset (decimal or `0x` hex).
        #[arg(short, long, default_value = "0")]
        offset: String,

        /// Number of bytes to dump (decimal or `0x` hex).
        #[arg(short = 'n', long, default_value = "256")]
        len: String,
    },

    /// Detect client profile with score breakdown, or explain a profile's resolved values.
    Profile {
        /// Print the fully resolved (post-extends) values of a specific profile ID.
        #[arg(long)]
        explain: Option<String>,

        /// Render Markdown documentation (`docs/PROFILES.md`) from built-in profiles.
        #[arg(long)]
        render_docs: bool,
    },
}

fn parse_u64_num(s: &str) -> Result<u64, String> {
    let trimmed = s.trim();
    if let Some(hex) = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
    {
        u64::from_str_radix(hex, 16).map_err(|e| format!("invalid hex '{s}': {e}"))
    } else {
        trimmed
            .parse::<u64>()
            .map_err(|e| format!("invalid number '{s}': {e}"))
    }
}

/// Aggregated statistics for an inspected asset group.
#[derive(Default)]
struct GroupStats {
    /// Number of files in the group.
    count: usize,
    /// Total file size in bytes.
    total_bytes: u64,
    /// Sum of measured entropy values.
    entropy_sum: f64,
    /// Number of entropy measurements.
    entropy_samples: usize,
    /// Counts of observed magic values.
    magics: BTreeMap<String, usize>,
}

fn cmd_list(
    root: PathBuf,
    filter_ext: Option<String>,
    max_depth: usize,
    summary_mode: bool,
) -> Result<(), String> {
    if !root.exists() {
        return Err(format!("directory not found: {}", root.display()));
    }
    let normalized_ext = filter_ext.map(|e| e.trim_start_matches('.').to_ascii_lowercase());

    let mut files = Vec::new();
    collect_files(
        &root,
        &root,
        0,
        max_depth,
        normalized_ext.as_deref(),
        &mut files,
    )
    .map_err(|e| format!("failed to list {}: {e}", root.display()))?;

    if summary_mode {
        let mut groups: BTreeMap<String, GroupStats> = BTreeMap::new();
        for (rel_folder, path, size) in &files {
            let ext = path
                .extension()
                .map(|e| format!(".{}", e.to_string_lossy().to_ascii_lowercase()))
                .unwrap_or_else(|| "<no_ext>".to_string());
            let key = format!("{rel_folder} | {ext}");
            let g = groups.entry(key).or_default();
            g.count += 1;
            g.total_bytes += *size;

            let sample_len = if g.entropy_samples < 32 { 32_768 } else { 16 };
            if let Ok(buf) = read_head(path, sample_len) {
                let head_slice = &buf[..buf.len().min(16)];
                *g.magics.entry(magic_tag(head_slice)).or_insert(0) += 1;
                if g.entropy_samples < 32 && !buf.is_empty() {
                    g.entropy_sum += shannon_entropy(&buf);
                    g.entropy_samples += 1;
                }
            }
        }

        println!(
            "{:<28} {:>6} {:>11} {:>8}  PRIMARY MAGIC",
            "FOLDER | EXT", "FILES", "TOTAL (MiB)", "ENTROPY"
        );
        println!("{}", "-".repeat(88));
        let mut total_count = 0usize;
        let mut total_bytes = 0u64;
        for (key, g) in &groups {
            total_count += g.count;
            total_bytes += g.total_bytes;
            let mib = (g.total_bytes as f64) / (1024.0 * 1024.0);
            let avg_h = if g.entropy_samples > 0 {
                format!("{:.2}", g.entropy_sum / (g.entropy_samples as f64))
            } else {
                "  - ".to_string()
            };
            let top_magic = g
                .magics
                .iter()
                .max_by_key(|(_, c)| *c)
                .map(|(m, c)| format!("{m} ({c})"))
                .unwrap_or_else(|| "-".to_string());
            println!(
                "{key:<28} {:>6} {:>11.2} {:>8}  {top_magic}",
                g.count, mib, avg_h
            );
        }
        println!("{}", "-".repeat(88));
        println!(
            "TOTAL: {} files, {:.2} MiB in {}",
            total_count,
            (total_bytes as f64) / (1024.0 * 1024.0),
            root.display()
        );
    } else {
        for (_, path, size) in &files {
            let rel = path.strip_prefix(&root).unwrap_or(path);
            let head = read_head(path, 16).unwrap_or_default();
            println!(
                "{:>11} B  {:<22}  {}",
                size,
                magic_tag(&head),
                rel.display()
            );
        }
        println!("Total listed: {} files in {}", files.len(), root.display());
    }
    Ok(())
}

fn collect_files(
    root: &Path,
    dir: &Path,
    depth: usize,
    max_depth: usize,
    filter_ext: Option<&str>,
    out: &mut Vec<(String, PathBuf, u64)>,
) -> io::Result<()> {
    if depth > max_depth {
        return Ok(());
    }
    let mut entries: Vec<_> = fs::read_dir(dir)?.filter_map(|e| e.ok()).collect();
    entries.sort_by_key(|e| e.file_name());

    let rel_dir = dir.strip_prefix(root).unwrap_or(Path::new(""));
    let rel_folder = if rel_dir.as_os_str().is_empty() {
        ".".to_string()
    } else {
        rel_dir.to_string_lossy().replace('\\', "/")
    };

    for entry in entries {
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
            if depth < max_depth {
                collect_files(root, &path, depth + 1, max_depth, filter_ext, out)?;
            }
        } else if meta.is_file() {
            if let Some(wanted) = filter_ext {
                let matches_ext = path
                    .extension()
                    .map(|e| e.to_string_lossy().eq_ignore_ascii_case(wanted))
                    .unwrap_or(false);
                if !matches_ext {
                    continue;
                }
            }
            out.push((rel_folder.clone(), path, meta.len()));
        }
    }
    Ok(())
}

fn cmd_profile_detect(
    client_root: &Path,
    override_id: Option<&str>,
    extra_dir: Option<&Path>,
) -> Result<(), String> {
    let registry = ProfileRegistry::load_with_extra_dir(extra_dir).map_err(|e| e.to_string())?;

    if let Some(id) = override_id {
        let p = registry
            .get(id)
            .ok_or_else(|| format!("unknown profile '{id}'"))?;
        println!("Client Directory:  {}", client_root.display());
        println!("Selected Profile:  {} (--profile override)", p.id);
        println!("  Display Name:    {}", p.display_name);
        println!("  Status:          {}", p.status);
        return Ok(());
    }

    let report = registry.detect(client_root).map_err(|e| e.to_string())?;
    println!("Client Directory:  {}", client_root.display());
    match &report.outcome {
        DetectionOutcome::Matched(p) => {
            println!(
                "Detected Profile:  {} [{}] — {}",
                p.id, p.status, p.display_name
            );
        }
        DetectionOutcome::Ambiguous { tied_ids, score } => {
            println!(
                "Detected Profile:  unknown profile (ambiguous tie at score={score} between: {})",
                tied_ids.join(", ")
            );
            println!("                   Re-run with `--profile <id>` to select explicitly.");
        }
        DetectionOutcome::Unknown => {
            println!("Detected Profile:  unknown profile (no candidate reached min_score)");
            println!("                   Re-run with `--profile <id>` to select explicitly.");
        }
    }

    println!("\nCandidate Scores:");
    for cand in &report.candidates {
        let mark = if cand.score >= cand.min_score {
            "PASS"
        } else {
            "below min"
        };
        println!(
            "  {:<28} score={:>2} / min={:>2}  [{}] ({})",
            cand.profile_id, cand.score, cand.min_score, mark, cand.status
        );
        for m in &cand.matches {
            let tag = if m.matched { "MATCH" } else { "MISS " };
            println!(
                "    [{tag}] w={}  {:<44} ({})",
                m.weight, m.summary, m.detail
            );
        }
    }

    Ok(())
}

fn cmd_info(
    path: PathBuf,
    override_id: Option<&str>,
    extra_dir: Option<&Path>,
) -> Result<(), String> {
    let meta =
        fs::metadata(&path).map_err(|e| format!("unable to access {}: {e}", path.display()))?;

    if meta.is_dir() {
        return cmd_profile_detect(&path, override_id, extra_dir);
    }

    let file_size = meta.len();
    let sample_cap = (file_size.min(1024 * 1024)) as usize;
    let sample = read_head(&path, sample_cap)
        .map_err(|e| format!("failed to read {}: {e}", path.display()))?;
    let head = &sample[..sample.len().min(128)];
    let entropy = shannon_entropy(&sample);
    let probe = probe_asset(&path, head, file_size);

    println!("File:       {}", path.display());
    println!(
        "Size:       {} B ({:.2} KiB)",
        file_size,
        (file_size as f64) / 1024.0
    );
    println!(
        "Entropy:    {:.3} bits/byte — {}{}",
        entropy,
        classify_entropy(entropy),
        if (sample.len() as u64) < file_size {
            format!(" ({} KiB sample)", sample.len() / 1024)
        } else {
            String::new()
        }
    );
    print!("{probe}");

    let preview_len = head.len().min(16);
    if preview_len > 0 {
        let hex: Vec<String> = head[..preview_len]
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect();
        let ascii: String = head[..preview_len]
            .iter()
            .map(|&b| {
                if b.is_ascii_graphic() || b == b' ' {
                    b as char
                } else {
                    '.'
                }
            })
            .collect();
        println!("Head (16B): {}  |{}|", hex.join(" "), ascii);
    }

    Ok(())
}

fn cmd_hex(path: PathBuf, offset_str: &str, len_str: &str) -> Result<(), String> {
    let offset = parse_u64_num(offset_str)?;
    let length = parse_u64_num(len_str)?;

    let mut file =
        File::open(&path).map_err(|e| format!("failed to open {}: {e}", path.display()))?;
    let file_len = file
        .metadata()
        .map_err(|e| format!("failed to stat {}: {e}", path.display()))?
        .len();

    if offset > file_len {
        return Err(format!(
            "offset 0x{offset:X} exceeds file length ({file_len} B)"
        ));
    }
    file.seek(SeekFrom::Start(offset))
        .map_err(|e| format!("seek error: {e}"))?;

    let to_read = length.min(file_len - offset) as usize;
    let mut buf = vec![0u8; to_read];
    file.read_exact(&mut buf)
        .map_err(|e| format!("read error: {e}"))?;

    println!(
        "# {} (size={} B, offset=0x{:X}, showing={} B)",
        path.display(),
        file_len,
        offset,
        buf.len()
    );
    for (row_idx, chunk) in buf.chunks(16).enumerate() {
        let addr = offset + (row_idx as u64) * 16;
        print!("{addr:08X}  ");
        for col in 0..16 {
            if col == 8 {
                print!(" ");
            }
            if let Some(b) = chunk.get(col) {
                print!("{b:02X} ");
            } else {
                print!("   ");
            }
        }
        print!(" |");
        for &b in chunk {
            let ch = if (0x20..=0x7E).contains(&b) {
                b as char
            } else {
                '.'
            };
            print!("{ch}");
        }
        println!("|");
    }
    Ok(())
}

fn read_head(path: &Path, max_bytes: usize) -> io::Result<Vec<u8>> {
    let mut f = File::open(path)?;
    let mut buf = vec![0u8; max_bytes];
    let mut read_total = 0;
    while read_total < max_bytes {
        let n = f.read(&mut buf[read_total..])?;
        if n == 0 {
            break;
        }
        read_total += n;
    }
    buf.truncate(read_total);
    Ok(buf)
}

fn resolve_relative_to_client(
    path: PathBuf,
    client_dir: Option<&Path>,
    client_name: Option<&str>,
    config: Option<&Path>,
) -> PathBuf {
    if !path.exists() {
        if let Ok(resolved) = resolve_client(client_dir, client_name, config) {
            let candidate = resolved.path.join(&path);
            if candidate.exists() {
                return candidate;
            }
        }
    }
    path
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let res = match cli.command {
        Commands::List {
            dir,
            ext,
            depth,
            summary,
        } => {
            let target = match dir {
                Some(p) => Ok(resolve_relative_to_client(
                    p,
                    cli.client_dir.as_deref(),
                    cli.client.as_deref(),
                    cli.config.as_deref(),
                )),
                None => resolve_client(
                    cli.client_dir.as_deref(),
                    cli.client.as_deref(),
                    cli.config.as_deref(),
                )
                .map(|r| r.path)
                .map_err(|e| e.to_string()),
            };
            target.and_then(|root| cmd_list(root, ext, depth, summary))
        }
        Commands::Info { path } => match path {
            Some(p) => {
                let p = resolve_relative_to_client(
                    p,
                    cli.client_dir.as_deref(),
                    cli.client.as_deref(),
                    cli.config.as_deref(),
                );
                cmd_info(p, cli.profile.as_deref(), None)
            }
            None => resolve_client(
                cli.client_dir.as_deref(),
                cli.client.as_deref(),
                cli.config.as_deref(),
            )
            .map_err(|e| e.to_string())
            .and_then(|r| {
                let prof = cli.profile.as_deref().or(r.profile_hint.as_deref());
                cmd_info(r.path, prof, r.extra_profiles_dir.as_deref())
            }),
        },
        Commands::Hex { file, offset, len } => {
            let file = resolve_relative_to_client(
                file,
                cli.client_dir.as_deref(),
                cli.client.as_deref(),
                cli.config.as_deref(),
            );
            cmd_hex(file, &offset, &len)
        }
        Commands::Profile {
            explain,
            render_docs,
        } => {
            if render_docs {
                ProfileRegistry::load_builtins()
                    .map_err(|e| e.to_string())
                    .map(|reg| print!("{}", reg.render_markdown_docs()))
            } else if let Some(id) = explain {
                ProfileRegistry::load_builtins()
                    .map_err(|e| e.to_string())
                    .and_then(|reg| {
                        let p = reg
                            .get(&id)
                            .ok_or_else(|| format!("unknown profile '{id}'"))?;
                        let toml_out = toml::to_string_pretty(p)
                            .map_err(|e| format!("failed to format profile: {e}"))?;
                        print!("{toml_out}");
                        Ok(())
                    })
            } else {
                resolve_client(
                    cli.client_dir.as_deref(),
                    cli.client.as_deref(),
                    cli.config.as_deref(),
                )
                .map_err(|e| e.to_string())
                .and_then(|r| {
                    let prof = cli.profile.as_deref().or(r.profile_hint.as_deref());
                    cmd_profile_detect(&r.path, prof, r.extra_profiles_dir.as_deref())
                })
            }
        }
    };

    match res {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("error: {msg}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_decimal_and_hex_numbers() {
        assert_eq!(parse_u64_num("256").unwrap(), 256);
        assert_eq!(parse_u64_num("0x100").unwrap(), 256);
        assert_eq!(parse_u64_num("0X4C").unwrap(), 76);
    }

    #[test]
    fn cli_version_prints_package_version() {
        let err = Cli::try_parse_from(["aika-inspect", "--version"]).unwrap_err();
        assert_eq!(err.kind(), clap::error::ErrorKind::DisplayVersion);
        assert_eq!(
            err.to_string().trim(),
            format!("aika-inspect {}", env!("CARGO_PKG_VERSION"))
        );
    }

    #[cfg(feature = "real-assets")]
    #[test]
    fn detects_profile_for_configured_client() {
        let resolved = match resolve_client(None, None, None) {
            Ok(r) if r.path.is_dir() => r,
            _ => {
                eprintln!("skipping real-assets profile test: no client directory configured");
                return;
            }
        };
        let reg = ProfileRegistry::load_with_extra_dir(resolved.extra_profiles_dir.as_deref())
            .expect("load profiles");
        let rep = reg.detect(&resolved.path).expect("detect profile");
        assert!(
            matches!(rep.outcome, DetectionOutcome::Matched(_)),
            "expected unique matched profile, got {:?}",
            rep.outcome
        );
    }
}
