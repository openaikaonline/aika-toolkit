//! Binary asset header probing, magic-byte classification, Shannon entropy analysis,
//! and format decoders for Aika Online file formats.

pub mod an2;
pub mod bc7;
pub mod bon;
pub mod effects;
pub mod jit;
pub mod map;
pub mod ms3;
pub mod msh;
pub mod naming;
pub mod table;
pub mod ui;

use aika_profile::Confidence;
use std::fmt;
use std::path::Path;

/// Computes Shannon entropy in bits per byte (`0.0..=8.0`).
pub fn shannon_entropy(bytes: &[u8]) -> f64 {
    if bytes.is_empty() {
        return 0.0;
    }
    let mut counts = [0u64; 256];
    for &b in bytes {
        counts[b as usize] += 1;
    }
    let total = bytes.len() as f64;
    let mut entropy = 0.0;
    for &c in &counts {
        if c > 0 {
            let p = (c as f64) / total;
            entropy -= p * p.log2();
        }
    }
    entropy
}

/// High-level entropy interpretation used to spot compression or obfuscation.
pub fn classify_entropy(entropy: f64) -> &'static str {
    if entropy >= 7.85 {
        "very high (compressed/obfuscated or dense media)"
    } else if entropy >= 6.80 {
        "high (BCn texture / audio / dense positional cipher)"
    } else if entropy >= 4.00 {
        "medium (structured binary / floats / indices)"
    } else if entropy > 0.0 {
        "low (text / sparse table / zero-padded)"
    } else {
        "zero (empty or constant)"
    }
}

/// Compact magic signature tag used by `aika-inspect list --summary` and `info`.
pub fn magic_tag(head: &[u8]) -> String {
    if head.is_empty() {
        return "<empty>".to_string();
    }
    if head.len() >= 4 {
        let h4 = &head[..4];
        if h4.starts_with(b"JT") && h4.iter().all(|b| b.is_ascii_graphic() || *b == 0) {
            return format!("JIT({:?})", String::from_utf8_lossy(h4));
        }
        if head.len() >= 8
            && head[0..2].iter().all(|b| b.is_ascii_uppercase())
            && head[2..7].iter().all(|b| b.is_ascii_digit())
            && head[0..8].iter().all(|&b| b == 0 || b.is_ascii_graphic())
        {
            let tag = head[0..8].split(|&b| b == 0).next().unwrap_or(&head[0..2]);
            return format!("REG_HDR({:?})", String::from_utf8_lossy(tag));
        }
        if h4 == b"DDS " {
            return "DDS".to_string();
        }
        if h4 == b"RIFF" {
            if head.len() >= 12 {
                return format!("RIFF/{}", String::from_utf8_lossy(&head[8..12]));
            }
            return "RIFF".to_string();
        }
        if &h4[..3] == b"ID3" {
            return "ID3(MP3)".to_string();
        }
        if h4 == [0xFF, 0xFF, 0xFF, 0xFF] {
            return "i32:-1(FFFFFFFF)".to_string();
        }
        if h4 == [0xFE, 0xFF, 0xFF, 0xFF] {
            return "i32:-2(FEFFFFFF)".to_string();
        }
        if h4[0] == 0xFF && (h4[1] & 0xE0) == 0xE0 && (h4[1] & 0x06) != 0 {
            return "MPEG(MP3)".to_string();
        }
        if h4 == b"OggS" {
            return "OggS".to_string();
        }
        if h4 == b"\x89PNG" {
            return "PNG".to_string();
        }
        if h4 == [0x01, 0x01, 0xFF, 0xFF] {
            return "DX9_PS_1_1".to_string();
        }
        if h4 == [0x01, 0x01, 0xFE, 0xFF] {
            return "DX9_VS_1_1".to_string();
        }
        if head[0] <= 4 && (head[1..3] == *b"z0" || head[1..3] == *b"Z0") {
            return format!(
                "AKM(zone_tag_len={},zone={})",
                head[0],
                String::from_utf8_lossy(&head[1..4])
            );
        }
        let u32_le = u32::from_le_bytes([h4[0], h4[1], h4[2], h4[3]]);
        if u32_le == 2222 {
            return "MS3(2222/0x08AE)".to_string();
        }
        if u32_le == 7777 {
            return "NVI(7777/0x1E61)".to_string();
        }
        if u32_le <= 4 {
            return format!("u32:{u32_le}");
        }
    }
    if head.starts_with(b"BM") {
        return "BMP".to_string();
    }
    if head.starts_with(b"MZ") {
        return "PE(MZ)".to_string();
    }
    let check_len = head.len().min(16);
    if head[..check_len]
        .iter()
        .all(|&b| matches!(b, b'\t' | b'\n' | b'\r' | 0x20..=0x7E))
    {
        return "ASCII_TEXT".to_string();
    }
    let hex_len = head.len().min(4);
    let hex: Vec<String> = head[..hex_len].iter().map(|b| format!("{b:02x}")).collect();
    format!("HEX:{}", hex.join(""))
}

