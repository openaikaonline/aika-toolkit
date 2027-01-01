//! Clean-room parsers for Aika Online UI assets (`UI/*.bin`, `UI/*.dat`).
//!
//! Covers:
//! - `UI/UITextureList.bin` (`260`-byte `MAX_PATH` texture list)
//! - `UI/strdef*.bin` (`128`-byte CP1252 string table)
//! - `UI/CharInfo*.dat` & `UI/Story.dat` (`RRGGBB text` CP1252 colored lines)
//! - `UI/YPoint.dat` & `UI/YPointL.dat` (world map waypoint graph)
//! - `UI/LoginScene*.bin`, `UI/SelCharScene*.bin`, `UI/FieldScene*.bin` (tagged UI widget layouts)

use crate::table::{decode_cp1252_cstr, decode_cstr_with_profile};
use serde::Serialize;
use std::collections::BTreeMap;
use thiserror::Error;

pub const UI_TEXTURE_RECORD_SIZE: usize = 260;
pub const STRDEF_RECORD_SIZE: usize = 128;
pub const TEXTURE_SET_FRAME_SIZE: usize = 28;
/// Confirmed icon tile size in `UI/ItemIconsNN.jit` (`1024x1024` atlases with 16 px right/bottom margin).
pub const ITEM_ICON_SIZE: u32 = 42;
pub const ITEM_ICONS_PER_ROW: u32 = 24;
pub const ITEM_ICONS_PER_ATLAS: u32 = ITEM_ICONS_PER_ROW * ITEM_ICONS_PER_ROW; // 576

/// Errors encountered while parsing UI data.
#[derive(Debug, Error)]
pub enum UiError {
    /// Error message: `invalid size for {table}: {actual} bytes is not a multiple of {record_size}`.
    #[error("invalid size for {table}: {actual} bytes is not a multiple of {record_size}")]
    InvalidMultiple {
        /// Name of the affected table.
        table: &'static str,
        /// Actual value encountered.
        actual: usize,
        /// Required record size in bytes.
        record_size: usize,
    },
    /// Error message: `unexpected EOF at offset 0x{offset:X} in {table} (len {len})`.
    #[error("unexpected EOF at offset 0x{offset:X} in {table} (len {len})")]
    UnexpectedEof {
        /// Name of the affected table.
        table: &'static str,
        /// Byte offset associated with the error.
        offset: usize,
        /// Length of the input in bytes.
        len: usize,
    },
}

/// One entry in the UI texture list.
#[derive(Debug, Clone, Serialize)]
pub struct UiTextureEntry {
    /// Identifier stored in or derived from the source table.
    pub id: usize,
    /// Texture path from the UI texture list.
    pub path: String,
}

/// One frame in a UI texture set.
#[derive(Debug, Clone, Serialize)]
pub struct TextureSetFrame {
    /// Index of the texture used by the frame.
    pub texture_index: i32,
    /// Stored X coordinate.
    pub x: i32,
    /// Stored Y coordinate.
    pub y: i32,
    /// Stored width.
    pub width: i32,
    /// Stored height.
    pub height: i32,
    /// Stored horizontal frame offset.
    pub offset_x: i32,
    /// Stored vertical frame offset.
    pub offset_y: i32,
}

/// A UI texture set and its frames.
#[derive(Debug, Clone, Serialize)]
pub struct TextureSet {
    /// Identifier stored in or derived from the source table.
    pub id: i32,
    /// Frames belonging to this texture set.
    pub frames: Vec<TextureSetFrame>,
}

/// One decoded UI string-table entry.
#[derive(Debug, Clone, Serialize)]
pub struct StrDefEntry {
    /// Identifier stored in or derived from the source table.
    pub id: usize,
    /// Decoded text.
    pub text: String,
}

/// One decoded colored text line.
#[derive(Debug, Clone, Serialize)]
pub struct ColoredTextLine {
    /// Text color as a hexadecimal RGB string.
    pub color_hex: String,
    /// Decoded text.
    pub text: String,
}

/// One world-map waypoint.
#[derive(Debug, Clone, Serialize)]
pub struct YPointNode {
    /// Identifier stored in or derived from the source table.
    pub id: i32,
    /// Stored X coordinate.
    pub x: i32,
    /// Stored Y coordinate.
    pub y: i32,
}

