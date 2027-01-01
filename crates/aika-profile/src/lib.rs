//! Data-driven client version profiles, weighted signature detection, and client configuration.
//!
//! Built-in profiles are embedded from `profiles/*.toml` via `include_str!`.
//! Additional profiles can be loaded at runtime from `extra_profiles_dir` in `aika.toml`.
//! Profile detection relies exclusively on binary signatures (never on folder or server names).

pub mod asset_layout;
pub mod config;
pub mod detect;
pub mod schema;

pub use config::{
    resolve_client, resolve_client_dir, ClientConfig, ConfiguredClient, ResolvedClient,
    CONFIG_FILE_NAME, ENV_CLIENT_DIR,
};
pub use detect::{DetectionOutcome, DetectionReport, ProfileScore, SignatureMatch};
pub use schema::{
    AniTableSpec, BoneAniListTableSpec, DetectSpec, FeaturesSpec, FormatsSpec, ItemListTableSpec,
    ProfileStatus, SignatureRule, SkillDataTableSpec, SlTableSpec, TableContainerSpec, TablesSpec,
    VersionProfile,
};

use serde::Serialize;
use std::collections::{BTreeMap, HashSet};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;

/// Non-asset directories skipped during recursive directory traversal.
const SKIPPED_DIRS: &[&str] = &[
    ".git",
    "target",
    "out",
    "logs",
    "node_modules",
    "__pycache__",
];

/// Returns `true` if a directory should be skipped when scanning for game assets.
pub fn is_skipped_dir_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    SKIPPED_DIRS.iter().any(|&ex| ex == lower)
}

/// Errors encountered while loading configuration or profiles.
#[derive(Debug, Error)]
pub enum ProfileError {
    /// No client directory could be resolved from the available configuration.
    #[error(
        "no client directory configured. Provide one via:\n  \
         1. --client-dir <PATH>\n  \
         2. --client <NAME> (defined in `{CONFIG_FILE_NAME}`)\n  \
         3. {ENV_CLIENT_DIR}=<PATH> environment variable\n  \
         4. `{CONFIG_FILE_NAME}` (copy `aika.example.toml` to `{CONFIG_FILE_NAME}` and set `[[client]]`)"
    )]
    MissingClientDir,

    /// The requested client name is absent from the configuration.
    #[error("configured client `{name}` not found in {path}")]
    UnknownConfiguredClient {
        /// Requested configured client name.
        name: String,
        /// Path associated with the operation.
        path: PathBuf,
    },

    /// Error message: `client directory does not exist: {0}`.
    #[error("client directory does not exist: {0}")]
    ClientDirNotFound(
        /// Client directory path that does not exist.
        PathBuf,
    ),

    /// The requested profile identifier was not found.
    #[error("unknown profile `{0}`")]
    UnknownProfile(
        /// Profile identifier that was not found.
        String,
    ),

    /// A profile refers to a parent that was not loaded.
    #[error("profile `{child}` extends unknown parent profile `{parent}`")]
    MissingParentProfile {
        /// Identifier of the profile declaring the parent.
        child: String,
        /// Identifier of the missing parent profile.
        parent: String,
    },

    /// Profile inheritance contains a cycle.
    #[error("circular `extends` inheritance detected at profile `{0}`")]
    CircularInheritance(
        /// Profile identifier at which the cycle was detected.
        String,
    ),

    /// Error message: `failed to read {path}: {source}`.
    #[error("failed to read {path}: {source}")]
    Io {
        /// Path associated with the operation.
        path: PathBuf,
        /// Underlying error.
        #[source]
        source: std::io::Error,
    },

    /// Error message: `failed to parse TOML in {path}: {source}`.
    #[error("failed to parse TOML in {path}: {source}")]
    Toml {
        /// Path associated with the operation.
        path: PathBuf,
        /// Underlying error.
        #[source]
        source: Box<toml::de::Error>,
    },
}

/// Confidence marker used across format specifications and header probes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Confidence {
    /// Verified directly against real client binary assets.
    Confirmed,
    /// Hypothesis derived from specification analysis awaiting full verification.
    Hypothesis(
        /// Label identifying the source of the hypothesis.
        &'static str,
    ),
    /// Not yet determined.
    Unknown,
}

impl fmt::Display for Confidence {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Confidence::Confirmed => write!(f, "[CONFIRMED]"),
            Confidence::Hypothesis(src) => write!(f, "[HYPOTHESIS: {src}]"),
            Confidence::Unknown => write!(f, "[UNKNOWN]"),
        }
    }
}

