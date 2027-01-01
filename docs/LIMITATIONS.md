# Known Limitations

Start here when an export looks different from the game or a field is missing. The notes distinguish exporter approximations from quirks observed in particular client files.

This document lists intentional export approximations and upstream client data quirks. Most documented binary fields are resolved to `[CONFIRMED]`, `[CONFIRMED-UNUSED]`, or `[OUT-OF-SCOPE]`; remaining open items are tagged `[HYPOTHESIS]` or `[UNKNOWN]` in the format documents (see [STATUS.md](STATUS.md) and [VERIFICATION.md](VERIFICATION.md)).

## Export Approximations

- **Terrain tile splatting (`.akm`)**: Core glTF 2.0 has no native two-layer per-cell tile splat shader. `aika-convert map` bakes the `128 × 128` `.akm` tile grid into a per-sector RGB PNG (`--tile-px <N>`, default `8` -> `1024 × 1024`, up to `32` -> `4096 × 4096`), compositing layer 1 via its `JT33`/`JT35` alpha channel, with `.clr` RGB565 lightmaps exported as `COLOR_0` vertex colors (`2×` clamped).
- **Procedural ground grass (`Objects\GR*.MS3`)**: `72,402 / 72,402` (`100.0%`) placed `GR*` instances in `z*.dat` resolve to `Texture/<stem>.jit` and are synthesized as shared double-sided crossed-quad (X-card) `MASK` meshes (`--no-grass` to omit). `9,925` remaining non-`GR*` meshless placeholders (`164` unique IDs, e.g. `efpartfirefly01.ms3`) are reported in `<sector>_objects.json`.
- **Visual effects (`Effect/*.bin`)**: `MeshEffects`, `BillEffect`, `DecalEffect`, `TailEffect`, `PartEffect`, `SkillEffect`, `ContainEffect`, and `MobEffect` have full-table JSON export paths for the fields currently decoded. Mesh and billboard geometry exports remain limited to resolved samples. Runtime UV scrolling, camera-facing billboarding, additive shader blending, and particle simulation cannot be represented natively in core glTF 2.0; see [extraction coverage](EXTRACTION-COVERAGE.md).
- **Raw BMP fallback in `.jit` loader**: The client texture manager accepts raw `"BM"` Windows BMP headers, but `0 / 24,172` `.jit` files across both official clients use BMP magic, so BMP decoding is intentionally omitted.

## Upstream Client Data Quirks

- **`Effect/STextures/S_AutoFishingBuff01.jit`**: `4,096`-byte file with corrupt `"JT3\0__CO1\0\0\0ting"` header shipped upstream; rejected cleanly via `JitError::CorruptHeader`.
- **Empty `.att` in Client B**: One `0`-byte `z01.att` file is skipped with a warning during audits.
- **Multi-part `.msh` bind-pose divergence**: Some multi-part characters (`CH01..CH05`, `MT03`, `MT06`, `PR03`, `MT41`) contain `.msh` parts exported in different 3ds Max bind poses; `aika-convert` preserves per-part IBMs via multiple glTF `skins` sharing one joint hierarchy.
- **Meshless player armor entries (`120` in `header12_suffix6_sl304`, `165` in `header12_suffix11_sl72`)**: `100%` of player armor items with a shipped `.msh` file resolve via `class_requirement` (`1..=59` across all 3 tiers) and slots `03/04/07/08`; the remaining entries are confirmed absent from disk (`6` intentionally invisible `mv = 99` helms, `48` unshipped `mv = 37/38` sets, and `66` numbered dev placeholders in `header12_suffix6_sl304`).
- **`Env/CData.bin` key coverage**: The client selects among nine region-specific EUC-KR keys. The toolkit's `BIN_KEY_3` is the BR key (index 6); the TK build (index 11) uses a different 75-byte key that is not currently shipped, so `bin_key_3` cannot decode the TK table as-is. No conversion command exposes the four protected tables yet.
- **`SkillEffect.bin` link audit**: The audit checks direct links to mesh, billboard, particle, skin, decal, tail and container rows. Tags outside that set count as unresolved. A resolved link says nothing about playback or the validity of a container's children; container children can target mesh, billboard, particle, skin, decal and tail rows. Both attachment arrays are exported as raw bytes. See [SkillEffect slots](FORMATS/EFFECTS.md).
- **Server-side/unresolved semantics**: Network channel flags (`SL.bin`) and server-only economy/rarity tiers (`ItemList`) are outside the scope of offline asset conversion. The `.att` bits `5`, `10`, and `11` have no client read located in the inspected decompilation; their labels are data-derived hypotheses. Bits `1` and `3` are client-read restrictions, but their semantic labels remain provisional.