/// One link between world-map waypoints.
#[derive(Debug, Clone, Serialize)]
pub struct YPointLink {
    /// Identifier of the waypoint link.
    pub link_id: i32,
    /// Identifier of the source waypoint.
    pub from_id: i32,
    /// Identifier of the destination waypoint.
    pub to_id: i32,
}

/// A widget header extracted from a UI scene.
#[derive(Debug, Clone, Serialize)]
pub struct UiWidgetRecord {
    /// Byte offset of the widget record in the source file.
    pub offset: usize,
    /// Stored widget type.
    pub widget_type: i32,
    /// Identifier stored in or derived from the source table.
    pub id: i32,
    /// Identifier of the parent widget.
    pub parent_id: i32,
    /// Identifier of the widget texture.
    pub texture_id: i32,
    /// Stored X coordinate.
    pub x: i32,
    /// Stored Y coordinate.
    pub y: i32,
    /// Stored width.
    pub width: i32,
    /// Stored height.
    pub height: i32,
    /// Packed widget color.
    pub color: u32,
    /// Optional string-table identifier associated with the widget.
    pub string_id: Option<i32>,
    /// Optional text stored inline in the widget.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inline_text: Option<String>,
}

/// Maps an `ItemList` `icon_id` to `(atlas_1based, col, row, px_x, px_y)` in `ItemIconsNN.jit`.
pub fn map_item_icon_id(icon_id: u32) -> Option<(u32, u32, u32, u32, u32)> {
    if icon_id == 0 {
        return None;
    }
    let atlas = (icon_id / ITEM_ICONS_PER_ATLAS) + 1;
    let slot = icon_id % ITEM_ICONS_PER_ATLAS;
    let row = slot / ITEM_ICONS_PER_ROW;
    let col = slot % ITEM_ICONS_PER_ROW;
    Some((atlas, col, row, col * ITEM_ICON_SIZE, row * ITEM_ICON_SIZE))
}

pub fn parse_ui_texture_list(data: &[u8]) -> Result<Vec<UiTextureEntry>, UiError> {
    if !data.len().is_multiple_of(UI_TEXTURE_RECORD_SIZE) {
        return Err(UiError::InvalidMultiple {
            table: "UITextureList.bin",
            actual: data.len(),
            record_size: UI_TEXTURE_RECORD_SIZE,
        });
    }
    let mut out = Vec::new();
    for (id, rec) in data
        .as_chunks::<UI_TEXTURE_RECORD_SIZE>()
        .0
        .iter()
        .enumerate()
    {
        let path = decode_cp1252_cstr(rec);
        if !path.is_empty() {
            out.push(UiTextureEntry { id, path });
        }
    }
    Ok(out)
}

/// Parses `UI/TextureSet.bin`: a sequence of `(set_id, frame_count, frames[frame_count])`
/// where each frame is `(texture_index, src_x, src_y, src_width, src_height, offset_x, offset_y)`.
pub fn parse_texture_set(data: &[u8]) -> Result<Vec<TextureSet>, UiError> {
    let read_i32 = |off: usize| -> i32 {
        i32::from_le_bytes([data[off], data[off + 1], data[off + 2], data[off + 3]])
    };
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < data.len() {
        if pos + 8 > data.len() {
            return Err(UiError::UnexpectedEof {
                table: "TextureSet.bin",
                offset: pos,
                len: data.len(),
            });
        }
        let id = read_i32(pos);
        let count = read_i32(pos + 4);
        pos += 8;
        if count < 0 {
            return Err(UiError::UnexpectedEof {
                table: "TextureSet.bin",
                offset: pos,
                len: data.len(),
            });
        }
        #[allow(clippy::cast_sign_loss)]
        let count = count as usize;
        let bytes = count.checked_mul(TEXTURE_SET_FRAME_SIZE);
        if bytes.is_none_or(|bytes| pos + bytes > data.len()) {
            return Err(UiError::UnexpectedEof {
                table: "TextureSet.bin",
                offset: pos,
                len: data.len(),
            });
        }
        let mut frames = Vec::with_capacity(count);
        for _ in 0..count {
            frames.push(TextureSetFrame {
                texture_index: read_i32(pos),
                x: read_i32(pos + 4),
                y: read_i32(pos + 8),
                width: read_i32(pos + 12),
                height: read_i32(pos + 16),
                offset_x: read_i32(pos + 20),
                offset_y: read_i32(pos + 24),
            });
            pos += TEXTURE_SET_FRAME_SIZE;
        }
        out.push(TextureSet { id, frames });
    }
    Ok(out)
}

