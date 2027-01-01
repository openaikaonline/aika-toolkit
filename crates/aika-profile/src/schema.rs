//! Data model for `profiles/*.toml` definitions.

use serde::{Deserialize, Serialize};
use std::fmt;

/// Confidence status of a profile or table specification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ProfileStatus {
    /// The specification has been verified against supporting evidence.
    Confirmed,
    /// The specification is provisional and requires further verification.
    #[default]
    Hypothesis,
    /// The specification's status has not been determined.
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
    /// Minimum score needed for this profile to qualify.
    #[serde(default)]
    pub min_score: u32,
    /// Weighted rules used to detect this profile.
    #[serde(default)]
    pub signature: Vec<SignatureRule>,
}

/// Supported signature kinds in `[[detect.signature]]`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SignatureRule {
    /// Award the weight when the given file exists.
    FileExists {
        /// File path relative to the client root.
        path: String,
        /// Score awarded when the rule matches.
        weight: u32,
    },
    /// Award the weight when the given directory exists.
    DirExists {
        /// Directory path relative to the client root.
        path: String,
        /// Score awarded when the rule matches.
        weight: u32,
    },
    /// Match a file whose size equals the specified byte count.
    FileSize {
        /// File path relative to the client root.
        path: String,
        /// Required file size in bytes.
        equals: u64,
        /// Score awarded when the rule matches.
        weight: u32,
    },
    /// Match a file whose size is a multiple of a specified byte count.
    FileSizeMultipleOf {
        /// File path relative to the client root.
        path: String,
        /// Required divisor of the file size in bytes.
        multiple: u64,
        /// Score awarded when the rule matches.
        weight: u32,
    },
    /// Match a hexadecimal byte sequence at a file offset.
    MagicAt {
        /// File path relative to the client root.
        path: String,
        /// Byte offset of the expected sequence.
        #[serde(default)]
        offset: u64,
        /// Expected sequence encoded as hexadecimal text.
        hex: String,
        /// Score awarded when the rule matches.
        weight: u32,
    },
    /// Match an ASCII tag at an offset in a table selected by a pattern.
    TableHeaderTag {
        /// Pattern used to select a table file.
        glob: String,
        /// Byte offset of the expected tag.
        #[serde(default)]
        offset: u64,
        /// Expected ASCII tag.
        ascii: String,
        /// Score awarded when the rule matches.
        weight: u32,
    },
    /// Match a value in an INI section against the configured pattern.
    IniKey {
        /// INI file path relative to the client root.
        path: String,
        /// INI section name.
        section: String,
        /// Key within the section.
        key: String,
        /// Pattern used to test the key's value.
        regex: String,
        /// Score awarded when the rule matches.
        weight: u32,
    },
    /// Match the number of files selected by a pattern against optional bounds.
    FileCount {
        /// Pattern used to select files.
        glob: String,
        /// Inclusive lower bound on the number of matching files, if set.
        #[serde(default)]
        min: Option<usize>,
        /// Inclusive upper bound on the number of matching files, if set.
        #[serde(default)]
        max: Option<usize>,
        /// Score awarded when the rule matches.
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
    /// Length of the table container header in bytes.
    #[serde(default)]
    pub header_len: usize,
    /// Expected table container header tag.
    #[serde(default)]
    pub header_tag: String,
    /// Name of the checksum scheme specified by the profile.
    #[serde(default)]
    pub checksum: String,
    /// Name of the table transformation specified by the profile.
    #[serde(default)]
    pub cipher: String,
    /// Suffix used to locate table files.
    #[serde(default)]
    pub filename_suffix: String,
    /// Preferred encoding for table strings.
    #[serde(default = "default_string_encoding")]
    pub string_encoding: String,
    /// Optional fallback encoding for table strings.
    #[serde(default)]
    pub string_encoding_fallback: Option<String>,
}

/// Profile settings for the item list table.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct ItemListTableSpec {
    /// Pattern used to locate the table file.
    #[serde(default)]
    pub file_glob: String,
    /// Size of a table record in bytes.
    #[serde(default)]
    pub record_size: usize,
    /// Name of the table transformation specified by the profile.
    #[serde(default)]
    pub cipher: String,
    /// Name of the checksum scheme specified by the profile.
    #[serde(default)]
    pub checksum: String,
    /// Starting index used by the table checksum.
    #[serde(default)]
    pub checksum_start_k: usize,
    /// Confidence status of this profile or specification.
    #[serde(default)]
    pub status: ProfileStatus,
}

/// Profile settings for the skill data table.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct SkillDataTableSpec {
    /// Pattern used to locate the table file.
    #[serde(default)]
    pub file_glob: String,
    /// Size of a table record in bytes.
    #[serde(default)]
    pub record_size: usize,
    /// Name of the table transformation specified by the profile.
    #[serde(default)]
    pub cipher: String,
    /// Name of the checksum scheme specified by the profile.
    #[serde(default)]
    pub checksum: String,
    /// Starting index used by the table checksum.
    #[serde(default)]
    pub checksum_start_k: usize,
    /// Confidence status of this profile or specification.
    #[serde(default)]
    pub status: ProfileStatus,
}