/// Built-in profiles embedded from `profiles/*.toml` at compile time.
const BUILTIN_PROFILES: &[(&str, &str)] = &[
    (
        "profiles/base.toml",
        include_str!("../../../profiles/base.toml"),
    ),
    (
        "profiles/header12_suffix6_sl304.toml",
        include_str!("../../../profiles/header12_suffix6_sl304.toml"),
    ),
    (
        "profiles/header12_suffix11_sl72.toml",
        include_str!("../../../profiles/header12_suffix11_sl72.toml"),
    ),
    (
        "profiles/header12_skel160_sl72.toml",
        include_str!("../../../profiles/header12_skel160_sl72.toml"),
    ),
    (
        "profiles/noheader_item464_skel160.toml",
        include_str!("../../../profiles/noheader_item464_skel160.toml"),
    ),
    (
        "profiles/noheader_item448_skel160.toml",
        include_str!("../../../profiles/noheader_item448_skel160.toml"),
    ),
];

/// Registry of resolved [`VersionProfile`] definitions (built-in + optional runtime extras).
#[derive(Debug, Clone, Default)]
pub struct ProfileRegistry {
    /// Loaded profiles after inheritance resolution.
    pub profiles: Vec<VersionProfile>,
}

impl ProfileRegistry {
    /// Loads all built-in profiles embedded in the binary and resolves `extends` inheritance.
    pub fn load_builtins() -> Result<Self, ProfileError> {
        Self::load_with_extra_dir(None)
    }

    /// Loads built-in profiles plus any `*.toml` files from an optional `extra_profiles_dir`.
    pub fn load_with_extra_dir(extra_dir: Option<&Path>) -> Result<Self, ProfileError> {
        let mut raw_tables: BTreeMap<String, (PathBuf, toml::Table)> = BTreeMap::new();

        for (label, source) in BUILTIN_PROFILES {
            let path = PathBuf::from(label);
            let table: toml::Table = toml::from_str(source).map_err(|e| ProfileError::Toml {
                path: path.clone(),
                source: Box::new(e),
            })?;
            let id = table
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or("unknown")
                .to_string();
            raw_tables.insert(id, (path, table));
        }

        if let Some(dir) = extra_dir {
            if dir.is_dir() {
                let mut entries: Vec<PathBuf> = fs::read_dir(dir)
                    .map_err(|source| ProfileError::Io {
                        path: dir.to_path_buf(),
                        source,
                    })?
                    .filter_map(|e| e.ok().map(|entry| entry.path()))
                    .filter(|p| {
                        p.extension()
                            .is_some_and(|e| e.eq_ignore_ascii_case("toml"))
                    })
                    .collect();
                entries.sort();
                for path in entries {
                    let text = fs::read_to_string(&path).map_err(|source| ProfileError::Io {
                        path: path.clone(),
                        source,
                    })?;
                    let table: toml::Table =
                        toml::from_str(&text).map_err(|e| ProfileError::Toml {
                            path: path.clone(),
                            source: Box::new(e),
                        })?;
                    if let Some(id) = table.get("id").and_then(|v| v.as_str()) {
                        raw_tables.insert(id.to_string(), (path, table));
                    }
                }
            }
        }

        let mut resolved = Vec::with_capacity(raw_tables.len());
        for id in raw_tables.keys() {
            let mut visiting = HashSet::new();
            let merged = resolve_extends(id, &raw_tables, &mut visiting)?;
            let path = raw_tables[id].0.clone();
            let profile: VersionProfile =
                toml::Value::Table(merged)
                    .try_into()
                    .map_err(|e| ProfileError::Toml {
                        path,
                        source: Box::new(e),
                    })?;
            resolved.push(profile);
        }

        Ok(Self { profiles: resolved })
    }

    /// Returns a resolved profile by its `id`.
    pub fn get(&self, id: &str) -> Option<&VersionProfile> {
        self.profiles.iter().find(|p| p.id == id)
    }

    /// Detects the best-matching concrete profile for `client_root` using weighted signatures.
    pub fn detect(&self, client_root: &Path) -> Result<DetectionReport, ProfileError> {
        if !client_root.is_dir() {
            return Err(ProfileError::ClientDirNotFound(client_root.to_path_buf()));
        }
        Ok(detect::detect_profile(&self.profiles, client_root))
    }

