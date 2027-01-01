//! 100% asset-tree coverage report and raw-asset preservation.
//!
//! The Original layout keeps assets in top-level folders; the Alternative
//! layout keeps all game files under `Assets/`. This module walks the resolved
//! asset root, assigns every file to a decoder/handler or to the raw-copy pass,
//! hashes it, and writes `assets-coverage.json`. With `copy_raw`, files that no
//! decoder currently handles are copied byte-for-byte under `<out>/raw/`.

use crate::pack::sha256_hex;
use serde::Serialize;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Classification and content metadata for one source file.
#[derive(Debug, Clone, Serialize)]
pub struct AssetCoverageEntry {
    /// Source path relative to the resolved asset root.
    pub path: String,
    /// Canonical asset folder used for classification.
    pub folder: String,
    /// Source filename extension without the leading dot.
    pub extension: String,
    /// Source file size in bytes.
    pub size: u64,
    /// Lowercase hexadecimal SHA-256 digest of the source bytes.
    pub sha256: String,
    /// `texture`, `mesh`, `skinned_mesh`, `skeleton`, `animation`, `table`,
    /// `map`, `effect`, `ui`, `audio`, `shader`, `raw`, `source`, `metadata`.
    pub handler: String,
    /// Tool command that consumes the file (`texture`, `mesh`, `character`,
    /// `animation`, `table`, `map`, `effects`, `ui`, `audio`, `shader`) or
    /// `raw`/`skip`.
    pub command: String,
    /// `convert`, `inventory`, `copy` or `skip`.
    pub action: String,
}

/// Asset inventory grouped by handler and action.
#[derive(Debug, Clone, Serialize)]
pub struct AssetCoverageReport {
    /// Root directory traversed for this report.
    pub asset_root: String,
    /// Number of files traversed.
    pub total_files: usize,
    /// Sum of the traversed file sizes in bytes.
    pub total_bytes: u64,
    /// Number of files assigned to each handler.
    pub by_handler: BTreeMap<String, usize>,
    /// Number of files assigned to each action.
    pub by_action: BTreeMap<String, usize>,
    /// Number of files left unclassified; currently always zero because raw is the fallback.
    pub unclassified: usize,
    /// Per-file coverage and content metadata.
    pub entries: Vec<AssetCoverageEntry>,
}

fn canonical_folder(first: &str) -> &'static str {
    match first.to_ascii_lowercase().as_str() {
        "ani" | "animations" => "Animations",
        "bgm" | "music" => "Music",
        "effect" | "effects" => "Effects",
        "env" | "environment" => "Environment",
        "mesh" | "meshes" => "Meshes",
        "objects" => "Objects",
        "shader" | "shaders" => "Shaders",
        "sound" | "sounds" => "Sounds",
        "texture" | "textures" => "Textures",
        "ui" => "UI",
        _ => "Other",
    }
}

fn is_known_effect_bin(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "mesheffects.bin"
            | "billeffect.bin"
            | "decaleffect.bin"
            | "taileffect.bin"
            | "parteffect.bin"
            | "skilleffect.bin"
            | "mobeffect.bin"
            | "containeffect.bin"
            | "effectedge.bin"
            | "an2info.bin"
            | "effectmeshlist.bin"
            | "effecttexturelist.bin"
            | "effectstexturelist.bin"
    )
}

fn is_known_ui_bin(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == "uitexturelist.bin"
        || lower == "textureset.bin"
        || lower.starts_with("strdef")
        || lower.contains("scene")
        || lower.starts_with("fieldscene")
        || lower.starts_with("loginscene")
        || lower.starts_with("selcharscene")
}

fn is_known_ui_dat(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with("charinfo")
        || lower.starts_with("story")
        || lower.starts_with("nstory")
        || lower.starts_with("nnstory")
        || lower.starts_with("ypoint")
}