pub fn parse_strdef(data: &[u8]) -> Result<Vec<StrDefEntry>, UiError> {
    parse_strdef_with_profile(data, "cp1252", None).map(|(v, _)| v)
}

pub fn parse_strdef_with_profile(
    data: &[u8],
    primary: &str,
    fallback: Option<&str>,
) -> Result<(Vec<StrDefEntry>, BTreeMap<String, usize>), UiError> {
    if !data.len().is_multiple_of(STRDEF_RECORD_SIZE) {
        return Err(UiError::InvalidMultiple {
            table: "strdef.bin",
            actual: data.len(),
            record_size: STRDEF_RECORD_SIZE,
        });
    }
    let mut out = Vec::new();
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for (id, rec) in data.as_chunks::<STRDEF_RECORD_SIZE>().0.iter().enumerate() {
        let (text, enc_used) = decode_cstr_with_profile(rec, primary, fallback);
        if !text.is_empty() {
            *counts.entry(enc_used.to_string()).or_insert(0) += 1;
            out.push(StrDefEntry { id, text });
        }
    }
    Ok((out, counts))
}

/// Parses `RRGGBB text` lines (`CharInfo01..06.dat`, `Story.dat`, `NStory.dat`, `NNStory.dat`).
pub fn parse_colored_text_dat(data: &[u8]) -> Vec<ColoredTextLine> {
    parse_colored_text_dat_with_profile(data, "cp1252", None).0
}

pub fn parse_colored_text_dat_with_profile(
    data: &[u8],
    primary: &str,
    fallback: Option<&str>,
) -> (Vec<ColoredTextLine>, BTreeMap<String, usize>) {
    let mut out = Vec::new();
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for raw_line in data.split(|&b| b == b'\n') {
        let trimmed = raw_line.strip_suffix(b"\r").unwrap_or(raw_line);
        let (s, enc_used) = decode_cstr_with_profile(trimmed, primary, fallback);
        let s = s.trim_end();
        if s.is_empty() {
            continue;
        }
        *counts.entry(enc_used.to_string()).or_insert(0) += 1;
        if s.len() >= 7
            && s.as_bytes()[6] == b' '
            && s.as_bytes()[..6].iter().all(|b| b.is_ascii_hexdigit())
        {
            out.push(ColoredTextLine {
                color_hex: s[..6].to_string(),
                text: s[7..].to_string(),
            });
        }
    }
    (out, counts)
}

pub fn parse_ypoint_dat(data: &[u8]) -> Result<Vec<YPointNode>, UiError> {
    if data.len() < 4 {
        return Err(UiError::UnexpectedEof {
            table: "YPoint.dat",
            offset: 0,
            len: data.len(),
        });
    }
    let count = u32::from_le_bytes([data[0], data[1], data[2], data[3]]) as usize;
    let need =
        count
            .checked_mul(12)
            .and_then(|n| n.checked_add(4))
            .ok_or(UiError::UnexpectedEof {
                table: "YPoint.dat",
                offset: usize::MAX,
                len: data.len(),
            })?;
    if data.len() < need {
        return Err(UiError::UnexpectedEof {
            table: "YPoint.dat",
            offset: need,
            len: data.len(),
        });
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let off = 4 + i * 12;
        out.push(YPointNode {
            id: i32::from_le_bytes([data[off], data[off + 1], data[off + 2], data[off + 3]]),
            x: i32::from_le_bytes([data[off + 4], data[off + 5], data[off + 6], data[off + 7]]),
            y: i32::from_le_bytes([data[off + 8], data[off + 9], data[off + 10], data[off + 11]]),
        });
    }
    Ok(out)
}

