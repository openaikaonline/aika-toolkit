//! Pure-Rust positional ciphers and checksums for Aika Online `.bin` tables.
//!
//! Algorithm identifiers (`"bin_key_1"`, `"bin_key_2"`, `"bin_key_3"`, `"mod5"`,
//! `"mn"`, `"curse"`, `"sum32"`, `"none"`) are resolved from `VersionProfile` TOML fields.

use crate::table::TableError;
use serde::Serialize;

/// 102-byte positional additive key used by `ItemList`, `PI`, and `SetItem`.
pub const BIN_KEY_1: [u8; 102] = [
    0xBE, 0xC6, 0xC0, 0xCC, 0xC5, 0xDB, 0x20, 0xB8, 0xAE, 0xBD, 0xBA, 0xC6, 0xAE, 0x20, 0xC0, 0xCE,
    0xC4, 0xDA, 0xB5, 0xF9, 0x20, 0xB7, 0xE7, 0xC6, 0xBE, 0xC0, 0xD4, 0xB4, 0xCF, 0xB4, 0xD9, 0x2E,
    0x20, 0xB7, 0xEA, 0xB7, 0xE7, 0x20, 0xB6, 0xF6, 0xB6, 0xF3, 0x2E, 0x2E, 0x2E, 0x20, 0xC0, 0xB8,
    0x2E, 0x2E, 0x2E, 0x20, 0xC1, 0xA4, 0xB8, 0xBB, 0x20, 0xC1, 0xA4, 0xB8, 0xBB, 0x20, 0xB1, 0xCD,
    0xC2, 0xFA, 0xB4, 0xD9, 0x2E, 0x20, 0xB1, 0xD7, 0xB7, 0xA1, 0xB5, 0xB5, 0x20, 0xC7, 0xD8, 0xBE,
    0xDF, 0xC7, 0xCF, 0xB4, 0xCF, 0x20, 0xBE, 0xEE, 0xC2, 0xBF, 0x20, 0xBC, 0xF6, 0x20, 0xBE, 0xF8,
    0xC1, 0xD2, 0x2E, 0x2E, 0x2E, 0x20,
];

/// 107-byte positional additive key used by `SkillData` and most obfuscated UI tables.
pub const BIN_KEY_2: [u8; 107] = [
    0xC0, 0xCC, 0xB0, 0xC5, 0x20, 0xC0, 0xD0, 0xC1, 0xF6, 0x20, 0xB8, 0xB6, 0xBC, 0xBC, 0xBF, 0xE4,
    0x2E, 0x20, 0xC0, 0xD0, 0xC0, 0xB8, 0xB8, 0xE9, 0x20, 0xB3, 0xAA, 0xBB, 0xDB, 0xBB, 0xE7, 0xB6,
    0xF7, 0xB5, 0xCB, 0xB4, 0xCF, 0xB4, 0xD9, 0x2E, 0x20, 0xC1, 0xA6, 0xB9, 0xDF, 0x20, 0xC0, 0xFD,
    0xB4, 0xEB, 0x20, 0xC0, 0xD0, 0xC1, 0xF6, 0xB8, 0xBB, 0xB0, 0xED, 0x20, 0xC2, 0xF8, 0xC7, 0xD1,
    0x20, 0xBB, 0xE7, 0xB6, 0xF7, 0xB5, 0xEE, 0xB7, 0xCE, 0x20, 0xBB, 0xE7, 0xBC, 0xBC, 0xBF, 0xE4,
    0x2E, 0x20, 0xBE, 0xC6, 0xBC, 0xCC, 0xC1, 0xD2, 0x3F, 0x20, 0xC1, 0xC1, 0xC0, 0xBA, 0xBC, 0xBC,
    0xBB, 0xF3, 0xB8, 0xB8, 0xB5, 0xEC, 0xBD, 0xC3, 0xB4, 0xD9, 0x2E,
];

/// 75-byte key used by `Env/CData.bin`.
pub const BIN_KEY_3: [u8; 75] = [
    0xBF, 0xEC, 0xB8, 0xAE, 0xB8, 0xF0, 0xB5, 0xCE, 0x20, 0xB3, 0xEB, 0xB7, 0xC2, 0xC7, 0xD8, 0xBC,
    0xAD, 0x20, 0xC1, 0xC1, 0xC0, 0xBA, 0x20, 0xBB, 0xE7, 0xC8, 0xB8, 0xB8, 0xA6, 0x20, 0xB8, 0xB8,
    0xB5, 0xE9, 0xB0, 0xED, 0x20, 0xBA, 0xCE, 0xC0, 0xDA, 0xB5, 0xC7, 0xC0, 0xDA, 0xB0, 0xED, 0xBF,
    0xEB, 0x20, 0xB1, 0xD7, 0xB7, 0xB2, 0xB7, 0xC1, 0xB8, 0xE9, 0x20, 0xC3, 0xBD, 0xBC, 0xB6, 0x20,
    0xC7, 0xAE, 0xB8, 0xE9, 0x20, 0xBE, 0xC8, 0xB5, 0xC7, 0xBF, 0xEB,
];