fn classify(
    folder: &str,
    extension: &str,
    name: &str,
) -> (&'static str, &'static str, &'static str) {
    let ext = extension.to_ascii_lowercase();
    let lower = name.to_ascii_lowercase();
    match ext.as_str() {
        "jit" | "jit_old" | "dds" | "tga" => ("texture", "texture", "convert"),
        "msh" => ("skinned_mesh", "character", "convert"),
        "ms3" => ("mesh", "mesh", "convert"),
        "bon" => ("skeleton", "character", "convert"),
        "an2" => ("animation", "animation", "convert"),
        "hgt" | "akm" | "att" | "clr" | "nvi" | "scl" => ("map", "map", "convert"),
        "mp3" => ("audio", "audio", "convert"),
        "vsh" | "psh" => ("shader", "raw", "copy"),
        "wmv" | "ttf" | "ico" | "cur" | "ani" | "swi" => ("raw", "raw", "copy"),
        "txt" | "cam" => ("source", "raw", "copy"),
        "ini" | "scc" => ("metadata", "skip", "skip"),
        "bin" => match folder {
            "Animations" => {
                if lower == "an2chunk.bin" || lower == "treescale.bin" {
                    ("animation", "animation", "convert")
                } else {
                    ("table", "table", "convert")
                }
            }
            "Objects" | "Meshes" => {
                if lower == "meshlist.bin" || lower == "lodlist.bin" {
                    ("table", "table", "convert")
                } else {
                    ("raw", "raw", "copy")
                }
            }
            "Textures" => ("table", "table", "convert"),
            "Environment" => {
                if lower == "mapatt01.bin" || lower == "zoneconnect01.bin" {
                    ("map", "map", "convert")
                } else {
                    ("raw", "raw", "copy")
                }
            }
            "Effects" => {
                if is_known_effect_bin(name) {
                    ("effect", "effects", "convert")
                } else {
                    ("raw", "raw", "copy")
                }
            }
            "UI" => {
                if is_known_ui_bin(name) {
                    ("ui", "ui", "convert")
                } else {
                    ("raw", "raw", "copy")
                }
            }
            "Shaders" => ("shader", "audio", "inventory"),
            "Sounds" => ("audio", "audio", "convert"),
            _ => ("raw", "raw", "copy"),
        },
        "dat" if folder == "Environment" => ("map", "map", "convert"),
        "dat" if folder == "UI" && is_known_ui_dat(name) => ("ui", "ui", "convert"),
        "dat" if folder == "UI" => ("raw", "raw", "copy"),
        _ => ("raw", "raw", "copy"),
    }
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), std::io::Error> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            walk(&path, out)?;
        } else if entry.file_type()?.is_file() {
            out.push(path);
        }
    }
    Ok(())
}

/// Builds the coverage report; optionally copies every `copy`-action file.
pub fn export_asset_coverage(
    client_dir: &Path,
    out_dir: &Path,
    copy_raw: bool,
    copy_metadata: bool,
) -> Result<AssetCoverageReport, crate::ConvertError> {
    export_asset_coverage_with_copy_all(client_dir, out_dir, copy_raw, copy_metadata, false)
}