    /// Renders `docs/PROFILES.md` directly from the resolved built-in profiles.
    pub fn render_markdown_docs(&self) -> String {
        let mut md = String::new();
        md.push_str("# Client Version Profiles\n\n");
        md.push_str(
            "> Generated directly from `profiles/*.toml` via `aika-inspect profile --render-docs`. Do not hand-edit.\n\n",
        );
        md.push_str(
            "| Profile ID | Status | 12B Header | Suffix | ItemList B | SkillData B | SL B | Skeletons | AniTable Slots | Min Score |\n",
        );
        md.push_str("| :--- | :---: | :---: | :---: | ---: | ---: | ---: | ---: | ---: | ---: |\n");

        for p in &self.profiles {
            if p.is_abstract {
                continue;
            }
            let hdr = if p.table_container.header_len > 0 {
                format!(
                    "{} B (`{}`)",
                    p.table_container.header_len, p.table_container.header_tag
                )
            } else {
                "None".to_string()
            };
            let suffix = if p.table_container.filename_suffix.is_empty() {
                "—".to_string()
            } else {
                format!("`{}`", p.table_container.filename_suffix)
            };
            md.push_str(&format!(
                "| `{}` | `{}` | {} | {} | {} | {} | {} | {} | {} | {} |\n",
                p.id,
                p.status,
                hdr,
                suffix,
                p.tables.item_list.record_size,
                p.tables.skill_data.record_size,
                p.tables.sl.record_size,
                p.tables.bone_ani_list.skeleton_capacity,
                p.tables.ani_table.slots,
                p.detect.min_score,
            ));
        }

        md.push_str("\n## Profile Details\n");
        for p in &self.profiles {
            if p.is_abstract {
                continue;
            }
            md.push_str(&format!("\n### `{}` — {}\n\n", p.id, p.display_name));
            md.push_str(&format!("- **Status**: `{}`\n", p.status));
            if !p.notes.is_empty() {
                md.push_str(&format!("- **Notes**: {}\n", p.notes));
            }
            md.push_str(&format!(
                "- **Formats**: `.jit` ({}), `.msh` v{}, `.MS3` magic {}, `.an2` v{:?}, `.akm` zone-tag length {}\n",
                p.formats.jit.join(", "),
                p.formats.msh.version,
                p.formats.ms3.magic,
                p.formats.an2.versions,
                p.formats.akm.zone_tag_len,
            ));
            md.push_str(&format!(
                "- **Detection** (`min_score = {}`):\n",
                p.detect.min_score
            ));
            for sig in &p.detect.signature {
                md.push_str(&format!("  - `w={}` {}\n", sig.weight(), sig.summary()));
            }
        }
        md
    }
}

fn resolve_extends(
    id: &str,
    raw: &BTreeMap<String, (PathBuf, toml::Table)>,
    visiting: &mut HashSet<String>,
) -> Result<toml::Table, ProfileError> {
    if !visiting.insert(id.to_string()) {
        return Err(ProfileError::CircularInheritance(id.to_string()));
    }
    let (_, child) = raw
        .get(id)
        .ok_or_else(|| ProfileError::UnknownProfile(id.to_string()))?;

    let result = if let Some(parent_id) = child.get("extends").and_then(|v| v.as_str()) {
        if !raw.contains_key(parent_id) {
            return Err(ProfileError::MissingParentProfile {
                child: id.to_string(),
                parent: parent_id.to_string(),
            });
        }
        let mut base = resolve_extends(parent_id, raw, visiting)?;
        // Never inherit `abstract = true` from a parent unless child explicitly sets it.
        base.remove("abstract");
        merge_tables(&mut base, child);
        base
    } else {
        child.clone()
    };

    visiting.remove(id);
    Ok(result)
}