/// Detailed format summary returned by [`probe_asset`].
#[derive(Debug, Clone)]
pub struct AssetProbe {
    /// Detected asset kind.
    pub kind: String,
    /// Confidence of the detection.
    pub confidence: Confidence,
    /// Summary of the observed magic bytes.
    pub magic_summary: String,
    /// Additional probe details.
    pub details: Vec<(String, String)>,
}

impl fmt::Display for AssetProbe {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "Format:     {} {}", self.kind, self.confidence)?;
        writeln!(f, "Magic:      {}", self.magic_summary)?;
        for (k, v) in &self.details {
            writeln!(f, "  {k:<18} {v}")?;
        }
        Ok(())
    }
}

/// Probes a file header (`head`, typically >= 128 bytes) and total `file_size`.
pub fn probe_asset(path: &Path, head: &[u8], file_size: u64) -> AssetProbe {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let magic_summary = magic_tag(head);

    match ext.as_str() {
        "jit" => probe_jit(head, file_size, magic_summary),
        "msh" => probe_msh(head, file_size, magic_summary),
        "ms3" => probe_ms3(head, file_size, magic_summary),
        "an2" => probe_an2(head, file_size, magic_summary),
        "bon" => probe_bon(head, file_size, magic_summary),
        "akm" => probe_akm(head, file_size, magic_summary),
        "hgt" => probe_hgt(head, file_size, magic_summary),
        "att" | "clr" => probe_grid_u16(&ext, file_size, magic_summary),
        "nvi" => probe_nvi(head, file_size, magic_summary),
        "bin" => probe_bin(path, head, file_size, magic_summary),
        _ => AssetProbe {
            kind: if ext.is_empty() {
                "File without extension".to_string()
            } else {
                format!("Extension .{ext}")
            },
            confidence: Confidence::Unknown,
            magic_summary,
            details: Vec::new(),
        },
    }
}

