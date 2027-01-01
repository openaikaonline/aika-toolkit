# Format Coverage & Verification Status

> **Reading this matrix:** Counts describe the reference clients and checks named below. A successful structural parse is not proof that every field is understood or independently exported. See [extraction coverage](EXTRACTION-COVERAGE.md) and [known limitations](LIMITATIONS.md) for current caveats.

Summary of all supported asset formats, coverage across both official reference clients (`header12_suffix6_sl304` and `header12_suffix11_sl72`), documentation tag counts in the 14 current format pages (`FIELD-AUDIT.md` is a historical snapshot and is excluded), and verification evidence. The tag columns are literal occurrences of each label in the linked document; `Open` is the sum of `[HYPOTHESIS]` and `[UNKNOWN]`.

## Format Matrix

| Format / Area | Spec | Client A / B Coverage | `[CONFIRMED]` | `[CONFIRMED-UNUSED]` | `[OUT-OF-SCOPE]` | Open (`[UNKNOWN]` / `[HYPOTHESIS]`) | Verification evidence |
| :--- | :--- | :--- | ---: | ---: | ---: | ---: | :--- |
| Index / Legend | [README.md](FORMATS/README.md) | — | 1 | 1 | 1 | 2 | — |
| Textures (`.jit`: BC1/2/3/7, `JT45`, TGA) | [JIT.md](FORMATS/JIT.md) | `12,061/12,062` & `12,109/12,110` (all valid files decoded; `1` corrupt `JT3\0` per client) | 14 | 0 | 0 | 0 | Synthetic unit + proptest + `golden_jit` + `golden_effects_ui` |
| Binary Tables (`.bin`) | [TABLE.md](FORMATS/TABLE.md) | `12` core tables in the golden set with checksum and round-trip validation; `6` additional tables covered by synthetic export tests | 136 | 4 | 29 | 3 | Synthetic unit + proptest + `golden_tables` + `extra_tables` + `skill_data` |
| Static Meshes (`.MS3`) | [MS3.md](FORMATS/MS3.md) | `2,879/2,879` & `2,862/2,862` (`100%`) | 29 | 1 | 0 | 1 | Synthetic unit + proptest + `golden_ms3` + Khronos + Blender |
| Skeletons (`.bon`) | [BON.md](FORMATS/BON.md) | `152/152` & `154/154` (`100%`) | 4 | 0 | 0 | 0 | Synthetic unit + proptest + `golden_msh` |
| Skinned Meshes (`.msh`) | [MSH.md](FORMATS/MSH.md) | `5,937/5,937` & `5,951/5,951` (`100%`, `0` bind-pose errors) | 16 | 0 | 0 | 1 | Synthetic unit + proptest + `golden_msh` + Khronos + Blender |
| Character Assembly | [CHARACTER.md](FORMATS/CHARACTER.md) | `100%` of shipped `.msh` in the `mesh_id_variant != 0` subset (`96.97%` / `95.40%`; full types 2..5: `95.71%` / `93.88%`) | 5 | 0 | 0 | 0 | Synthetic unit + `golden_msh` + Blender |
| Animations (`.an2`, `An2Chunk`) | [AN2.md](FORMATS/AN2.md) | `3,247/3,247` & `3,259/3,259` loose + `100%` `An2Chunk` exact EOF | 33 | 0 | 0 | 0 | Synthetic unit + proptest + `golden_an2` + Khronos + Blender |
| Terrain (`.hgt`, `.akm`, `.att`, `.clr`) | [TERRAIN.md](FORMATS/TERRAIN.md) | `177/177` & `175/175` sectors (`100%`; `0.000 m` seam median) | 30 | 2 | 0 | 5 | Synthetic unit + proptest + `golden_maps` + Khronos + Blender |
| Object Placement (`z*.dat`, `z*.scl`) | [ZDAT.md](FORMATS/ZDAT.md) | `177/177` & `175/175` + `72,402/72,402` (`100%`) `GR*` grass + `z011102.scl` | 11 | 0 | 0 | 1 | Synthetic unit + proptest + `golden_maps` |
| Navigation Mesh (`NaviMeshData.nvi`) | [NVI.md](FORMATS/NVI.md) | `100%` exact EOF (`4,814` cells, `505,899` triangles) | 13 | 0 | 0 | 0 | Synthetic unit + proptest + `golden_maps` |
| Visual Effects (`Effect/*.bin`) | [EFFECTS.md](FORMATS/EFFECTS.md) | `100%` structural parse across `MeshEffects` (624 B), `BillEffect` (352 B), `DecalEffect` (256 B), `TailEffect` (932 B), `PartEffect` (6,820 B), `SkillEffect` (88 B), and `ContainEffect` (516 B). `MobEffect` (52 B) verified on five distinct samples. | 63 | 0 | 0 | 5 | Synthetic unit + proptest + `skill_effects` + `effect_tables` + `contain_effects` + `mob_effects` + `golden_effects_ui` + Khronos + Blender |
| UI, Icons, Strings, Audio | [UI.md](FORMATS/UI.md) | `100%` icon coverage (`17,325` / `15,978`), `strdef`, layouts, audio extraction | 6 | 1 | 0 | 1 | Synthetic unit + proptest + `golden_effects_ui` (icons, `strdef`, layouts); audio extraction not end-to-end tested |
| Runtime Pack (own format) | [RUNTIME-PACK.md](FORMATS/RUNTIME-PACK.md) | — | 0 | 0 | 0 | 0 | Pack tests in `aika-convert` |
| **Total** | **14 current pages** | **Varies by format (see each row)** | **361** | **9** | **30** | **19** | **Asset-free CI; manual Khronos/Blender checks; `real-assets` (`header12_suffix6_sl304` goldens current; `header12_suffix11_sl72` goldens await official client refresh)** |

The automated portion is the asset-free unit/integration suite. Khronos validation, Blender renders, and `real-assets` golden checks are manual or feature-gated and are not part of the default CI workflow. Audio extraction and inventory currently have no end-to-end automated test.
