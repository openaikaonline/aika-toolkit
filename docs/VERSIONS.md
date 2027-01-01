# Client Version Matrix & Profiles

Use this comparison to understand why the toolkit asks for a profile and how client families differ. For the current profile values, see the [generated profile reference](PROFILES.md).

Cross-generation comparison of Aika Online client file layouts (2010 through modern releases).
All profile matching in `aika-profile` is **data-driven** via TOML files in `profiles/` and relies purely on binary signatures—never on directory names.

---

## 1. Stable Formats vs. Version-Dependent Formats

### 1.1 Formats Stable Across All Generations (2010–2026) `[CONFIRMED]`

| Asset Type | Extension | Magic / Structure | Notes |
| :--- | :---: | :--- | :--- |
| JoyImpact Texture | `.jit` | `JT31`, `JT41`, `JT33`, `JT35`, `JT20` | Unchanged binary layout from 2010 to modern releases. |
| Skinned Mesh | `.msh` | `u32 LE = 2` (`02 00 00 00`) | Identical 36B header + bone matrices + VB/IB + 2B footer. |
| Static / Scene Mesh | `.MS3` | `u32 LE = 2222` (`AE 08 00 00`) | Unchanged magic and dynamic FVF flags. |
| Skeleton Hierarchy | `.bon` | `8 B` `(i32 parent_id, i32 bone_id)` pairs | Identical across all generations. |
| Skeletal Animation | `.an2` | `u32 LE = 2` (`28 B/key`) & `u32 LE = 3` (`40 B/key`) | Both v2 and v3 already coexisted in 2010 builds. |
| Terrain Map Sector | `.akm` | `zone_tag_len = 3`, `"z01"`/`"Z01"`, `197,208 B` fixed | The first byte is the zone-tag length prefix, not a format version. Only total sector count grows across expansions (80 -> 177). |
| Terrain Grids | `.hgt` / `.att` / `.clr` | `256 x 256 x 16-bit` (`131,072 B`) | `.hgt` stores signed `i16` samples; world `.hgt` is `4 B + 4096 x 4096 x i16`. |
| Global NavMesh | `.nvi` | `u32 LE = 7777` (`61 1E 00 00`) | Outer group count grows with map expansions (73 -> 146). |
| Compiled Shaders | `Shader/*.bin` | `01 01 FE FF` (`vs_1_1`), `01 01 FF FF` (`ps_1_1`) | Some builds also include `.vsh`/`.psh` source files. |
| Audio Streams | `Sound/*.bin`, `bgm/*.mp3` | `ID3`, MPEG sync, `RIFF/WAVE` | Standard audio streams. |

### 1.2 Formats That Vary Across Client Generations

| Profile ID (`profiles/*.toml`) | Profile status | Era / Generation | 12B Regional Table Header | `ItemList<N>.bin` (Slots x Record B) | `SkillData<N>.bin` (Slots x Record B) | `SL.bin` (Slots x Record B) | `BoneAniList.bin` / `AniTable.bin` |
| :--- | :---: | :--- | :---: | :--- | :--- | :--- | :--- |
| **`noheader_item448_skel160`** | `[HYPOTHESIS]` | Early 2010 (proposed) | None | `12,288 x 448 B` or `452 B` + 4B | `8,192 x 672 B` or `676 B` + 4B | `154 x 72 B` (`11,088 B`) | `160` skeletons / `900` slots/skel |
| **`noheader_item464_skel160`** | `[HYPOTHESIS]` | 2011–2014 (proposed) | None | `15,360` or `20,480 x 464 B` + 4B | `12,000 x 716 B` + 4B | `224 x 72 B` (`16,128 B`) | `160` skeletons / `900` slots/skel |
| **`header12_skel160_sl72`** | `[HYPOTHESIS]` | Mid-era, ~2018 (proposed) | Present (`12 B`) | `26,000 x 464 B` + 4B | `12,000 x 716 B` + 4B | `224 x 72 B` (`16,128 B`) | `160` skeletons / `900` slots/skel |
| **`header12_suffix11_sl72`** | `[CONFIRMED]` | Modern (compact SL) | Present (`12 B`) | `31,000 x 464 B` + 4B | `12,000 x 720 B` + 4B | `224 x 72 B` (`16,128 B`) | `260` skeletons / `1,520`–`1,540` slots/skel |
| **`header12_suffix6_sl304`** | `[CONFIRMED]` | Modern (extended SL) | Present (`12 B`) | `31,000 x 464 B` + 4B | `12,000 x 720 B` + 4B | `224 x 304 B` (`68,096 B`) | `260` skeletons / `1,740` slots/skel |

`[HYPOTHESIS]` rows are profile combinations whose complete signature has not been observed in one shipped client. See the [generated profile reference](PROFILES.md) for each profile's current status and notes.

---

## 2. How Profile Detection Works (`aika-profile`)

Built-in profiles live in `profiles/*.toml` and are embedded with `include_str!`; library callers can load additional profiles from a directory with `ProfileRegistry::load_with_extra_dir`. See [profiles/README.md](../profiles/README.md) for the full schema and [docs/PROFILES.md](PROFILES.md) for the generated profile reference.

Detection computes a weighted score per concrete profile from `[[detect.signature]]` entries (`file_exists`, `dir_exists`, `file_size`, `file_size_multiple_of`, `magic_at`, `table_header_tag`, `ini_key`, `file_count`). The highest-scoring profile with `score >= min_score` wins; ties report an ambiguous result and scores below `min_score` report an unknown profile. Both require `--profile <id>`.