/// Supported table obfuscation ciphers resolved by name from profile TOMLs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CipherKind {
    /// No table transformation.
    None,
    /// Table transformation identified by the first binary key variant.
    BinKey1,
    /// Table transformation identified by the second binary key variant.
    BinKey2,
    /// Table transformation identified by the third binary key variant.
    BinKey3,
    /// Table transformation identified by the mod-5 variant.
    Mod5,
    /// Table transformation identified by the MN variant.
    Mn,
    /// Table transformation identified by the Curse variant.
    Curse,
}

impl CipherKind {
    pub fn from_name(name: &str) -> Result<Self, TableError> {
        match name.trim().to_ascii_lowercase().as_str() {
            "" | "none" | "raw" => Ok(CipherKind::None),
            "bin_key_1" | "binkey1" => Ok(CipherKind::BinKey1),
            "bin_key_2" | "binkey2" => Ok(CipherKind::BinKey2),
            "bin_key_3" | "binkey3" => Ok(CipherKind::BinKey3),
            "mod5" | "sl" => Ok(CipherKind::Mod5),
            "mn" => Ok(CipherKind::Mn),
            "curse" => Ok(CipherKind::Curse),
            other => Err(TableError::UnknownAlgorithm {
                kind: "cipher",
                name: other.to_string(),
            }),
        }
    }
}

/// Supported table checksum algorithms resolved by name from profile TOMLs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ChecksumKind {
    /// No checksum.
    None,
    /// 32-bit additive checksum.
    Sum32,
}

impl ChecksumKind {
    pub fn from_name(name: &str) -> Result<Self, TableError> {
        match name.trim().to_ascii_lowercase().as_str() {
            "" | "none" => Ok(ChecksumKind::None),
            "sum32" => Ok(ChecksumKind::Sum32),
            other => Err(TableError::UnknownAlgorithm {
                kind: "checksum",
                name: other.to_string(),
            }),
        }
    }
}

/// Decrypts a table payload in memory using the specified [`CipherKind`].
pub fn decrypt_bytes(data: &[u8], cipher: CipherKind) -> Vec<u8> {
    transform_bytes(data, cipher, false)
}

/// Encrypts a plaintext table payload in memory using the specified [`CipherKind`].
pub fn encrypt_bytes(data: &[u8], cipher: CipherKind) -> Vec<u8> {
    transform_bytes(data, cipher, true)
}

fn transform_bytes(data: &[u8], cipher: CipherKind, encode: bool) -> Vec<u8> {
    match cipher {
        CipherKind::None => data.to_vec(),
        CipherKind::BinKey1 => additive_key_transform(data, &BIN_KEY_1, encode),
        CipherKind::BinKey2 => additive_key_transform(data, &BIN_KEY_2, encode),
        CipherKind::BinKey3 => {
            let klen = BIN_KEY_3.len();
            data.iter()
                .enumerate()
                .map(|(i, &b)| {
                    let delta = (i.wrapping_mul(BIN_KEY_3[i % klen] as usize)) as u8;
                    if encode {
                        b.wrapping_add(delta)
                    } else {
                        b.wrapping_sub(delta)
                    }
                })
                .collect()
        }
        CipherKind::Mod5 => data
            .iter()
            .enumerate()
            .map(|(i, &b)| {
                let delta = (i % 5) as u8;
                if encode {
                    b.wrapping_add(delta)
                } else {
                    b.wrapping_sub(delta)
                }
            })
            .collect(),
        CipherKind::Mn => data
            .iter()
            .enumerate()
            .map(|(i, &b)| {
                let delta = i as u8;
                if encode {
                    b.wrapping_add(delta)
                } else {
                    b.wrapping_sub(delta)
                }
            })
            .collect(),
        CipherKind::Curse => data.iter().map(|&b| !b).collect(),
    }
}

fn additive_key_transform(data: &[u8], key: &[u8], encode: bool) -> Vec<u8> {
    let klen = key.len();
    data.iter()
        .enumerate()
        .map(|(i, &b)| {
            let delta = (i as u8).wrapping_add(key[i % klen]);
            if encode {
                b.wrapping_add(delta)
            } else {
                b.wrapping_sub(delta)
            }
        })
        .collect()
}

/// Computes the 32-bit plaintext table checksum (`sum32`):
/// `sum_{j=0..count-1} sum_{k=start_k..rec_size-1} (j * k + plain[j * rec_size + k]) mod 2^32`.
pub fn compute_sum32(plain: &[u8], count: usize, record_size: usize, start_k: usize) -> u32 {
    let c = count as u64;
    let r = record_size as u64;
    let s = start_k as u64;
    let sum_j = c * c.saturating_sub(1) / 2;
    let sum_k = (r * r.saturating_sub(1) - s * s.saturating_sub(1)) / 2;
    let mut total: u64 = sum_j.wrapping_mul(sum_k);

    for j in 0..count {
        let base = j * record_size;
        let slice = &plain[base + start_k..base + record_size];
        let row_sum: u64 = slice.iter().map(|&b| b as u64).sum();
        total = total.wrapping_add(row_sum);
    }
    (total & 0xFFFF_FFFF) as u32
}

