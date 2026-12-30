# Format Coverage & Verification Status

Summary of all supported asset formats, coverage across both official reference clients (`header12_suffix6_sl304` and `header12_suffix11_sl72`), documentation tag counts in `docs/FORMATS/*.md`, and automated test evidence.

## Format Matrix

| Format / Area | Spec | Client A / B Coverage | `[CONFIRMED]` | `[CONFIRMED-UNUSED]` | `[OUT-OF-SCOPE]` | Open (`[UNKNOWN]` / `[HYPOTHESIS]`) | Automated Evidence |
| :--- | :--- | :--- | ---: | ---: | ---: | ---: | :--- |
| Index / Legend | [README.md](FORMATS/README.md) | — | 1 | 1 | 1 | 0 | — |
| Textures (`.jit`: BC1/2/3/7, `JT45`, TGA) | [JIT.md](FORMATS/JIT.md) | `12,061/12,062` & `12,109/12,110` (`100%` valid; `1` corrupt `JT3\0`) | 14 | 0 | 0 | 0 | Synthetic unit + proptest + `golden_jit` + `golden_effects_ui` |
| Encrypted Tables (`.bin`) | [TABLE.md](FORMATS/TABLE.md) | `100%` checksum & round-trip across 12 tables | 92 | 2 | 5 | 0 | Synthetic unit + proptest + `golden_tables` |
| Static Meshes (`.MS3`) | [MS3.md](FORMATS/MS3.md) | `2,879/2,879` & `2,862/2,862` (`100%`) | 30 | 1 | 0 | 0 | Synthetic unit + proptest + `golden_ms3` + Khronos + Blender |
| Skeletons (`.bon`) | [BON.md](FORMATS/BON.md) | `152/152` & `154/154` (`100%`) | 4 | 0 | 0 | 0 | Synthetic unit + proptest + `golden_msh` |
| Skinned Meshes (`.msh`) | [MSH.md](FORMATS/MSH.md) | `5,937/5,937` & `5,951/5,951` (`100%`, `0` bind-pose errors) | 16 | 0 | 0 | 0 | Synthetic unit + proptest + `golden_msh` + Khronos + Blender |
| Character Assembly | [CHARACTER.md](FORMATS/CHARACTER.md) | `100%` of shipped player armor `.msh` (`96.97%` / `95.40%` incl. unshipped) | 5 | 0 | 0 | 0 | Synthetic unit + `golden_msh` + Blender |
| Animations (`.an2`, `An2Chunk`) | [AN2.md](FORMATS/AN2.md) | `3,247/3,247` & `3,259/3,259` loose + `100%` `An2Chunk` exact EOF | 30 | 0 | 0 | 0 | Synthetic unit + proptest + `golden_an2` + Khronos + Blender |
| Terrain (`.hgt`, `.akm`, `.att`, `.clr`) | [TERRAIN.md](FORMATS/TERRAIN.md) | `177/177` & `175/175` sectors (`100%`; `0.000 m` seam median) | 27 | 4 | 5 | 0 | Synthetic unit + proptest + `golden_maps` + Khronos + Blender |
| Object Placement (`z*.dat`, `z*.scl`) | [ZDAT.md](FORMATS/ZDAT.md) | `177/177` & `175/175` + `72,402/72,402` (`100%`) `GR*` grass + `z011102.scl` | 12 | 0 | 0 | 0 | Synthetic unit + proptest + `golden_maps` |
| Navigation Mesh (`NaviMeshData.nvi`) | [NVI.md](FORMATS/NVI.md) | `100%` exact EOF (`494,216` / `494,000+` triangles) | 13 | 0 | 0 | 0 | Synthetic unit + proptest + `golden_maps` |
| Visual Effects (`Effect/*.bin`) | [EFFECTS.md](FORMATS/EFFECTS.md) | `100%` structural parse across `MeshEffects` (624 B), `BillEffect` (352 B), `DecalEffect` (256 B), `TailEffect` (932 B), `PartEffect` (6,820 B), `SkillEffect` (88 B) | 28 | 0 | 0 | 0 | Synthetic unit + proptest + `golden_effects_ui` + Khronos + Blender |
| UI, Icons, Strings, Audio | [UI.md](FORMATS/UI.md) | `100%` icon coverage (`17,325` / `15,978`), `strdef`, layouts, audio extraction | 6 | 1 | 0 | 0 | Synthetic unit + proptest + `golden_effects_ui` |
| **Total** | **13 files** | **100% of valid supported assets** | **278** | **9** | **11** | **0** | **Asset-free CI + `real-assets` (`header12_suffix6_sl304` goldens current; `header12_suffix11_sl72` goldens await official client refresh)** |