/// Builds a coverage report and optionally preserves every regular source file.
///
/// When `copy_all` is enabled, the output and resolved asset roots must be
/// disjoint. This prevents generated files from overlapping source data.
pub fn export_asset_coverage_with_copy_all(
    client_dir: &Path,
    out_dir: &Path,
    copy_raw: bool,
    copy_metadata: bool,
    copy_all: bool,
) -> Result<AssetCoverageReport, crate::ConvertError> {
    let asset_root = aika_profile::asset_layout::asset_root(client_dir);
    if copy_all {
        fs::create_dir_all(out_dir).map_err(|source| crate::ConvertError::Io {
            path: out_dir.to_path_buf(),
            source,
        })?;
        let source_root =
            fs::canonicalize(&asset_root).map_err(|source| crate::ConvertError::Io {
                path: asset_root.clone(),
                source,
            })?;
        let output_root = fs::canonicalize(out_dir).map_err(|source| crate::ConvertError::Io {
            path: out_dir.to_path_buf(),
            source,
        })?;
        if output_root.starts_with(&source_root) || source_root.starts_with(&output_root) {
            return Err(crate::ConvertError::InvalidArgument(
                "--copy-all requires disjoint output and asset roots".into(),
            ));
        }
    }
    let mut files = Vec::new();
    walk(&asset_root, &mut files).map_err(|source| crate::ConvertError::Io {
        path: asset_root.clone(),
        source,
    })?;
    files.sort();

    let mut entries = Vec::with_capacity(files.len());
    let mut by_handler: BTreeMap<String, usize> = BTreeMap::new();
    let mut by_action: BTreeMap<String, usize> = BTreeMap::new();
    let mut total_bytes = 0u64;

    for path in &files {
        let rel = path
            .strip_prefix(&asset_root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        let folder_raw = rel.split('/').next().unwrap_or("");
        let folder = canonical_folder(folder_raw);
        let extension = path
            .extension()
            .map(|e| e.to_string_lossy().into_owned())
            .unwrap_or_default();
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let (handler, command, action) = classify(folder, &extension, &name);
        let bytes = fs::read(path).map_err(|source| crate::ConvertError::Io {
            path: path.clone(),
            source,
        })?;
        let size = bytes.len() as u64;
        total_bytes += size;
        *by_handler.entry(handler.to_string()).or_insert(0) += 1;
        *by_action.entry(action.to_string()).or_insert(0) += 1;
        if copy_all || (action == "copy" && copy_raw) || (action == "skip" && copy_metadata) {
            let relative_path = path.strip_prefix(&asset_root).unwrap_or(path);
            let dst = out_dir.join("raw").join(relative_path);
            if let Some(parent) = dst.parent() {
                fs::create_dir_all(parent).map_err(|source| crate::ConvertError::Io {
                    path: parent.to_path_buf(),
                    source,
                })?;
            }
            fs::write(&dst, &bytes)
                .map_err(|source| crate::ConvertError::Io { path: dst, source })?;
        }
        entries.push(AssetCoverageEntry {
            path: rel,
            folder: folder.to_string(),
            extension,
            size,
            sha256: sha256_hex(&bytes),
            handler: handler.to_string(),
            command: command.to_string(),
            action: action.to_string(),
        });
    }

    Ok(AssetCoverageReport {
        asset_root: asset_root.display().to_string(),
        total_files: entries.len(),
        total_bytes,
        by_handler,
        by_action,
        unclassified: 0,
        entries,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_all_preserves_every_classification_and_rejects_overlapping_roots() {
        let base = std::env::temp_dir().join(format!("aika-assets-all-{}", std::process::id()));
        fs::create_dir(&base).unwrap();
        for (layout, prefix) in [("original", ""), ("alternative", "Assets/")] {
            let client = base.join(layout);
            let asset_root = if prefix.is_empty() {
                client.clone()
            } else {
                client.join("Assets")
            };
            let out = base.join(format!("{layout}-out"));
            let fixtures: [(&str, &[u8]); 5] = [
                (
                    if prefix.is_empty() {
                        "Sound/unknown.bin"
                    } else {
                        "Sounds/unknown.bin"
                    },
                    b"not audio",
                ),
                (
                    if prefix.is_empty() {
                        "Effect/EffectEdge.bin"
                    } else {
                        "Effects/EffectEdge.bin"
                    },
                    b"effect",
                ),
                ("UI/SomeScene.bin", b"scene"),
                ("UI/desktop.ini", b"metadata"),
                ("Other/raw.bin", b"raw"),
            ];
            for (relative, bytes) in fixtures {
                let path = asset_root.join(relative);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, bytes).unwrap();
            }
            let report =
                export_asset_coverage_with_copy_all(&client, &out, false, false, true).unwrap();
            assert_eq!(report.total_files, fixtures.len());
            for (relative, bytes) in fixtures {
                let entry = report.entries.iter().find(|e| e.path == relative).unwrap();
                let copied = fs::read(out.join("raw").join(relative)).unwrap();
                assert_eq!(copied, bytes);
                assert_eq!(entry.sha256, sha256_hex(&copied));
            }
            assert!(matches!(
                export_asset_coverage_with_copy_all(
                    &client,
                    &asset_root.join("out"),
                    false,
                    false,
                    true
                ),
                Err(crate::ConvertError::InvalidArgument(_))
            ));
            assert!(matches!(
                export_asset_coverage_with_copy_all(&client, &base, false, false, true),
                Err(crate::ConvertError::InvalidArgument(_))
            ));
        }
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn mob_effect_classification_is_case_insensitive_and_folder_specific() {
        assert_eq!(
            classify("Effects", "BIN", "MOBEFFECT.BIN"),
            ("effect", "effects", "convert")
        );
        assert_eq!(
            classify("Other", "bin", "MobEffect.bin"),
            ("raw", "raw", "copy")
        );
    }

    #[test]
    fn mob_effect_is_excluded_from_raw_copies_in_both_layouts() {
        let base = std::env::temp_dir().join(format!("aika-mob-assets-{}", std::process::id()));
        fs::create_dir(&base).unwrap();
        for (layout, folder, relative) in [
            ("Original", "Effect", "Effect"),
            ("Alternative", "Assets/Effects", "Effects"),
        ] {
            let client = base.join(layout);
            let effects = client.join(folder);
            let out = base.join(format!("{layout}-out"));
            fs::create_dir_all(&effects).unwrap();
            fs::write(effects.join("MobEffect.bin"), [0u8; 52]).unwrap();
            fs::write(effects.join("unknown.bin"), b"raw").unwrap();

            let report = export_asset_coverage(&client, &out, true, false).unwrap();
            let raw = out.join("raw").join(relative);
            let path = format!("{relative}/MobEffect.bin");
            let mob = report.entries.iter().find(|e| e.path == path).unwrap();
            assert_eq!(mob.handler, "effect");
            assert_eq!(mob.command, "effects");
            assert_eq!(mob.action, "convert");
            assert_eq!(report.by_action.get("convert"), Some(&1));
            assert_eq!(report.by_action.get("copy"), Some(&1));
            assert!(!raw.join("MobEffect.bin").exists());
            assert_eq!(fs::read(raw.join("unknown.bin")).unwrap(), b"raw");
        }
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn accounts_for_every_file_and_copies_raw() {
        let base =
            std::env::temp_dir().join(format!("aika-assets-coverage-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("Assets").join("Textures")).unwrap();
        fs::create_dir_all(base.join("Assets").join("Effects")).unwrap();
        fs::create_dir_all(base.join("Assets").join("UI")).unwrap();
        fs::write(base.join("Assets").join("Textures").join("a.jit"), b"JT31").unwrap();
        fs::write(base.join("Assets").join("Effects").join("raw.bin"), b"raw").unwrap();
        fs::write(base.join("Assets").join("UI").join("desktop.ini"), b"ini").unwrap();
        fs::write(base.join("Assets").join("UI").join("font.ttf"), b"font").unwrap();
        let out = base.join("out");
        let rep = export_asset_coverage(&base, &out, true, false).unwrap();
        assert_eq!(rep.total_files, 4);
        assert_eq!(rep.unclassified, 0);
        assert_eq!(rep.by_action.get("convert"), Some(&1));
        assert_eq!(rep.by_action.get("copy"), Some(&2));
        assert_eq!(rep.by_action.get("skip"), Some(&1));
        assert!(out.join("raw").join("Effects").join("raw.bin").is_file());
        assert!(out.join("raw").join("UI").join("font.ttf").is_file());
        assert!(!out.join("raw").join("UI").join("desktop.ini").exists());
        let _ = fs::remove_dir_all(&base);
    }
}