/// Result of unwrapping and verifying an obfuscated/checksummed `.bin` table container.
#[derive(Debug, Clone)]
pub struct DecryptedContainer {
    /// Unmodified source header bytes.
    pub header: Vec<u8>,
    /// Decoded table body bytes.
    pub plain_body: Vec<u8>,
    /// Number of complete records in the body.
    pub record_count: usize,
    /// Record size in bytes.
    pub record_size: usize,
    /// Checksum read from the source, when present.
    pub stored_checksum: Option<u32>,
    /// Checksum computed from the decoded body, when applicable.
    pub computed_checksum: Option<u32>,
    /// Whether re-encoding reproduced the source payload.
    pub roundtrip_ok: bool,
}

/// Whether a mismatching `sum32` trailer aborts parsing or is reported only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChecksumPolicy {
    /// Reject a table when its checksum does not match.
    #[default]
    Required,
    /// Allow a checksum mismatch and report it.
    Warn,
}

/// Everything needed to unwrap one table container.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TableContainerSpec {
    /// Length of the source header in bytes.
    pub header_len: usize,
    /// Record size in bytes.
    pub record_size: usize,
    /// Table transformation to use.
    pub cipher: CipherKind,
    /// Checksum scheme to use.
    pub checksum: ChecksumKind,
    /// Starting index used by the checksum.
    pub checksum_start_k: usize,
    /// Policy for a checksum mismatch.
    pub policy: ChecksumPolicy,
}

impl TableContainerSpec {
    #[must_use]
    pub const fn new(
        header_len: usize,
        record_size: usize,
        cipher: CipherKind,
        checksum: ChecksumKind,
        checksum_start_k: usize,
    ) -> Self {
        Self {
            header_len,
            record_size,
            cipher,
            checksum,
            checksum_start_k,
            policy: ChecksumPolicy::Required,
        }
    }

    #[must_use]
    pub const fn with_policy(mut self, policy: ChecksumPolicy) -> Self {
        self.policy = policy;
        self
    }
}

/// Unwraps a `.bin` table container: checks size alignment, decrypts, verifies checksum,
/// and validates byte-exact re-encryption round-trip.
pub fn unwrap_table_container(
    raw: &[u8],
    header_len: usize,
    record_size: usize,
    cipher: CipherKind,
    checksum: ChecksumKind,
    checksum_start_k: usize,
) -> Result<DecryptedContainer, TableError> {
    unwrap_table_container_with_policy(
        raw,
        TableContainerSpec::new(header_len, record_size, cipher, checksum, checksum_start_k),
    )
}

/// Like [`unwrap_table_container`] but a `Warn` policy keeps a mismatching trailer
/// (data quirk) while still reporting both checksums.
pub fn unwrap_table_container_with_policy(
    raw: &[u8],
    spec: TableContainerSpec,
) -> Result<DecryptedContainer, TableError> {
    let TableContainerSpec {
        header_len,
        record_size,
        cipher,
        checksum,
        checksum_start_k,
        policy,
    } = spec;
    if record_size == 0 {
        return Err(TableError::InvalidRecordSize(0));
    }
    let trailer_len = match checksum {
        ChecksumKind::None => 0usize,
        ChecksumKind::Sum32 => 4usize,
    };
    if raw.len() < header_len + trailer_len {
        return Err(TableError::Truncated {
            expected: header_len + trailer_len,
            actual: raw.len(),
        });
    }

    let header = raw[..header_len].to_vec();
    let body_end = raw.len() - trailer_len;
    let enc_body = &raw[header_len..body_end];

    if !enc_body.len().is_multiple_of(record_size) {
        return Err(TableError::SizeMismatch {
            body_len: enc_body.len(),
            record_size,
        });
    }
    let record_count = enc_body.len() / record_size;
    let plain_body = decrypt_bytes(enc_body, cipher);

    let (stored_checksum, computed_checksum) = match checksum {
        ChecksumKind::None => (None, None),
        ChecksumKind::Sum32 => {
            let stored = u32::from_le_bytes([
                raw[body_end],
                raw[body_end + 1],
                raw[body_end + 2],
                raw[body_end + 3],
            ]);
            let computed = compute_sum32(&plain_body, record_count, record_size, checksum_start_k);
            if stored != computed && policy == ChecksumPolicy::Required {
                return Err(TableError::ChecksumMismatch { stored, computed });
            }
            (Some(stored), Some(computed))
        }
    };

    // Verify lossless round-trip (encrypt(plain_body) == enc_body)
    let reencrypted = encrypt_bytes(&plain_body, cipher);
    let roundtrip_ok = reencrypted == enc_body;

    Ok(DecryptedContainer {
        header,
        plain_body,
        record_count,
        record_size,
        stored_checksum,
        computed_checksum,
        roundtrip_ok,
    })
}
