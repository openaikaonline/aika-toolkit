//! Runtime asset pack: runs every converter and writes a versioned, hashed
//! manifest plus a per-file failure report.

use std::fs;
use std::path::{Path, PathBuf};

use aika_formats::table::ChecksumPolicy;
use aika_profile::VersionProfile;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::ConvertError;
use crate::batch::{BatchKind, BatchKindReport, run_batch_kind};

pub const PACK_FORMAT_VERSION: u32 = 1;
pub const PACK_MANIFEST_FILE: &str = "aika-pack.json";
pub const PACK_FAILURES_FILE: &str = "failures.json";
pub const PACK_GENERATOR: &str = "aika-convert";

/// One file of the runtime pack. The field set is the interchange contract
/// consumed by `aika-asset-pack` on the client.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackAsset {
    /// Stable namespaced identifier assigned to this output file.
    pub id: String,
    /// Asset category inferred from the output path.
    pub kind: String,
    /// File path relative to the pack root.
    pub path: String,
    /// Lowercase hexadecimal SHA-256 digest of the file contents.
    pub sha256: String,
    /// File size in bytes.
    pub size: u64,
}

/// One failure encountered while building the runtime pack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackFailure {
    /// Input item that failed during conversion.
    pub item: String,
    /// Error reported for the input item.
    pub error: String,
}

/// Runtime pack metadata, assets and failures.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackManifest {
    /// Version of the pack manifest format.
    pub format_version: u32,
    /// Content version supplied for this pack.
    pub content_version: String,
    /// Identifier of the tool that generated the pack.
    pub generator: String,
    /// Identifier of the client profile used for conversion.
    pub source_profile: String,
    /// Deterministic digest calculated from the pack asset entries.
    pub content_hash: String,
    /// Files included in the pack.
    pub assets: Vec<PackAsset>,
    /// Conversion failures recorded while building the pack.
    pub failures: Vec<PackFailure>,
}

/// Summary of a completed runtime pack export.
#[derive(Debug, Clone)]
pub struct PackReport {
    /// Path of the written pack manifest.
    pub manifest_path: PathBuf,
    /// Number of assets recorded in the manifest.
    pub assets: usize,
    /// Number of recorded conversion failures.
    pub failures: usize,
    /// Deterministic digest calculated from the pack asset entries.
    pub content_hash: String,
}

#[must_use]
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for byte in digest.iter() {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

fn collect_files(root: &Path, dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), ConvertError> {
    let read = fs::read_dir(dir).map_err(|source| ConvertError::Io {
        path: dir.to_path_buf(),
        source,
    })?;
    let mut entries: Vec<PathBuf> = read.flatten().map(|entry| entry.path()).collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            collect_files(root, &path, out)?;
        } else if path.is_file() {
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            if rel == PACK_MANIFEST_FILE || rel == PACK_FAILURES_FILE {
                continue;
            }
            out.push(path);
        }
    }
    Ok(())
}

fn classify(directory: &str, extension: &str) -> &'static str {
    match directory {
        "textures" => "texture",
        "tables" => "table",
        "meshes" | "characters" | "animations" | "maps" => "model",
        "effects" => "effect",
        "ui" => {
            if extension.eq_ignore_ascii_case("json") {
                "ui_layout"
            } else {
                "ui_atlas"
            }
        }
        _ => "table",
    }
}

fn asset_id(kind: &str, relative: &str) -> String {
    let stem = relative
        .rsplit_once('.')
        .map_or(relative, |(without_ext, _)| without_ext);
    let sanitized: String = stem
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-' | ':' | '/') {
                ch
            } else {
                '.'
            }
        })
        .collect();
    format!("{kind}.{}", sanitized.replace('/', "."))
}