/// Profile settings for the server list table.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct SlTableSpec {
    /// Table file path relative to the client.
    #[serde(default)]
    pub file: String,
    /// Size of a table record in bytes.
    #[serde(default)]
    pub record_size: usize,
    /// Name of the table transformation specified by the profile.
    #[serde(default)]
    pub cipher: String,
    /// Name of the checksum scheme specified by the profile.
    #[serde(default)]
    pub checksum: String,
    /// Confidence status of this profile or specification.
    #[serde(default)]
    pub status: ProfileStatus,
}

/// Profile settings for the bone animation list.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct BoneAniListTableSpec {
    /// Table file path relative to the client.
    #[serde(default)]
    pub file: String,
    /// Number of skeleton slots in the table.
    #[serde(default)]
    pub skeleton_capacity: usize,
    /// Confidence status of this profile or specification.
    #[serde(default)]
    pub status: ProfileStatus,
}

/// Profile settings for the animation table.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct AniTableSpec {
    /// Table file path relative to the client.
    #[serde(default)]
    pub file: String,
    /// Number of animation table slots.
    #[serde(default)]
    pub slots: usize,
    /// Confidence status of this profile or specification.
    #[serde(default)]
    pub status: ProfileStatus,
}

/// `[tables]` section grouping known static table schemas.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct TablesSpec {
    /// Item list table specification.
    #[serde(default)]
    pub item_list: ItemListTableSpec,
    /// Skill data table specification.
    #[serde(default)]
    pub skill_data: SkillDataTableSpec,
    /// SL table specification.
    #[serde(default)]
    pub sl: SlTableSpec,
    /// Bone animation list specification.
    #[serde(default)]
    pub bone_ani_list: BoneAniListTableSpec,
    /// Animation table specification.
    #[serde(default)]
    pub ani_table: AniTableSpec,
}

/// Profile setting containing a format version.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct VersionNumSpec {
    /// Format version number.
    #[serde(default)]
    pub version: u32,
}

/// Profile setting containing a format magic value.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct MagicNumSpec {
    /// Format magic number.
    #[serde(default)]
    pub magic: u32,
}

/// Profile setting containing supported format versions.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct VersionsListSpec {
    /// Format versions described by this profile.
    #[serde(default)]
    pub versions: Vec<u32>,
}

/// `[formats]` section describing observed asset format versions.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct FormatsSpec {
    /// Texture format variants described by this profile.
    #[serde(default)]
    pub jit: Vec<String>,
    /// Skinned mesh format specification.
    #[serde(default)]
    pub msh: VersionNumSpec,
    /// Static mesh format specification.
    #[serde(default)]
    pub ms3: MagicNumSpec,
    /// Animation format specification.
    #[serde(default)]
    pub an2: VersionsListSpec,
    /// Terrain map header specification.
    #[serde(default)]
    pub akm: AkmSpec,
}

/// `.akm` header prefix observed in a profile (first byte is the zone-tag
/// length, `3` for the `z01` header; it is not a format version).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct AkmSpec {
    /// Length of the zone tag in the AKM header.
    #[serde(default)]
    pub zone_tag_len: u32,
}

/// `[features]` section describing format capabilities consumers can rely on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct FeaturesSpec {
    /// Whether AN2 scale keys are supported.
    #[serde(default)]
    pub an2_scale_keys: bool,
    /// Whether footerless TGA textures are supported.
    #[serde(default)]
    pub tga_footerless: bool,
}

/// Fully resolved client version profile (after `extends` inheritance merge).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct VersionProfile {
    /// Profile identifier.
    pub id: String,
    /// Human-readable profile name.
    pub display_name: String,
    /// Optional parent profile identifier.
    #[serde(default)]
    pub extends: Option<String>,
    /// Whether this profile is an inheritance base rather than a detection candidate.
    #[serde(default, rename = "abstract")]
    pub is_abstract: bool,
    /// Confidence status of this profile or specification.
    #[serde(default)]
    pub status: ProfileStatus,
    /// Notes associated with the profile.
    #[serde(default)]
    pub notes: String,
    /// Weighted profile detection rules.
    #[serde(default)]
    pub detect: DetectSpec,
    /// Table container specification.
    #[serde(default)]
    pub table_container: TableContainerSpec,
    /// Table-specific specifications.
    #[serde(default)]
    pub tables: TablesSpec,
    /// Asset format specifications.
    #[serde(default)]
    pub formats: FormatsSpec,
    /// Supported format capabilities.
    #[serde(default)]
    pub features: FeaturesSpec,
}
