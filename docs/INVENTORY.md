# Client Asset Inventory

Use this historical inventory to find which types of files were observed in the reference clients. An inventory entry does not by itself mean the file has a structured exporter; see [extraction coverage](EXTRACTION-COVERAGE.md).

Read-only structural inventory of Aika Online client asset directories, using generic `<client>/...` paths.

Confidence labels:

- **`[CONFIRMED]`**: verified directly against official client files.
- **`[HYPOTHESIS: <source>]`**: structural layout derived from format research, awaiting full Rust parser validation.
- **`[UNKNOWN]`**: internal layout not yet determined.

---

## 1. Asset Overview by Directory and Extension

*(Typical modern client installation: ~28,000 asset files, ~3.1 GiB. Shannon entropy $H$ is measured in bits/byte `0.00..8.00`.)*

| Directory | Extension | Typical Count | Size Range (B) | Magic Bytes / Signature `[CONFIRMED]` | Mean Entropy (Min..Max) | Encryption / Compression Summary |
| :--- | :--- | ---: | ---: | :--- | :---: | :--- |
| `<client>/` | `.bin` | 4 | `8 .. 14,384,016` | 12-byte regional header (`ItemList<N>`, `SkillData<N>`), ASCII (`Nation.bin`), `SL.bin` | `5.15` (`2.16..8.00`) | `ItemList<N>`/`SkillData<N>` obfuscated (`BinKey1`/`BinKey2` positional cipher after optional 12B header `[CONFIRMED]`); `SL.bin` `mod 5` positional cipher `[CONFIRMED]`; `Nation.bin` plain ASCII `[CONFIRMED]`. |
| `<client>/Ani/` | `.an2` | ~3,250 | `216 .. 688,036` | `u32 LE = 2` (~2,670 files) and `u32 LE = 3` (~580 files) | `5.81` (`2.00..6.54`) | **Unencrypted / uncompressed** `[CONFIRMED]`: 76B header + raw IEEE-754 keyframes (`28 B/key` in v2; `40 B/key` in v3 with `scale`). |
| `<client>/Ani/` | `.bon` | ~152 | `16 .. 1,248` | `FF FF FF FF` (`i32 = -1`), `FE FF FF FF` (`i32 = -2`), `00 00 00 00` | `1.84` (`1.12..2.43`) | **Unencrypted** `[CONFIRMED]`: 8-byte `(i32 parent_id, i32 bone_id)` pairs. |
| `<client>/Ani/` | `.bin` | 5 | `4,480 .. 175,717,972` | Raw binary tables (`TreeScale`, `AniTable`, `ValidIndex`, `BoneAniList`, `An2Chunk`) | `1.95` (`0.15..4.03`) | **Unencrypted (raw)** `[CONFIRMED]`: fixed-stride skeleton/animation lookup tables and consolidated `An2Chunk.bin`. |
| `<client>/Mesh/` | `.msh` | ~5,940 | `392 .. 339,396` | `u32 LE = 2` (`02 00 00 00` in 100% of files) | `6.34` (`5.59..6.68`) | **Unencrypted** `[CONFIRMED]`: `9 x u32` header (`ver=2`, FVF `0x1116/18/1A/1C`, stride `36/40/44/48 B`), bone matrices, bone IDs, VB, `u16` IB + 2 trailing flag bytes. |
| `<client>/Objects/` & `<client>/Mesh/` | `.MS3` | ~2,260 | `266 .. 1,830,636` | `u32 LE = 2222` (`AE 08 00 00` in 100% of files) | `6.86` (`5.01..7.34`) | **Unencrypted** `[CONFIRMED]`: static scene/object meshes (`magic = 2222`). |
| `<client>/Objects/` | `.bin` | 3 | `262,144 .. 1,440,000` | `00 00 00 00` + ASCII paths (`Objects\*.MS3`) | `0.05` (`0.00..0.15`) | **Unencrypted (raw)** `[CONFIRMED]`: `MeshList.bin`, `LODList.bin`, `NaviMeshList.bin`. |
| `<client>/Effect/` & `<client>/Effect/STextures/` | `.jit` | ~2,250 | `20 .. 1,048,588` | `JT31`, `JT33`, `JT35`, `JT20`, plus 2 `JT30` (DX10/BC7) and 1 invalid `JT3\0` | `4.97` (`1.93..7.58`) | **Unencrypted** `[CONFIRMED]`: see [docs/FORMATS/JIT.md](FORMATS/JIT.md). |
| `<client>/Effect/` | `.ms3` | ~610 | `282 .. 205,878` | `u32 LE = 2222` (`AE 08 00 00`) | `5.86` (`3.59..7.51`) | **Unencrypted** `[CONFIRMED]`: effect 3D geometry. |
| `<client>/Effect/` | `.bin` | 20 | `264 .. 25,234,000` | Raw binary tables (`An2Info.bin`, `PartEffect.bin`, `EffectMeshList.bin`, etc.) | `1.50` (`0.05..4.14`) | **Unencrypted (raw)** `[CONFIRMED]`: path catalogs and particle/effect parameter tables (validated against the client parsers). |
| `<client>/Env/` | `.akm` | ~176 | `197,208` (fixed) | `03 7A 30 31` (`tag_len=3, "z01"`) / `03 5A 30 31` (`tag_len=3, "Z01"`) | `2.10` (`0.00..4.04`) | **Unencrypted** `[CONFIRMED]`: fixed-size terrain sector definitions (`197,208 B`). |
| `<client>/Env/` | `.hgt` | ~177 | `131,072` & `33,554,436` | Sector `256x256xi16` or world `u32=1 + 4096x4096xi16` | `4.84` (`0.00..6.47`) | **Unencrypted** `[CONFIRMED]`: signed 16-bit little-endian heightmaps. |
| `<client>/Env/` | `.att` / `.clr` | ~176 / ~152 | `131,072` (fixed) | `256x256xu16` attribute bitmasks / packed 16-bit color grids | `1.16` / `5.06` | **Unencrypted** `[CONFIRMED]`. |
| `<client>/Env/` | `.dat` | ~177 | `2 .. 33,554,432` | `AttributeS01.dat` (`4096x4096xu16`) + sector object lists (`u8 sector_x + u8 sector_y + N*40B`) | `5.05` (`0.40..6.77`) | **Unencrypted** `[CONFIRMED]`: the two header bytes are sector coordinates, not a record count; `N = (size - 2) / 40`. |
| `<client>/Env/` | `.nvi` | 1 | `9,675,802` | `u32 LE = 7777` (`61 1E 00 00`) | `6.61` | **Unencrypted** `[CONFIRMED]`: `NaviMeshData.nvi` global navigation mesh. |
| `<client>/Env/` | `.bin` | 3 | `256 .. 25,616` | `MapAtt01.bin`, `ZoneConnect01.bin` (raw), `CData.bin` ($H = 7.34$) | `3.65` (`0.63..7.34`) | `CData.bin` `[CONFIRMED]`: `4 × [6,400 B payload][4 B int32 signed-byte sum trailer]`; the trailer covers the encrypted payload, then decryption uses a region-selected EUC-KR key (BR index 6, TK index 11, both 75 B; other builds 60..91 B). The toolkit's `bin_key_3` constant is the BR key. |
| `<client>/Env/{L,M,S}Tile/` | `.jit` | 750 each | `2,060 .. 65,548` | `JT31`, `JT33`, `JT35` | `5.72..6.04` | **Unencrypted** `[CONFIRMED]`: terrain tile LODs (256px / 128px / 64px BCn). |
| `<client>/Texture/` | `.jit` | ~6,900 | `28 .. 16,777,246` | `JT31`, `JT33`, `JT35`, `JT20` | `5.56` (`1.88..7.63`) | **Unencrypted** `[CONFIRMED]`: character, mob, weapon, and prop textures. |
| `<client>/Texture/` | `.bin` | 1 | `1,820,000` | ASCII `texture\...` (`MeshTextureList.bin`) | `1.11` | **Unencrypted (raw)** `[CONFIRMED]`: indexed `.jit` path table. |
| `<client>/Shader/` | `.bin` | 65 | `88 .. 1,332` | `01 01 FE FF` (`vs_1_1`: 56) & `01 01 FF FF` (`ps_1_1`: 9) | `3.52` (`2.65..4.54`) | **Unencrypted** `[CONFIRMED]`: compiled Direct3D 9 Shader Model 1.1 bytecode (some builds also ship `.vsh`/`.psh` assembly source). |
| `<client>/UI/` | `.jit` | ~205 | `1,036 .. 8,388,638` | `JT35`, `JT45`, `JT33`, `JT20`, `JT31`, `JT41` | `3.70` (`0.00..7.25`) | **Unencrypted** `[CONFIRMED]`: UI sheets, loading screens, and `ItemIcons*.jit` atlases. |
| `<client>/UI/` | `.bin` | ~190–249 | `1 .. 60,257,520` | Mixed raw tables vs obfuscated tables ($H \approx 7.99$) | `3.05` (`0.00..8.00`) | **Mixed `[CONFIRMED]`**: most UI tables are raw; ~24 tables (`PI`, `SetItem`, `Quest`, `Dialog`, `Recipe*`, `Reinforce*`, `MakeItems`, `MN`, `curse`, etc.) use positional ciphers. |
| `<client>/UI/` | `.dat` / `.cur` / `.ani` | ~30 | `2 .. 67,646` | Plain text (`RRGGBB text`), `YPoint.dat` / `YPointL.dat`, Windows cursors (`RIFF/ACON`) | `3.34..4.16` | **Unencrypted** `[CONFIRMED]`. |
| `<client>/Sound/` | `.bin` | ~2,325–2,436 | `4 .. 4,000,737` | `ID3`, MPEG sync (`FF FB`/`FF FA`), `RIFF/WAVE` | `7.44` (`5.64..7.95`) | **Unencrypted** `[CONFIRMED]`: standard MP3/WAV audio streams with `.bin` extension. |
| `<client>/bgm/` | `.mp3` / `.bin` | ~50 | `25,600 .. 6,843,144` | `ID3` / MPEG sync, `bgmlist.bin` raw ASCII | `0.41..7.97` | **Unencrypted** `[CONFIRMED]`. |

---

## 2. Entropy Takeaways

1. **No global compressed VFS archive** `[CONFIRMED]`: all assets are loose files on disk (`Ani/An2Chunk.bin` is an uncompressed concatenation).
2. **No encryption on graphical, 3D, terrain, shader, or audio assets** `[CONFIRMED]`: high entropy (`5.5..7.5`) in `.jit` and `Sound/*.bin` comes solely from BCn block compression and MP3 audio compression.
3. **Lightweight byte-positional obfuscation** exists only on selected `.bin` tables (root `ItemList<N>.bin`, `SkillData<N>.bin`, `SL.bin`; `Env/CData.bin`; and ~24 `UI/*.bin` tables), cleanly distinguishable by entropy near `7.8..8.0`.