#[must_use]
pub fn content_hash(assets: &[PackAsset]) -> String {
    let mut lines: Vec<String> = assets
        .iter()
        .map(|asset| format!("{}\0{}", asset.path, asset.sha256))
        .collect();
    lines.sort();
    let mut hasher = Sha256::new();
    for line in lines {
        hasher.update(line.as_bytes());
        hasher.update(b"\n");
    }
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for byte in digest.iter() {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// Scans an output tree and builds the pack manifest, turning unreadable files
/// and batch failures into reported entries instead of aborting the run.
pub fn build_pack_manifest(
    root: &Path,
    content_version: &str,
    source_profile: &str,
    reports: &[BatchKindReport],
) -> Result<PackManifest, ConvertError> {
    let mut files = Vec::new();
    collect_files(root, root, &mut files)?;

    let mut failures: Vec<PackFailure> = reports
        .iter()
        .flat_map(|report| {
            report.failures.iter().map(|failure| PackFailure {
                item: failure.item.clone(),
                error: failure.error.clone(),
            })
        })
        .collect();

    let mut assets = Vec::with_capacity(files.len());
    let mut used_ids: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();

    for path in files {
        let relative = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let directory = relative.split('/').next().unwrap_or("");
        let extension = path
            .extension()
            .map(|ext| ext.to_string_lossy().into_owned())
            .unwrap_or_default();
        let kind = classify(directory, &extension);

        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) => {
                failures.push(PackFailure {
                    item: relative,
                    error: error.to_string(),
                });
                continue;
            }
        };

        let mut id = asset_id(kind, &relative);
        let mut suffix = 1_u32;
        while !used_ids.insert(id.clone()) {
            id = format!("{}.{suffix}", asset_id(kind, &relative));
            suffix = suffix.saturating_add(1);
        }

        assets.push(PackAsset {
            id,
            kind: kind.to_owned(),
            path: relative,
            sha256: sha256_hex(&bytes),
            size: bytes.len() as u64,
        });
    }

    assets.sort_by_key(|asset| asset.path.clone());
    failures.sort_by_key(|failure| failure.item.clone());

    Ok(PackManifest {
        format_version: PACK_FORMAT_VERSION,
        content_version: content_version.to_owned(),
        generator: String::from(PACK_GENERATOR),
        source_profile: source_profile.to_owned(),
        content_hash: content_hash(&assets),
        assets,
        failures,
    })
}

pub fn write_pack_manifest(
    root: &Path,
    content_version: &str,
    source_profile: &str,
    reports: &[BatchKindReport],
) -> Result<PackManifest, ConvertError> {
    let manifest = build_pack_manifest(root, content_version, source_profile, reports)?;

    let manifest_path = root.join(PACK_MANIFEST_FILE);
    let text = serde_json::to_string_pretty(&manifest).map_err(|error| {
        ConvertError::InvalidArgument(format!("manifest serialization failed: {error}"))
    })?;
    fs::write(&manifest_path, text).map_err(|source| ConvertError::Io {
        path: manifest_path,
        source,
    })?;

    let failures_path = root.join(PACK_FAILURES_FILE);
    let failures_text = serde_json::to_string_pretty(&manifest.failures).map_err(|error| {
        ConvertError::InvalidArgument(format!("failure serialization failed: {error}"))
    })?;
    fs::write(&failures_path, failures_text).map_err(|source| ConvertError::Io {
        path: failures_path,
        source,
    })?;

    Ok(manifest)
}

/// Converts every supported asset kind of a client into a runtime pack.
pub fn convert_client_to_pack(
    client_dir: &Path,
    profile: &VersionProfile,
    out_root: &Path,
    jobs: usize,
    resume: bool,
    content_version: &str,
) -> Result<PackReport, ConvertError> {
    convert_client_to_pack_with_policy(
        client_dir,
        profile,
        out_root,
        jobs,
        resume,
        content_version,
        ChecksumPolicy::Required,
    )
}

