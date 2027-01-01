//! Data model for `profiles/*.toml` definitions.

use serde::{Deserialize, Serialize};
use std::fmt;

/// Confidence status of a profile or table specification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ProfileStatus {
    Confirmed,
    #[default]
    Hypothesis,
    Unknown,
}

impl fmt::Display for ProfileStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ProfileStatus::Confirmed => write!(f, "confirmed"),
            ProfileStatus::Hypothesis => write!(f, "hypothesis"),
            ProfileStatus::Unknown => write!(f, "unknown"),
        }
    }
}

/// Weighted detection specification (`[detect]`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct DetectSpec {
    #[serde(default)]
    pub min_score: u32,
    #[serde(default)]
    pub signature: Vec<SignatureRule>,
}

/// Supported signature kinds in `[[detect.signature]]`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SignatureRule {
    FileExists {
        path: String,
        weight: u32,
    },
    DirExists {
        path: String,
        weight: u32,
    },
    FileSize {
        path: String,
        equals: u64,
        weight: u32,
    },
    FileSizeMultipleOf {
        path: String,
        multiple: u64,
        weight: u32,
    },
    MagicAt {
        path: String,
        #[serde(default)]
        offset: u64,
        hex: String,
        weight: u32,
    },
    TableHeaderTag {
        glob: String,
        #[serde(default)]
        offset: u64,
        ascii: String,
        weight: u32,
    },
    IniKey {
        path: String,
        section: String,
        key: String,
        regex: String,
        weight: u32,
    },
    FileCount {
        glob: String,
        #[serde(default)]
        min: Option<usize>,
        #[serde(default)]
        max: Option<usize>,
        weight: u32,
    },
}

impl SignatureRule {
    pub fn weight(&self) -> u32 {
        match self {
            SignatureRule::FileExists { weight, .. }
            | SignatureRule::DirExists { weight, .. }
            | SignatureRule::FileSize { weight, .. }
            | SignatureRule::FileSizeMultipleOf { weight, .. }
            | SignatureRule::MagicAt { weight, .. }
            | SignatureRule::TableHeaderTag { weight, .. }
            | SignatureRule::IniKey { weight, .. }
            | SignatureRule::FileCount { weight, .. } => *weight,
        }
    }

    pub fn summary(&self) -> String {
        match self {
            SignatureRule::FileExists { path, .. } => format!("file_exists({path})"),
            SignatureRule::DirExists { path, .. } => format!("dir_exists({path})"),
            SignatureRule::FileSize { path, equals, .. } => {
                format!("file_size({path} == {equals})")
            }
            SignatureRule::FileSizeMultipleOf { path, multiple, .. } => {
                format!("file_size_multiple_of({path} % {multiple} == 0)")
            }
            SignatureRule::MagicAt {
                path, offset, hex, ..
            } => format!("magic_at({path} @ 0x{offset:X} == {hex})"),
            SignatureRule::TableHeaderTag {
                glob,
                offset,
                ascii,
                ..
            } => format!("table_header_tag({glob} @ 0x{offset:X} == {ascii:?})"),
            SignatureRule::IniKey {
                path,
                section,
                key,
                regex,
                ..
            } => format!("ini_key({path} [{section}] {key} =~ /{regex}/)"),
            SignatureRule::FileCount { glob, min, max, .. } => {
                format!("file_count({glob}, min={min:?}, max={max:?})")
            }
        }
    }
}

fn default_string_encoding() -> String {
    "cp1252".to_string()
}

/// `[table_container]` metadata.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct TableContainerSpec {
    #[serde(default)]
    pub header_len: usize,
    #[serde(default)]
    pub header_tag: String,
    #[serde(default)]
    pub checksum: String,
    #[serde(default)]
    pub cipher: String,
    #[serde(default)]
    pub filename_suffix: String,
    #[serde(default = "default_string_encoding")]
    pub string_encoding: String,
    #[serde(default)]
    pub string_encoding_fallback: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct ItemListTableSpec {
    #[serde(default)]
    pub file_glob: String,
    #[serde(default)]
    pub record_size: usize,
    #[serde(default)]
    pub cipher: String,
    #[serde(default)]
    pub checksum: String,
    #[serde(default)]
    pub checksum_start_k: usize,
    #[serde(default)]
    pub status: ProfileStatus,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct SkillDataTableSpec {
    #[serde(default)]
    pub file_glob: String,
    #[serde(default)]
    pub record_size: usize,
    #[serde(default)]
    pub cipher: String,
    #[serde(default)]
    pub checksum: String,
    #[serde(default)]
    pub checksum_start_k: usize,
    #[serde(default)]
    pub status: ProfileStatus,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct SlTableSpec {
    #[serde(default)]
    pub file: String,
    #[serde(default)]
    pub record_size: usize,
    #[serde(default)]
    pub cipher: String,
    #[serde(default)]
    pub checksum: String,
    #[serde(default)]
    pub status: ProfileStatus,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct BoneAniListTableSpec {
    #[serde(default)]
    pub file: String,
    #[serde(default)]
    pub skeleton_capacity: usize,
    #[serde(default)]
    pub status: ProfileStatus,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct AniTableSpec {
    #[serde(default)]
    pub file: String,
    #[serde(default)]
    pub slots: usize,
    #[serde(default)]
    pub status: ProfileStatus,
}

/// `[tables]` section grouping known static table schemas.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct TablesSpec {
    #[serde(default)]
    pub item_list: ItemListTableSpec,
    #[serde(default)]
    pub skill_data: SkillDataTableSpec,
    #[serde(default)]
    pub sl: SlTableSpec,
    #[serde(default)]
    pub bone_ani_list: BoneAniListTableSpec,
    #[serde(default)]
    pub ani_table: AniTableSpec,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct VersionNumSpec {
    #[serde(default)]
    pub version: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct MagicNumSpec {
    #[serde(default)]
    pub magic: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct VersionsListSpec {
    #[serde(default)]
    pub versions: Vec<u32>,
}

/// `[formats]` section describing observed asset format versions.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct FormatsSpec {
    #[serde(default)]
    pub jit: Vec<String>,
    #[serde(default)]
    pub msh: VersionNumSpec,
    #[serde(default)]
    pub ms3: MagicNumSpec,
    #[serde(default)]
    pub an2: VersionsListSpec,
    #[serde(default)]
    pub akm: AkmSpec,
}

/// `.akm` header prefix observed in a profile (first byte is the zone-tag
/// length, `3` for the `z01` header; it is not a format version).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct AkmSpec {
    #[serde(default)]
    pub zone_tag_len: u32,
}

/// `[features]` section describing format capabilities consumers can rely on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct FeaturesSpec {
    #[serde(default)]
    pub an2_scale_keys: bool,
    #[serde(default)]
    pub tga_footerless: bool,
}

/// Fully resolved client version profile (after `extends` inheritance merge).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct VersionProfile {
    pub id: String,
    pub display_name: String,
    #[serde(default)]
    pub extends: Option<String>,
    #[serde(default, rename = "abstract")]
    pub is_abstract: bool,
    #[serde(default)]
    pub status: ProfileStatus,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub detect: DetectSpec,
    #[serde(default)]
    pub table_container: TableContainerSpec,
    #[serde(default)]
    pub tables: TablesSpec,
    #[serde(default)]
    pub formats: FormatsSpec,
    #[serde(default)]
    pub features: FeaturesSpec,
}
