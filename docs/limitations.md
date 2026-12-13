# Known Limitations

This document lists intentional export approximations and upstream client data quirks at the close of Phase 1. All Phase 1 binary format fields have been resolved to `[CONFIRMED]`, `[CONFIRMED-UNUSED]`, or `[OUT-OF-SCOPE]` (see [status.md](status.md) and [verification.md](verification.md)).

## Export Approximations
- **Terrain tile splatting (`.akm`)**: Core glTF 2.0 has no native two-layer per-cell tile splat shader. `aika-convert map` bakes the `128 × 128` `.akm` tile grid into a per-sector RGB PNG (`--tile-px <N>`, default `8` -> `1024 × 1024`, up to `32` -> `4096 × 4096`), compositing layer 1 via its `JT33`/`JT35` alpha channel, with `.clr` RGB565 lightmaps exported as `COLOR_0` vertex colors (`2×` clamped).
- **Procedural ground grass (`Objects\GR*.MS3`)**: `72,402 / 72,402` (`100.0%`) placed `GR*` instances in `z*.dat` resolve to `Texture/<stem>.jit` and are synthesized as shared double-sided crossed-quad (X-card) `MASK` meshes (`--no-grass` to omit). `9,925` remaining non-`GR*` meshless placeholders (`164` unique IDs, e.g. `efpartfirefly01.ms3`) are reported in `<sector>_objects.json`.
- **Visual effects (`Effect/*.bin`)**: `MeshEffects.bin` (`624` B), `BillEffect.bin` (`352` B), `DecalEffect.bin` (`256` B), `TailEffect.bin` (`932` B), and `PartEffect.bin` (`6,820` B) are all decoded completely into structured JSON (headers, tracks, and keyframe curves). `MeshEffects` and `BillEffect` also export `.glb` geometry/quads with textures and alpha modes, while runtime UV scrolling, camera-facing billboarding, additive shader blending, and particle simulation cannot be represented natively in core glTF 2.0.
- **Raw BMP fallback in `.jit` loader**: The client texture manager accepts raw `"BM"` Windows BMP headers, but `0 / 24,172` `.jit` files across both official clients use BMP magic, so BMP decoding is intentionally omitted.

## Upstream Client Data Quirks
- **`Effect/STextures/S_AutoFishingBuff01.jit`**: `4,096`-byte file with corrupt `"JT3\0__CO1\0\0\0ting"` header shipped upstream; rejected cleanly via `JitError::CorruptHeader`.
- **Empty `.att` in Client B**: One `0`-byte `z01.att` file is skipped with a warning during audits.
- **Multi-part `.msh` bind-pose divergence**: Some multi-part characters (`CH01..CH05`, `MT03`, `MT06`, `PR03`, `MT41`) contain `.msh` parts exported in different 3ds Max bind poses; `aika-convert` preserves per-part IBMs via multiple glTF `skins` sharing one joint hierarchy.
- **Meshless player armor entries (`120` in `header12_suffix6_sl304`, `165` in `header12_suffix11_sl72`)**: `100%` of player armor items with a shipped `.msh` file resolve via `class_mask` (`1..=59` across all 3 tiers) and slots `03/04/07/08`; the remaining entries are confirmed absent from disk (`6` intentionally invisible `mv = 99` helms, `48` unshipped `mv = 37/38` sets, and `66` numbered dev placeholders in `header12_suffix6_sl304`).
- **Unresolved `SkillEffect.bin` links (`134 / 3,997` = `3.4%`)**: Reference effect IDs outside active `MeshEffects`/`BillEffect`/`PartEffect` slots (removed or unshipped skills/effects); reported honestly in audits.
- **Server-side `[OUT-OF-SCOPE]` semantics**: Network channel flags (`SL.bin`), server-only economy/rarity tiers (`ItemList`), and server-side PvP/war zone bits in `.att` (`1, 3, 5, 10, 11`) are outside Phase 1 asset conversion scope.
