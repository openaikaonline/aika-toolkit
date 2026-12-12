# Client Version Profiles

> Generated directly from `profiles/*.toml` via `aika-inspect profile --render-docs`. Do not hand-edit.

| Profile ID | Status | 12B Header | Suffix | ItemList B | SkillData B | SL B | Skeletons | AniTable Slots | Min Score |
| :--- | :---: | :---: | :---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `header12-skel160-sl72` | `hypothesis` | 12 B (`GB`) | `0` | 464 | 716 | 72 | 160 | 900 | 7 |
| `header12-suffix11-sl72` | `confirmed` | 12 B (`TK`) | `11` | 464 | 720 | 72 | 260 | 1520 | 7 |
| `header12-suffix6-sl304` | `confirmed` | 12 B (`BR`) | `6` | 464 | 720 | 304 | 260 | 1740 | 7 |
| `noheader-item448-legacy` | `hypothesis` | None | `0` | 448 | 672 | 72 | 160 | 900 | 7 |
| `noheader-item464-skel160` | `hypothesis` | None | `0` | 464 | 716 | 72 | 160 | 900 | 7 |

## Profile Details

### `header12-skel160-sl72` — Header-12 / 160-Skeleton / Compact-SL (72B)

- **Status**: `hypothesis`
- **Notes**: Mid-era client family with 12-byte table headers, 160-skeleton tables, 464-byte ItemList, and 716-byte SkillData.
- **Formats**: `.jit` (JT31, JT33, JT35, JT41, JT20), `.msh` v2, `.MS3` magic 2222, `.an2` v[2, 3], `.akm` v3
- **Detection** (`min_score = 7`):
  - `w=1` file_exists(Nation.bin)
  - `w=3` table_header_tag(ItemList*.bin @ 0x0 == "GB")
  - `w=2` file_size(SL.bin == 16128)
  - `w=2` file_size(Ani/AniTable.bin == 2016000)
  - `w=2` file_size(Ani/BoneAniList.bin == 3640840)

### `header12-suffix11-sl72` — Header-12 / Suffix-11 / Compact-SL (72B)

- **Status**: `confirmed`
- **Notes**: Modern client family with 12-byte table headers, 260-skeleton tables, 720-byte SkillData, and compact 72-byte SL records.
- **Formats**: `.jit` (JT31, JT33, JT35, JT41, JT20), `.msh` v2, `.MS3` magic 2222, `.an2` v[2, 3], `.akm` v3
- **Detection** (`min_score = 7`):
  - `w=1` file_exists(Nation.bin)
  - `w=3` table_header_tag(ItemList*.bin @ 0x0 == "TK")
  - `w=2` file_size(SL.bin == 16128)
  - `w=2` file_size_multiple_of(SL.bin % 72 == 0)
  - `w=2` file_size(Ani/BoneAniList.bin == 5918120)
  - `w=2` file_size(Ani/AniTable.bin == 5532800)

### `header12-suffix6-sl304` — Header-12 / Suffix-6 / Extended-SL (304B)

- **Status**: `confirmed`
- **Notes**: Modern client family with 12-byte table headers, 260-skeleton tables, 720-byte SkillData, and 304-byte SL records.
- **Formats**: `.jit` (JT31, JT33, JT35, JT41, JT20), `.msh` v2, `.MS3` magic 2222, `.an2` v[2, 3], `.akm` v3
- **Detection** (`min_score = 7`):
  - `w=1` file_exists(Nation.bin)
  - `w=3` table_header_tag(ItemList*.bin @ 0x0 == "BR")
  - `w=3` file_size(SL.bin == 68096)
  - `w=2` file_size_multiple_of(SL.bin % 304 == 0)
  - `w=2` file_size(Ani/BoneAniList.bin == 5918120)
  - `w=2` file_size(Ani/AniTable.bin == 6333600)

### `noheader-item448-legacy` — Headerless / Legacy 448B-ItemList / 160-Skeleton

- **Status**: `hypothesis`
- **Notes**: Early-2010 client family without 12-byte table headers, 160-skeleton tables, 448B ItemList, 672B SkillData, and 154x72B SL.bin.
- **Formats**: `.jit` (JT31, JT33, JT35, JT41, JT20), `.msh` v2, `.MS3` magic 2222, `.an2` v[2, 3], `.akm` v3
- **Detection** (`min_score = 7`):
  - `w=1` file_exists(Nation.bin)
  - `w=3` magic_at(ItemList0.bin @ 0x0 == BEC7C2CF)
  - `w=3` file_size(SL.bin == 11088)
  - `w=2` file_size(Ani/BoneAniList.bin == 3640600)
  - `w=1` file_size(Ani/AniTable.bin == 2016000)

### `noheader-item464-skel160` — Headerless / 464B-ItemList / 160-Skeleton

- **Status**: `hypothesis`
- **Notes**: 2011-era client family without 12-byte table headers, 160-skeleton tables, 464-byte ItemList, 716-byte SkillData, and 72-byte SL records.
- **Formats**: `.jit` (JT31, JT33, JT35, JT41, JT20), `.msh` v2, `.MS3` magic 2222, `.an2` v[2, 3], `.akm` v3
- **Detection** (`min_score = 7`):
  - `w=1` file_exists(Nation.bin)
  - `w=3` magic_at(ItemList0.bin @ 0x0 == BEC7C2CF)
  - `w=3` file_size(SkillData0.bin == 8592004)
  - `w=2` file_size(SL.bin == 16128)
  - `w=2` file_size(Ani/BoneAniList.bin == 3640600)
  - `w=1` file_size(Ani/AniTable.bin == 2016000)