/// Recursively merges `overlay` into `base`; child keys override parent keys.
fn merge_tables(base: &mut toml::Table, overlay: &toml::Table) {
    for (k, v) in overlay {
        match (base.get_mut(k), v) {
            (Some(toml::Value::Table(base_sub)), toml::Value::Table(over_sub)) => {
                merge_tables(base_sub, over_sub);
            }
            _ => {
                base.insert(k.clone(), v.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("time")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aika_prof_{label}_{nanos}"));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    fn write_sized(path: &Path, len: usize, prefix: &[u8]) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create parent");
        }
        let mut buf = vec![0u8; len];
        let n = prefix.len().min(len);
        buf[..n].copy_from_slice(&prefix[..n]);
        fs::write(path, buf).expect("write synthetic file");
    }

    #[test]
    fn synthetic_detect_header12_suffix6_sl304() {
        let dir = unique_temp_dir("h12_s6");
        write_sized(&dir.join("Nation.bin"), 8, b"E0010416");
        write_sized(&dir.join("ItemList6.bin"), 64, b"BR00022I");
        write_sized(&dir.join("SL.bin"), 68_096, b"");
        write_sized(&dir.join("Ani/BoneAniList.bin"), 5_918_120, b"");
        write_sized(&dir.join("Ani/AniTable.bin"), 6_333_600, b"");

        let reg = ProfileRegistry::load_builtins().expect("builtins");
        let rep = reg.detect(&dir).expect("detect");
        match rep.outcome {
            DetectionOutcome::Matched(p) => {
                assert_eq!(p.id, "header12_suffix6_sl304");
                assert_eq!(p.formats.msh.version, 2); // inherited from base.toml
                assert_eq!(p.tables.sl.record_size, 304);
            }
            other => panic!("expected Matched, got {other:?}"),
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn synthetic_detect_header12_suffix11_sl72() {
        let dir = unique_temp_dir("h12_s11");
        write_sized(&dir.join("Nation.bin"), 8, b"E001041f");
        write_sized(&dir.join("ItemList11.bin"), 64, b"TK00003I");
        write_sized(&dir.join("SL.bin"), 16_128, b"");
        write_sized(&dir.join("Ani/BoneAniList.bin"), 5_918_120, b"");
        write_sized(&dir.join("Ani/AniTable.bin"), 5_532_800, b"");

        let reg = ProfileRegistry::load_builtins().expect("builtins");
        let rep = reg.detect(&dir).expect("detect");
        match rep.outcome {
            DetectionOutcome::Matched(p) => {
                assert_eq!(p.id, "header12_suffix11_sl72");
                assert_eq!(p.tables.ani_table.slots, 1520);
            }
            other => panic!("expected Matched, got {other:?}"),
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn synthetic_detect_header12_skel160_sl72() {
        let dir = unique_temp_dir("h12_sk160");
        write_sized(&dir.join("Nation.bin"), 8, b"E0010409");
        write_sized(&dir.join("ItemList0.bin"), 64, b"GB00003I");
        write_sized(&dir.join("SL.bin"), 16_128, b"");
        write_sized(&dir.join("Ani/BoneAniList.bin"), 3_640_840, b"");
        write_sized(&dir.join("Ani/AniTable.bin"), 2_016_000, b"");

        let reg = ProfileRegistry::load_builtins().expect("builtins");
        let rep = reg.detect(&dir).expect("detect");
        match rep.outcome {
            DetectionOutcome::Matched(p) => {
                assert_eq!(p.id, "header12_skel160_sl72");
                assert_eq!(p.tables.bone_ani_list.skeleton_capacity, 160);
            }
            other => panic!("expected Matched, got {other:?}"),
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn synthetic_detect_noheader_item464_skel160() {
        let dir = unique_temp_dir("nohdr_464");
        write_sized(&dir.join("Nation.bin"), 8, b"E0010409");
        write_sized(&dir.join("ItemList0.bin"), 64, &[0xBE, 0xC7, 0xC2, 0xCF]);
        write_sized(&dir.join("SkillData0.bin"), 8_592_004, b"");
        write_sized(&dir.join("SL.bin"), 16_128, b"");
        write_sized(&dir.join("Ani/BoneAniList.bin"), 3_640_600, b"");
        write_sized(&dir.join("Ani/AniTable.bin"), 2_016_000, b"");

        let reg = ProfileRegistry::load_builtins().expect("builtins");
        let rep = reg.detect(&dir).expect("detect");
        match rep.outcome {
            DetectionOutcome::Matched(p) => {
                assert_eq!(p.id, "noheader_item464_skel160");
                assert_eq!(p.table_container.header_len, 0);
            }
            other => panic!("expected Matched, got {other:?}"),
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn synthetic_detect_noheader_item448_skel160() {
        let dir = unique_temp_dir("nohdr_448");
        write_sized(&dir.join("Nation.bin"), 8, b"E0010409");
        write_sized(&dir.join("ItemList0.bin"), 64, &[0xBE, 0xC7, 0xC2, 0xCF]);
        write_sized(&dir.join("SL.bin"), 11_088, b"");
        write_sized(&dir.join("Ani/BoneAniList.bin"), 3_640_600, b"");
        write_sized(&dir.join("Ani/AniTable.bin"), 2_016_000, b"");

        let reg = ProfileRegistry::load_builtins().expect("builtins");
        let rep = reg.detect(&dir).expect("detect");
        match rep.outcome {
            DetectionOutcome::Matched(p) => {
                assert_eq!(p.id, "noheader_item448_skel160");
                assert_eq!(p.tables.item_list.record_size, 448);
            }
            other => panic!("expected Matched, got {other:?}"),
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn unknown_and_tie_reporting_with_extra_profiles_dir() {
        let client_dir = unique_temp_dir("tie_client");
        let extra_dir = unique_temp_dir("tie_profiles");

        // Empty client directory must yield Unknown
        let reg = ProfileRegistry::load_builtins().expect("builtins");
        let empty_rep = reg.detect(&client_dir).expect("detect empty");
        assert_eq!(empty_rep.outcome, DetectionOutcome::Unknown);

        // Two extra profiles with identical signatures & weights must yield Ambiguous
        fs::create_dir_all(client_dir.join("Sub")).expect("mkdir");
        fs::write(client_dir.join("version.ini"), "[Version]\nBuild=42\n").expect("ini");
        fs::write(client_dir.join("Sub/a.dat"), b"1").expect("a");
        fs::write(client_dir.join("Sub/b.dat"), b"2").expect("b");

        let mk_prof = |id: &str| {
            format!(
                "id = \"{id}\"\n\
                 display_name = \"{id}\"\n\
                 extends = \"base\"\n\
                 status = \"hypothesis\"\n\
                 [detect]\nmin_score = 3\n\
                 [[detect.signature]]\nkind = \"dir_exists\"\npath = \"Sub\"\nweight = 1\n\
                 [[detect.signature]]\nkind = \"ini_key\"\npath = \"version.ini\"\nsection = \"Version\"\nkey = \"Build\"\nregex = \"^\\\\d+$\"\nweight = 1\n\
                 [[detect.signature]]\nkind = \"file_count\"\nglob = \"Sub/*.dat\"\nmin = 2\nmax = 3\nweight = 1\n"
            )
        };
        fs::write(extra_dir.join("tie-a.toml"), mk_prof("tie-a")).expect("write a");
        fs::write(extra_dir.join("tie-b.toml"), mk_prof("tie-b")).expect("write b");

        let reg_extra = ProfileRegistry::load_with_extra_dir(Some(&extra_dir)).expect("load extra");
        let tie_rep = reg_extra.detect(&client_dir).expect("detect tie");
        match tie_rep.outcome {
            DetectionOutcome::Ambiguous { tied_ids, score } => {
                assert_eq!(score, 3);
                assert_eq!(tied_ids, vec!["tie-a", "tie-b"]);
            }
            other => panic!("expected Ambiguous tie, got {other:?}"),
        }

        let _ = fs::remove_dir_all(&client_dir);
        let _ = fs::remove_dir_all(&extra_dir);
    }

    #[test]
    fn config_precedence_supports_named_clients() {
        let dir = unique_temp_dir("cfg_named");
        let cfg_path = dir.join("aika.toml");
        fs::write(
            &cfg_path,
            "default_client = \"main\"\n\
             output_dir = \"out\"\n\
             [[client]]\nname = \"main\"\npath = \"/tmp/one\"\nprofile = \"auto\"\n\
             [[client]]\nname = \"alt\"\npath = \"/tmp/two\"\nprofile = \"header12_suffix11_sl72\"\n",
        )
        .expect("write config");

        let r1 = resolve_client(None, Some("alt"), Some(&cfg_path)).expect("alt client");
        assert_eq!(r1.path, PathBuf::from("/tmp/two"));
        assert_eq!(r1.profile_hint.as_deref(), Some("header12_suffix11_sl72"));
        assert_eq!(r1.output_dir, Some(PathBuf::from("out")));

        let r2 = resolve_client(Some(Path::new("/explicit")), Some("alt"), Some(&cfg_path))
            .expect("explicit wins");
        assert_eq!(r2.path, PathBuf::from("/explicit"));

        let _ = fs::remove_dir_all(&dir);
    }
}