pub fn parse_ypoint_links_dat(data: &[u8]) -> Result<Vec<YPointLink>, UiError> {
    if data.len() < 4 {
        return Err(UiError::UnexpectedEof {
            table: "YPointL.dat",
            offset: 0,
            len: data.len(),
        });
    }
    let count = u32::from_le_bytes([data[0], data[1], data[2], data[3]]) as usize;
    let need =
        count
            .checked_mul(12)
            .and_then(|n| n.checked_add(4))
            .ok_or(UiError::UnexpectedEof {
                table: "YPoint.dat",
                offset: usize::MAX,
                len: data.len(),
            })?;
    if data.len() < need {
        return Err(UiError::UnexpectedEof {
            table: "YPointL.dat",
            offset: need,
            len: data.len(),
        });
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let off = 4 + i * 12;
        out.push(YPointLink {
            link_id: i32::from_le_bytes([data[off], data[off + 1], data[off + 2], data[off + 3]]),
            from_id: i32::from_le_bytes([
                data[off + 4],
                data[off + 5],
                data[off + 6],
                data[off + 7],
            ]),
            to_id: i32::from_le_bytes([
                data[off + 8],
                data[off + 9],
                data[off + 10],
                data[off + 11],
            ]),
        });
    }
    Ok(out)
}