fn read_u16(buf: &[u8], off: usize) -> Option<u16> {
    let s = buf.get(off..off + 2)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

fn read_u32(buf: &[u8], off: usize) -> Option<u32> {
    let s = buf.get(off..off + 4)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn read_i32(buf: &[u8], off: usize) -> Option<i32> {
    let s = buf.get(off..off + 4)?;
    Some(i32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn probe_jit(head: &[u8], file_size: u64, magic_summary: String) -> AssetProbe {
    let mut details = Vec::new();
    if head.len() >= 4 {
        let tag = &head[..4];
        match tag {
            b"JT31" | b"JT41" | b"JT33" | b"JT35" | b"JT45" => {
                let codec = match tag[3] {
                    b'1' => "BC1 (DXT1, 8 B/block)",
                    b'3' => "BC2 (DXT3, 16 B/block)",
                    b'5' => "BC3 (DXT5, 16 B/block)",
                    _ => "Unknown",
                };
                details.push(("Codec".into(), codec.into()));
                if let (Some(w), Some(h)) = (read_u32(head, 4), read_u32(head, 8)) {
                    let block_bytes: u64 = if tag[3] == b'1' { 8 } else { 16 };
                    let bw = ((w as u64).saturating_add(3) / 4).max(1);
                    let bh = ((h as u64).saturating_add(3) / 4).max(1);
                    let mip0 = bw * bh * block_bytes;
                    let payload = file_size.saturating_sub(12);
                    details.push(("Dimensions".into(), format!("{w} x {h}")));
                    details.push((
                        "Payload".into(),
                        format!("{payload} B (expected mip0 = {mip0} B)"),
                    ));
                }
                return AssetProbe {
                    kind: "JoyImpact Texture (.jit BCn)".into(),
                    confidence: Confidence::Confirmed,
                    magic_summary,
                    details,
                };
            }
            b"JT20" => {
                details.push((
                    "Variant".into(),
                    "JT20 (4B magic + TGA stream without 18B footer)".into(),
                ));
                if head.len() >= 22 {
                    let img_type = head[4 + 2];
                    let w = read_u16(head, 4 + 12).unwrap_or(0);
                    let h = read_u16(head, 4 + 14).unwrap_or(0);
                    let bpp = head[4 + 16];
                    details.push((
                        "TGA Header".into(),
                        format!("type={img_type}, {w} x {h}, {bpp} bpp"),
                    ));
                }
                return AssetProbe {
                    kind: "JoyImpact Texture (.jit TGA/JT20)".into(),
                    confidence: Confidence::Confirmed,
                    magic_summary,
                    details,
                };
            }
            b"JT30" => {
                if let (Some(w), Some(h), Some(dxgi)) =
                    (read_u32(head, 4), read_u32(head, 8), read_u32(head, 12))
                {
                    details.push((
                        "DX10 Header".into(),
                        format!("{w} x {h}, DXGI_FORMAT={dxgi}"),
                    ));
                }
                return AssetProbe {
                    kind: "JoyImpact Texture (.jit DX10/JT30)".into(),
                    confidence: Confidence::Confirmed,
                    magic_summary,
                    details,
                };
            }
            _ => {
                details.push(("Variant".into(), "Unrecognized .jit header".into()));
            }
        }
    }
    AssetProbe {
        kind: "JoyImpact Texture (.jit unknown variant)".into(),
        confidence: Confidence::Unknown,
        magic_summary,
        details,
    }
}

fn probe_msh(head: &[u8], file_size: u64, magic_summary: String) -> AssetProbe {
    let mut details = Vec::new();
    if head.len() >= 36 {
        let ver = read_u32(head, 0).unwrap_or(0);
        let reserved = read_u32(head, 4).unwrap_or(0);
        let skeleton_slot = read_u32(head, 8).unwrap_or(0);
        let fvf = read_u32(head, 12).unwrap_or(0);
        let stride = read_u32(head, 16).unwrap_or(0);
        let max_infl = read_u32(head, 20).unwrap_or(0);
        let bones = read_u32(head, 24).unwrap_or(0);
        let verts = read_u32(head, 28).unwrap_or(0);
        let indices = read_u32(head, 32).unwrap_or(0);

        let expected = 36u64
            + (bones as u64) * 68
            + (verts as u64) * (stride as u64)
            + (indices as u64) * 2
            + 2;

        details.push((
            "Version / Reserved".into(),
            format!("version={ver}, reserved_0x04=0x{reserved:08X}, skeleton_slot={skeleton_slot}"),
        ));
        details.push((
            "FVF / Stride".into(),
            format!("0x{fvf:04X}, stride={stride} B, max_influences={max_infl}"),
        ));
        details.push((
            "Geometry".into(),
            format!(
                "bones={bones}, verts={verts}, indices={indices} ({} tris)",
                indices / 3
            ),
        ));
        details.push((
            "Size check".into(),
            format!(
                "actual={file_size} B vs expected={expected} B ({})",
                if file_size == expected {
                    "EXACT"
                } else {
                    "MISMATCH"
                }
            ),
        ));

        let conf = if ver == 2 && file_size == expected {
            Confidence::Confirmed
        } else {
            Confidence::Hypothesis("msh-spec")
        };
        return AssetProbe {
            kind: "JoyImpact Skinned Mesh (.msh)".into(),
            confidence: conf,
            magic_summary,
            details,
        };
    }
    AssetProbe {
        kind: "JoyImpact Skinned Mesh (.msh truncated)".into(),
        confidence: Confidence::Unknown,
        magic_summary,
        details,
    }
}

fn probe_ms3(head: &[u8], _file_size: u64, magic_summary: String) -> AssetProbe {
    let mut details = Vec::new();
    let magic = read_u32(head, 0).unwrap_or(0);
    details.push(("Magic u32".into(), format!("{magic} (0x{magic:04X})")));
    if head.len() >= 16 {
        let f1 = read_u32(head, 4).unwrap_or(0);
        let f2 = read_u32(head, 8).unwrap_or(0);
        let f3 = read_u32(head, 12).unwrap_or(0);
        details.push(("Header u32[1..3]".into(), format!("({f1}, {f2}, 0x{f3:X})")));
    }
    AssetProbe {
        kind: "JoyImpact Static/Scene Mesh (.MS3)".into(),
        confidence: if magic == 2222 {
            Confidence::Hypothesis("ms3-spec")
        } else {
            Confidence::Unknown
        },
        magic_summary,
        details,
    }
}

fn probe_an2(head: &[u8], file_size: u64, magic_summary: String) -> AssetProbe {
    let mut details = Vec::new();
    if head.len() >= 16 {
        let ver = read_u32(head, 0).unwrap_or(0);
        let total_nodes = read_u32(head, 4).unwrap_or(0);
        let frames = read_u32(head, 8).unwrap_or(0);
        let bones = read_u32(head, 12).unwrap_or(0);
        let key_size: u64 = match ver {
            2 => 28,
            3 => 40,
            _ => 0,
        };
        let expected = 76u64 + (frames as u64) * (bones as u64) * key_size;
        details.push((
            "Header".into(),
            format!("ver={ver}, total_nodes={total_nodes}, frames={frames}, bones={bones}"),
        ));
        if key_size > 0 {
            details.push((
                "Keyframe".into(),
                format!(
                    "{key_size} B/key | actual={file_size} B vs expected={expected} B ({})",
                    if file_size == expected {
                        "EXACT"
                    } else {
                        "MISMATCH"
                    }
                ),
            ));
        }
        let conf = if (ver == 2 || ver == 3) && file_size == expected {
            Confidence::Confirmed
        } else {
            Confidence::Unknown
        };
        return AssetProbe {
            kind: "JoyImpact Skeletal Animation (.an2)".into(),
            confidence: conf,
            magic_summary,
            details,
        };
    }
    AssetProbe {
        kind: "JoyImpact Skeletal Animation (.an2)".into(),
        confidence: Confidence::Unknown,
        magic_summary,
        details,
    }
}

fn probe_bon(head: &[u8], file_size: u64, magic_summary: String) -> AssetProbe {
    let mut details = Vec::new();
    let exact = file_size.is_multiple_of(8) && file_size > 0;
    details.push((
        "Bone count".into(),
        format!("{} (8 B per parent_id/bone_id pair)", file_size / 8),
    ));
    if head.len() >= 8 {
        let p0 = read_i32(head, 0).unwrap_or(0);
        let b0 = read_i32(head, 4).unwrap_or(0);
        details.push(("Bone[0]".into(), format!("parent={p0}, bone_id={b0}")));
    }
    AssetProbe {
        kind: "JoyImpact Skeleton Hierarchy (.bon)".into(),
        confidence: if exact {
            Confidence::Confirmed
        } else {
            Confidence::Unknown
        },
        magic_summary,
        details,
    }
}

fn probe_akm(head: &[u8], file_size: u64, magic_summary: String) -> AssetProbe {
    let mut details = Vec::new();
    if head.len() >= 6 {
        let zone_tag_len = head[0];
        let zone = String::from_utf8_lossy(&head[1..4]);
        let sx = head[4];
        let sy = head[5];
        details.push((
            "Sector".into(),
            format!("zone_tag_len={zone_tag_len}, zone={zone}, coords=({sx}, {sy})"),
        ));
        details.push((
            "Size".into(),
            format!(
                "{file_size} B ({})",
                if file_size == 197_208 {
                    "standard 197,208 B"
                } else {
                    "non-standard"
                }
            ),
        ));
    }
    AssetProbe {
        kind: "Aika Map Sector (.akm)".into(),
        confidence: if file_size == 197_208 {
            Confidence::Confirmed
        } else {
            Confidence::Hypothesis("akm-spec")
        },
        magic_summary,
        details,
    }
}

fn probe_hgt(head: &[u8], file_size: u64, magic_summary: String) -> AssetProbe {
    let mut details = Vec::new();
    let conf = match file_size {
        131_072 => {
            details.push(("Grid".into(), "Sector 256 x 256 x u16 (131,072 B)".into()));
            Confidence::Confirmed
        }
        33_554_436 => {
            let hdr = read_u32(head, 0).unwrap_or(0);
            details.push((
                "Grid".into(),
                format!("World 4096 x 4096 x u16 + 4B header ({hdr})"),
            ));
            Confidence::Confirmed
        }
        _ => {
            details.push((
                "Size".into(),
                format!("{file_size} B (non-standard layout)"),
            ));
            Confidence::Unknown
        }
    };
    AssetProbe {
        kind: "Terrain Heightmap (.hgt)".into(),
        confidence: conf,
        magic_summary,
        details,
    }
}

fn probe_grid_u16(ext: &str, file_size: u64, magic_summary: String) -> AssetProbe {
    let mut details = Vec::new();
    let conf = if file_size == 131_072 {
        details.push(("Grid".into(), "Sector 256 x 256 x u16 (131,072 B)".into()));
        Confidence::Confirmed
    } else {
        details.push(("Size".into(), format!("{file_size} B")));
        Confidence::Unknown
    };
    AssetProbe {
        kind: format!("Terrain Sector Grid (.{ext})"),
        confidence: conf,
        magic_summary,
        details,
    }
}

fn probe_nvi(head: &[u8], _file_size: u64, magic_summary: String) -> AssetProbe {
    let mut details = Vec::new();
    let magic = read_u32(head, 0).unwrap_or(0);
    let groups = read_u32(head, 4).unwrap_or(0);
    details.push((
        "Header".into(),
        format!("magic={magic} (0x{magic:04X}), outer_groups={groups}"),
    ));
    AssetProbe {
        kind: "Global Navigation Mesh (.nvi)".into(),
        confidence: if magic == 7777 {
            Confidence::Confirmed
        } else {
            Confidence::Unknown
        },
        magic_summary,
        details,
    }
}

fn probe_bin(path: &Path, head: &[u8], file_size: u64, magic_summary: String) -> AssetProbe {
    let mut details = Vec::new();
    if head.len() >= 4 {
        if head[..4] == [0x01, 0x01, 0xFF, 0xFF] {
            details.push((
                "Shader".into(),
                "Direct3D 9 Pixel Shader 1.1 (ps_1_1)".into(),
            ));
            return AssetProbe {
                kind: "Compiled D3D9 Pixel Shader (.bin)".into(),
                confidence: Confidence::Confirmed,
                magic_summary,
                details,
            };
        }
        if head[..4] == [0x01, 0x01, 0xFE, 0xFF] {
            details.push((
                "Shader".into(),
                "Direct3D 9 Vertex Shader 1.1 (vs_1_1)".into(),
            ));
            return AssetProbe {
                kind: "Compiled D3D9 Vertex Shader (.bin)".into(),
                confidence: Confidence::Confirmed,
                magic_summary,
                details,
            };
        }
        if &head[..3] == b"ID3"
            || (head[0] == 0xFF && (head[1] & 0xE0) == 0xE0 && (head[1] & 0x06) != 0)
            || &head[..4] == b"RIFF"
            || &head[..4] == b"OggS"
        {
            details.push((
                "Media".into(),
                "Standard audio stream (MP3/WAV/OGG) with .bin extension".into(),
            ));
            return AssetProbe {
                kind: "Audio Stream (.bin)".into(),
                confidence: Confidence::Confirmed,
                magic_summary,
                details,
            };
        }
        if head.len() >= 12
            && head[0..2].iter().all(|b| b.is_ascii_uppercase())
            && head[2..7].iter().all(|b| b.is_ascii_digit())
        {
            let hdr_txt = String::from_utf8_lossy(&head[..12]).replace('\0', "\\0");
            details.push(("Regional Header (12 B)".into(), hdr_txt));
            details.push((
                "Payload + Checksum".into(),
                format!("{} B", file_size.saturating_sub(12)),
            ));
            return AssetProbe {
                kind: "Obfuscated Binary Table with 12B Regional Header (.bin)".into(),
                confidence: Confidence::Confirmed,
                magic_summary,
                details,
            };
        }
    }
    let fname = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    details.push(("File".into(), format!("{fname} ({file_size} B)")));
    AssetProbe {
        kind: "Binary Data Table (.bin)".into(),
        confidence: Confidence::Hypothesis("table-catalog"),
        magic_summary,
        details,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn entropy_bounds() {
        assert_eq!(shannon_entropy(&[]), 0.0);
        assert_eq!(shannon_entropy(&[0xAA; 64]), 0.0);
        let full: Vec<u8> = (0..=255).collect();
        let h = shannon_entropy(&full);
        assert!((h - 8.0).abs() < 1e-9);
    }

    #[test]
    fn probes_jit_and_bon_headers() {
        let mut hdr = Vec::from(*b"JT35");
        hdr.extend_from_slice(&1024u32.to_le_bytes());
        hdr.extend_from_slice(&512u32.to_le_bytes());
        let p = probe_asset(&PathBuf::from("sample.jit"), &hdr, 12 + 524_288);
        assert_eq!(p.confidence, Confidence::Confirmed);
        assert!(p.kind.contains("BCn"));

        let bon = [0xFF, 0xFF, 0xFF, 0xFF, 0x00, 0x00, 0x00, 0x00];
        assert_eq!(magic_tag(&bon), "i32:-1(FFFFFFFF)");
        let pb = probe_asset(&PathBuf::from("sample.bon"), &bon, 8);
        assert_eq!(pb.confidence, Confidence::Confirmed);
    }
}
