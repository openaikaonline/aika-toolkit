# JoyImpact Texture (`.jit`) Format Specification

This page explains the texture variants accepted by the toolkit and how their data is arranged. For a first PNG conversion, see [Getting Started](../GETTING-STARTED.md#3-convert-an-asset).

Binary specification for Aika Online's proprietary **`.jit`** texture container, implemented in pure Rust in [jit.rs](../../crates/aika-formats/src/jit.rs) and verified across multiple official client generations.

`aika-convert texture` also accepts standalone `.dds` (DXT1/DXT3/DXT5 and DX10 BC7), standalone `.tga` (types 2/10, 24/32-bit) and `.jit_old` files (a `.jit` under an alternate extension). They are decoded by the same BCn/BC7/TGA kernels described here after being wrapped in the equivalent `JT` container.

---

## 1. Variant Summary

Every `.jit` file begins with a 4-byte ASCII magic (`"JT.."`). No encryption or outer archive compression is used.

| Magic | Codec / Container | Header Layout | Status |
| :--- | :--- | :--- | :---: |
| **`JT31`** | **BC1 (DXT1)**, 8 B per `4x4` block | `12 B`: `magic[4] + u32 width + u32 height` | **`[CONFIRMED]`** |
| **`JT41`** | **BC1 (DXT1)**, 8 B per `4x4` block | `12 B`: `magic[4] + u32 width + u32 height` | **`[CONFIRMED]`** |
| **`JT33`** | **BC2 (DXT3)**, 16 B per `4x4` block | `12 B`: `magic[4] + u32 width + u32 height` | **`[CONFIRMED]`** |
| **`JT35` / `JT45`** | **BC3 (DXT5)**, 16 B per `4x4` block | `12 B`: `magic[4] + u32 width + u32 height` | **`[CONFIRMED]`** |
| **`JT20`** | **TGA True-Color** (24/32-bit, raw type `2` or RLE type `10`) | `4 B` (`"JT20"`) + full TGA stream **without** the 18-byte TGA footer | **`[CONFIRMED]`** |
| **`JT30`** | **DDS DX10** (`DDS_HEADER_DXT10` + `DXGI_FORMAT_BC7_UNORM = 98`) | `12 B` (`"JT30" + u32 W + u32 H`) + `20 B` `DDS_HEADER_DXT10` + BC7 mip chain | **`[CONFIRMED]`** |
| **`JT3\0`** | Corrupted 4,096 B dev file (`<client>/Effect/STextures/S_AutoFishingBuff01.jit`) | Invalid header (`4A 54 33 00` followed by leftover ASCII bytes `__CO1\0\0\0ting`) | **`[CONFIRMED]`** *(corrupt upstream)* |

---

## 2. Detailed Binary Layouts

### 2.1 BCn Variants (`JT31`, `JT41`, `JT33`, `JT35`, `JT45`) `[CONFIRMED]`

```text
Offset  Size     Type      Field
0x00    4 B      [u8; 4]   magic ("JT31", "JT41", "JT33", "JT35", or "JT45")
0x04    4 B      u32 LE    width  (pixels; non-multiple-of-4 values exist, e.g. 1x1, 2x2, 2x256; 500x500 is a multiple of 4)
0x08    4 B      u32 LE    height (pixels)
0x0C    N B      [u8; N]   row-major BC1/BC2/BC3 blocks (mip0 followed by optional mipmap levels)
```

- **Mip0 byte size**:

  ```text
  blocks_w   = max(1, ceil(width / 4))
  blocks_h   = max(1, ceil(height / 4))
  mip0_bytes = blocks_w * blocks_h * block_bytes
  ```

  `block_bytes` is `8` for `JT31`/`JT41` and `16` for `JT33`/`JT35`/`JT45`.
- **Mipmaps**: ~1,700+ files per client store extra mip levels immediately after `mip0`. Across 100% of `JT31`/`JT41`/`JT33`/`JT35` files tested in official modern clients, `payload.len() >= mip0_bytes` (zero truncated BCn payloads).
- **Pure-Rust BC1/BC2/BC3 decoding**:
  - **RGB565 expansion**: exact top-bit replication (`r8 = (r5 << 3) | (r5 >> 2)`, `g8 = (g6 << 2) | (g6 >> 4)`, `b8 = (b5 << 3) | (b5 >> 2)`).
  - **BC1 (`JT31`, `JT41`)**:
    - `c0_raw > c1_raw`: 4-color opaque mode (`c0`, `c1`, `(2*c0 + c1)/3`, `(c0 + 2*c1)/3`, `A = 255`).
    - `c0_raw <= c1_raw`: 3-color + 1-bit alpha mode (`c0`, `c1`, `(c0 + c1)/2`, `RGBA(0, 0, 0, 0)`).
  - **BC2 (`JT33`)**: 8 B explicit 4-bit alpha (`a8 = (a4 << 4) | a4`) + 8 B 4-color RGB block.
  - **BC3 (`JT35`, `JT45`)**: 2 B (`a0`, `a1`) + 6 B (16 x 3-bit indices LE) using 8-level (`a0 > a1`, divisor 7) or 6-level + `0`/`255` (`a0 <= a1`, divisor 5) interpolation + 8 B 4-color RGB block.
- **`JT31` vs `JT41` `[CONFIRMED]`**: identical BC1 payloads; `JT41` requests non-power-of-two single-mip texture loading with a black color key (used on `<client>/UI/1024load.jit`, `1600load.jit`, `1920load.jit` so loading screens are not resized to power-of-two dimensions).

### 2.2 TGA Variant (`JT20`) `[CONFIRMED]`

```text
Offset  Size     Type      Field
0x00    4 B      [u8; 4]   magic ("JT20")
0x04    18 B     TgaHdr    Standard TGA header (id_len, color_map_type=0, image_type in {2, 10},
                           ..., u16 width @ +12, u16 height @ +14, u8 bpp in {24, 32} @ +16,
                           u8 descriptor @ +17)
0x16    M B      [u8; M]   BGR (24-bit) or BGRA (32-bit) pixel data, uncompressed (type 2) or
                           RLE (type 10), retaining the first 8 zero bytes of the 26-byte
                           TGA 2.0 footer; the final 18 bytes ("TRUEVISION-XFILE.\0") are
                           not stored and are appended by the client before decoding
```

- **Real-world distribution `[CONFIRMED]`**:
  - Uncompressed 32-bit BGRA (`type = 2`, `bpp = 32`): majority of `JT20` files (e.g. `<client>/UI/ItemIcons10.jit`, `<client>/Texture/CH01031802.jit`).
  - Uncompressed 24-bit BGR (`type = 2`, `bpp = 24`): sky/gradient textures (e.g. `<client>/Effect/sky00001.jit`).
  - RLE-compressed 32-bit BGRA (`type = 10`, `bpp = 32`): icon atlases such as `<client>/UI/ItemIcons12.jit`.
- **Origin orientation**: all observed `JT20` files have `descriptor & 0x20 == 0` (bottom-left origin) and are vertically flipped on PNG export.
- **2-byte short tail quirk (`<client>/UI/GuildMarkWorld1..5.jit`) `[CONFIRMED]`**:
  - These 5 files are `1,048,596 B` (`4 + 18 + 1,048,574 B`), 2 bytes short of `512 x 512 x 4 = 1,048,576 B`, because the original `.tga` files had a 16-byte footer (`"TRUEVISION-XFILE"` without `".\0"`) and the asset converter unconditionally stripped 18 bytes.
  - Because the game client appends the literal 18-byte TGA footer (`"TRUEVISION-XFILE.\0"`) before decoding, the last 2 missing bytes are the first two footer bytes `'T'` and `'R'` (0x54, 0x52), not zero. `aika-formats` replicates this safely for shortfalls `<= 18 B` and records the count in `JitHeader::truncated_tail_bytes`.

### 2.3 Special / Non-Standard Files

- **`JT30` (`<client>/Effect/S_DecalValhallaCircle.jit` and `<client>/Effect/STextures/S_DecalValhallaCircle.jit`, `87,440 B`) `[CONFIRMED]`**: `12 B` header (`"JT30"`, `256 x 256`) + `20 B` `DDS_HEADER_DXT10` (`DXGI_FORMAT_BC7_UNORM = 98`) + full BC7 mip chain (`87,408 B`). `DXGI_FORMAT_BC7_UNORM` is decoded in pure Rust via `bc7.rs`; non-BC7 DXGI formats return `JitError::UnsupportedDx10`.
- **`JT3\0` (`<client>/Effect/STextures/S_AutoFishingBuff01.jit`, `4,096 B`) `[CONFIRMED]`**: corrupt file shipped upstream. Reported cleanly as `JitError::CorruptHeader`.

---

## 3. Version Stability & Verification

- **Cross-version stability**: `.jit` binary layout is unchanged across all inspected client generations (2010 through modern builds).
- **Golden hash verification**: [tests/golden/jit.sha256](../../tests/golden/jit.sha256) stores 50 entries (25 per profile) of SHA-256 hashes of decoded RGBA8 pixel buffers covering `JT31`, `JT41`, `JT33`, `JT35`, and `JT20` (24-bit raw, 32-bit raw, 32-bit RLE, and 2-byte short tail). Run with:
  ```bash
  AIKA_CLIENT_DIR=/path/to/your/client cargo test --workspace --features real-assets
  ```
- **JT45**: BC3 alias verified by a synthetic decoder test; it is not included in the 50 golden hashes above.
- **Observed decode success rates across two full official modern clients**:
  - **`JT31`, `JT41`, `JT33`, `JT35`, `JT20`**: **100.00%** across all valid files (`12,059 / 12,059` in client A; `12,107 / 12,107` in client B).
  - **Overall (including the 2 `JT30` BC7 files and 1 corrupt `JT3\0` file per client)**: **99.99%** (`12,061 / 12,062` and `12,109 / 12,110`); only the corrupt `JT3\0` file fails.