/// Scans a tagged UI scene layout binary (`LoginScene*.bin`, `SelCharScene*.bin`,
/// `FieldScene*.bin`) and extracts widget headers `(type, id, parent, tex_id, x, y, w, h, color)`.
///
/// Known exact widget byte sizes:
/// - `type 1` (Panel/Background): `48` B
/// - `type 4` (Button): `176` B (`string_id` at `+0x24`)
/// - `type 15` (EditBox/TextInput): `188` B
///
/// Scene streams also contain type `3` widgets whose exact size is not documented. For files
/// containing such additional widget types, the parser falls back to a validated 4-byte aligned
/// scan so every valid panel/button/label rect is recovered without panicking.
fn read_inline_text(data: &[u8], start: usize, end: usize) -> Option<String> {
    let slice = data.get(start..end)?;
    let nul = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
    let bytes = &slice[..nul];
    if bytes.is_empty()
        || !bytes
            .iter()
            .all(|&b| (0x20..=0x7e).contains(&b) || b >= 0xa0)
    {
        return None;
    }
    let text = if let Ok(text) = std::str::from_utf8(bytes) {
        text.to_owned()
    } else if bytes
        .windows(2)
        .any(|pair| (0xc2..=0xdf).contains(&pair[0]) && (0x80..=0xbf).contains(&pair[1]))
    {
        String::from_utf8_lossy(bytes).into_owned()
    } else {
        decode_cp1252_cstr(bytes)
    };
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

pub fn parse_ui_scene_layout(data: &[u8]) -> Vec<UiWidgetRecord> {
    let read_i32 = |off: usize| -> i32 {
        i32::from_le_bytes([data[off], data[off + 1], data[off + 2], data[off + 3]])
    };

    let mut out = Vec::new();
    let mut pos = 0usize;
    let mut exact_mode = true;

    while pos + 48 <= data.len() {
        let wtype = read_i32(pos);
        let id = read_i32(pos + 4);
        let parent_id = read_i32(pos + 8);
        let texture_id = read_i32(pos + 12);
        let x = read_i32(pos + 16);
        let y = read_i32(pos + 20);
        let width = read_i32(pos + 24);
        let height = read_i32(pos + 28);
        let color = read_i32(pos + 32) as u32;

        let plausible = (1..=32).contains(&wtype)
            && id > 0
            && id < 100_000
            && (0..100_000).contains(&parent_id)
            && (-1..=512).contains(&texture_id)
            && (-2048..=4096).contains(&x)
            && (-2048..=4096).contains(&y)
            && (1..=2048).contains(&width)
            && (1..=2048).contains(&height);

        if exact_mode && plausible {
            let stride_opt = match wtype {
                1 => Some(48usize),
                4 => Some(176usize),
                15 => Some(188usize),
                _ => None,
            };
            if let Some(stride) = stride_opt {
                if pos + stride <= data.len() {
                    let string_id = if wtype == 4 && pos + 44 <= data.len() {
                        let sid = read_i32(pos + 36);
                        (sid > 0 && sid < 10_000).then_some(sid)
                    } else {
                        None
                    };
                    let text_start = match wtype {
                        4 => pos + 0x30,
                        15 => pos + 0x34,
                        _ => pos + stride,
                    };
                    let inline_text = read_inline_text(data, text_start, pos + stride);
                    out.push(UiWidgetRecord {
                        offset: pos,
                        widget_type: wtype,
                        id,
                        parent_id,
                        texture_id,
                        x,
                        y,
                        width,
                        height,
                        color,
                        string_id,
                        inline_text,
                    });
                    pos += stride;
                    continue;
                }
            }
            exact_mode = false;
        }

        if plausible && (color == 0xFFFF_FFFF || (color >> 24) != 0) {
            let string_id = if wtype == 4 && pos + 44 <= data.len() {
                let sid = read_i32(pos + 36);
                (sid > 0 && sid < 10_000).then_some(sid)
            } else {
                None
            };
            let text_stride = match wtype {
                4 => 176usize,
                15 => 188usize,
                _ => 48,
            };
            let text_start = match wtype {
                4 => pos + 0x30,
                15 => pos + 0x34,
                _ => pos + text_stride,
            };
            let inline_text =
                read_inline_text(data, text_start, (pos + text_stride).min(data.len()));
            out.push(UiWidgetRecord {
                offset: pos,
                widget_type: wtype,
                id,
                parent_id,
                texture_id,
                x,
                y,
                width,
                height,
                color,
                string_id,
                inline_text,
            });
            pos += 48;
        } else {
            pos += 4;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_icon_ids_and_parses_synthetic_ui_files() {
        assert_eq!(map_item_icon_id(0), None);
        assert_eq!(map_item_icon_id(1), Some((1, 1, 0, 42, 0)));
        assert_eq!(map_item_icon_id(576), Some((2, 0, 0, 0, 0)));

        let mut sd = vec![0u8; STRDEF_RECORD_SIZE * 2];
        sd[STRDEF_RECORD_SIZE..STRDEF_RECORD_SIZE + 5].copy_from_slice(b"Hello");
        let parsed = parse_strdef(&sd).expect("strdef");
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].id, 1);
        assert_eq!(parsed[0].text, "Hello");

        let lines =
            parse_colored_text_dat(b"AAFFAA Warrior\r\nFFFFFF Line 2\nnot a colored line\n");
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].color_hex, "AAFFAA");
        assert_eq!(lines[0].text, "Warrior");

        // Synthetic 48-byte panel widget
        let mut scene = Vec::new();
        for v in [1i32, 17, 0, 6, 347, 210, 330, 224, -1, 4, 0, 0] {
            scene.extend_from_slice(&v.to_le_bytes());
        }
        let mut edit = vec![0u8; 188];
        for (off, v) in [
            (0usize, 15i32),
            (4, 42),
            (8, 0),
            (12, 0),
            (16, 10),
            (20, 20),
            (24, 52),
            (28, 20),
            (32, -2_172_482),
        ] {
            edit[off..off + 4].copy_from_slice(&v.to_le_bytes());
        }
        edit[0x34..0x39].copy_from_slice(b"Senha");
        let edited = parse_ui_scene_layout(&edit);
        assert_eq!(edited.len(), 1);
        assert_eq!(edited[0].inline_text.as_deref(), Some("Senha"));

        let widgets = parse_ui_scene_layout(&scene);
        assert_eq!(widgets.len(), 1);
        assert_eq!(
            (
                widgets[0].x,
                widgets[0].y,
                widgets[0].width,
                widgets[0].height
            ),
            (347, 210, 330, 224)
        );

        let mut sets = Vec::new();
        for v in [175i32, 1, 39, 649, 345, 220, 158, 0, 0] {
            sets.extend_from_slice(&v.to_le_bytes());
        }
        let parsed = parse_texture_set(&sets).expect("texture set");
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].id, 175);
        assert_eq!(parsed[0].frames.len(), 1);
        assert_eq!(parsed[0].frames[0].texture_index, 39);
        assert_eq!(
            (
                parsed[0].frames[0].x,
                parsed[0].frames[0].y,
                parsed[0].frames[0].width,
                parsed[0].frames[0].height
            ),
            (649, 345, 220, 158)
        );
    }
}