/// Converts every supported asset kind of a client into a runtime pack using an
/// explicit [`ChecksumPolicy`] for binary tables.
pub fn convert_client_to_pack_with_policy(
    client_dir: &Path,
    profile: &VersionProfile,
    out_root: &Path,
    jobs: usize,
    resume: bool,
    content_version: &str,
    table_policy: ChecksumPolicy,
) -> Result<PackReport, ConvertError> {
    let kinds = [
        BatchKind::Textures,
        BatchKind::Tables,
        BatchKind::Meshes,
        BatchKind::Characters,
        BatchKind::Animations,
        BatchKind::Maps,
        BatchKind::Effects,
        BatchKind::Ui,
    ];

    let mut reports = Vec::with_capacity(kinds.len());
    for kind in kinds {
        reports.push(run_batch_kind(
            kind,
            client_dir,
            profile,
            out_root,
            jobs,
            resume,
            table_policy,
        )?);
    }

    let manifest = write_pack_manifest(out_root, content_version, &profile.id, &reports)?;

    Ok(PackReport {
        manifest_path: out_root.join(PACK_MANIFEST_FILE),
        assets: manifest.assets.len(),
        failures: manifest.failures.len(),
        content_hash: manifest.content_hash,
    })
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::{
        PACK_FORMAT_VERSION, PACK_MANIFEST_FILE, PackAsset, asset_id, build_pack_manifest,
        content_hash, sha256_hex,
    };
    use crate::batch::BatchKindReport;

    fn temp_root(tag: &str) -> std::path::PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let root = std::env::temp_dir().join(format!("aika-pack-convert-{tag}-{unique}"));
        fs::create_dir_all(&root).expect("create temp dir");
        root
    }

    fn report_with_failure() -> BatchKindReport {
        let mut report = BatchKindReport {
            kind: String::from("characters"),
            total: 1,
            converted: 0,
            skipped: 0,
            failed: 1,
            output_bytes: 0,
            elapsed_secs: 0.0,
            collisions: Vec::new(),
            failures: Vec::new(),
        };
        report.failures.push(crate::batch::BatchFailure {
            item: String::from("CH99.bon"),
            error: String::from("missing mesh part"),
        });
        report
    }

    #[test]
    fn hashes_classifies_and_reports_failures() {
        let root = temp_root("manifest");
        fs::create_dir_all(root.join("characters")).expect("dir");
        fs::create_dir_all(root.join("ui")).expect("dir");
        fs::write(root.join("characters/ch01.glb"), b"glb-bytes").expect("write");
        fs::write(root.join("ui/hud.png"), b"png-bytes").expect("write");
        fs::write(root.join("ui/login.json"), b"{}").expect("write");
        fs::write(root.join(PACK_MANIFEST_FILE), b"{}").expect("write");

        let manifest = build_pack_manifest(&root, "test", "synthetic", &[report_with_failure()])
            .expect("manifest");

        assert_eq!(manifest.format_version, PACK_FORMAT_VERSION);
        assert_eq!(manifest.assets.len(), 3, "manifest file itself is skipped");
        assert_eq!(manifest.failures.len(), 1);
        assert_eq!(manifest.failures[0].item, "CH99.bon");

        let character = manifest
            .assets
            .iter()
            .find(|asset| asset.path == "characters/ch01.glb")
            .expect("character asset");
        assert_eq!(character.kind, "model");
        assert_eq!(character.sha256, sha256_hex(b"glb-bytes"));
        assert_eq!(character.size, 9);

        let ui_png = manifest
            .assets
            .iter()
            .find(|asset| asset.path == "ui/hud.png")
            .expect("png asset");
        assert_eq!(ui_png.kind, "ui_atlas");
        let ui_json = manifest
            .assets
            .iter()
            .find(|asset| asset.path == "ui/login.json")
            .expect("json asset");
        assert_eq!(ui_json.kind, "ui_layout");

        assert_eq!(manifest.content_hash, content_hash(&manifest.assets));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn ids_are_unique_when_stems_collide() {
        let root = temp_root("ids");
        fs::create_dir_all(root.join("tables")).expect("dir");
        fs::write(root.join("tables/items.json"), b"json").expect("write");
        fs::write(root.join("tables/items.bin"), b"bin").expect("write");

        let manifest = build_pack_manifest(&root, "test", "synthetic", &[]).expect("manifest");
        assert_eq!(manifest.assets.len(), 2);
        let ids: std::collections::BTreeSet<&str> = manifest
            .assets
            .iter()
            .map(|asset| asset.id.as_str())
            .collect();
        assert_eq!(ids.len(), 2);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn content_hash_is_order_independent() {
        let a = PackAsset {
            id: String::from("a"),
            kind: String::from("table"),
            path: String::from("tables/a.json"),
            sha256: sha256_hex(b"a"),
            size: 1,
        };
        let b = PackAsset {
            id: String::from("b"),
            kind: String::from("table"),
            path: String::from("tables/b.json"),
            sha256: sha256_hex(b"b"),
            size: 1,
        };
        assert_eq!(content_hash(&[a.clone(), b.clone()]), content_hash(&[b, a]));
    }

    #[test]
    fn asset_ids_are_namespaced_and_sanitized() {
        assert_eq!(
            asset_id("model", "characters/ch01.glb"),
            "model.characters.ch01"
        );
        assert_eq!(asset_id("ui_atlas", "ui/hud 01.png"), "ui_atlas.ui.hud.01");
    }
}
