# Client Version Profiles

> Generated directly from `profiles/*.toml` via `aika-inspect profile --render-docs`. Do not hand-edit.

| Profile ID | Status | 12B Header | Suffix | ItemList B | SkillData B | SL B | Skeletons | AniTable Slots | Min Score |
| :--- | :---: | :---: | :---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `header12_skel160_sl72` | `hypothesis` | 12 B (`GB`) | `0` | 464 | 716 | 72 | 160 | 900 | 7 |
| `header12_suffix11_sl72` | `confirmed` | 12 B (`TK`) | `11` | 464 | 720 | 72 | 260 | 1520 | 7 |
| `header12_suffix6_sl304` | `confirmed` | 12 B (`BR`) | `6` | 464 | 720 | 304 | 260 | 1740 | 7 |
| `noheader_item448_skel160` | `hypothesis` | None | `0` | 448 | 672 | 72 | 160 | 900 | 7 |
| `noheader_item464_skel160` | `hypothesis` | None | `0` | 464 | 716 | 72 | 160 | 900 | 7 |

## Profile Details

### `header12_skel160_sl72` — Header-12 / 160-Skeleton / Compact-SL (72B)

- **Status**: `hypothesis`
- **Notes**: UNVERIFIED hypothesis: no shipped client or server-data dump inspected has this combination. Its distinctive signatures ('GB' header tag, 16,128-byte SL, 3,640,840-byte BoneAniList) were not found on disk; the real 160-skeleton era has BoneAniList 3,640,600 bytes.
- **Formats**: `.jit` (JT31, JT33, JT35, JT41, JT20, JT30, JT45), `.msh` v2, `.MS3` magic 2222, `.an2` v[2, 3], `.akm` zone-tag length 3
- **Detection** (`min_score = 7`):
  - `w=1` file_exists(Nation.bin)
  - `w=3` table_header_tag(ItemList*.bin @ 0x0 == "GB")
  - `w=2` file_size(SL.bin == 16128)
  - `w=2` file_size(Ani/AniTable.bin == 2016000)
  - `w=2` file_size(Ani/BoneAniList.bin == 3640840)

### `header12_suffix11_sl72` — Header-12 / Suffix-11 / Compact-SL (72B)

- **Status**: `confirmed`
- **Notes**: Modern client family with 12-byte table headers, 260-skeleton tables, 720-byte SkillData, and compact 72-byte SL records.
- **Formats**: `.jit` (JT31, JT33, JT35, JT41, JT20, JT30, JT45), `.msh` v2, `.MS3` magic 2222, `.an2` v[2, 3], `.akm` zone-tag length 3
- **Detection** (`min_score = 7`):
  - `w=1` file_exists(Nation.bin)
  - `w=3` table_header_tag(ItemList*.bin @ 0x0 == "TK")
  - `w=2` file_size(SL.bin == 16128)
  - `w=2` file_size_multiple_of(SL.bin % 72 == 0)
  - `w=2` file_size(Ani/BoneAniList.bin == 5918120)
  - `w=2` file_size(Ani/AniTable.bin == 5532800)
  - `w=2` file_size(Ani/AniTable.bin == 5605600)
  - `w=2` file_size(Ani/An2Chunk.bin == 175182892)
  - `w=2` file_size(Ani/An2Chunk.bin == 170564740)
  - `w=1` file_size(Ani/ValidIndex.bin == 266240)

### `header12_suffix6_sl304` — Header-12 / Suffix-6 / Extended-SL (304B)

- **Status**: `confirmed`
- **Notes**: Modern client family with 12-byte table headers, 260-skeleton tables, 720-byte SkillData, and 304-byte SL records.
- **Formats**: `.jit` (JT31, JT33, JT35, JT41, JT20, JT30, JT45), `.msh` v2, `.MS3` magic 2222, `.an2` v[2, 3], `.akm` zone-tag length 3
- **Detection** (`min_score = 7`):
  - `w=1` file_exists(Nation.bin)
  - `w=3` table_header_tag(ItemList*.bin @ 0x0 == "BR")
  - `w=3` file_size(SL.bin == 68096)
  - `w=2` file_size_multiple_of(SL.bin % 304 == 0)
  - `w=2` file_size(Ani/BoneAniList.bin == 5918120)
  - `w=2` file_size(Ani/AniTable.bin == 6333600)
  - `w=2` file_size(Ani/An2Chunk.bin == 175717972)
  - `w=1` file_size(Ani/ValidIndex.bin == 266240)

### `noheader_item448_skel160` — Headerless / 448B-ItemList / 160-Skeleton

- **Status**: `hypothesis`
- **Notes**: UNVERIFIED hypothesis: no shipped client or server-data dump inspected has 448-byte ItemList, 672-byte SkillData, or 11,088-byte SL.bin. Real headerless server data uses 464-byte ItemList, 716-byte SkillData and 16,128-byte SL (see noheader_item464_skel160).
- **Formats**: `.jit` (JT31, JT33, JT35, JT41, JT20, JT30, JT45), `.msh` v2, `.MS3` magic 2222, `.an2` v[2, 3], `.akm` zone-tag length 3
- **Detection** (`min_score = 7`):
  - `w=1` file_exists(Nation.bin)
  - `w=3` magic_at(ItemList0.bin @ 0x0 == BEC7C2CF)
  - `w=3` file_size(SL.bin == 11088)
  - `w=2` file_size(Ani/BoneAniList.bin == 3640600)
  - `w=1` file_size(Ani/AniTable.bin == 2016000)

### `noheader_item464_skel160` — Headerless / 464B-ItemList / 160-Skeleton

- **Status**: `hypothesis`
- **Notes**: 2011-era client family without 12-byte table headers, 160-skeleton tables, 464-byte ItemList, 716-byte SkillData, and 72-byte SL records. Supported by headerless server-data and older-client evidence; still marked hypothesis because no single inspected client combines every signature.
- **Formats**: `.jit` (JT31, JT33, JT35, JT41, JT20, JT30, JT45), `.msh` v2, `.MS3` magic 2222, `.an2` v[2, 3], `.akm` zone-tag length 3
- **Detection** (`min_score = 7`):
  - `w=1` file_exists(Nation.bin)
  - `w=3` magic_at(ItemList0.bin @ 0x0 == BEC7C2CF)
  - `w=3` file_size(SkillData0.bin == 8592004)
  - `w=2` file_size(SL.bin == 16128)
  - `w=2` file_size(Ani/BoneAniList.bin == 3640600)
  - `w=1` file_size(Ani/AniTable.bin == 2016000)
