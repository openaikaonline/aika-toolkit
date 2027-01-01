# Asset format specifications

Use this index to find the format behind an exported asset. Each page describes the observations and implementation known for that format; a successful parse does not establish the meaning of every field.

## Choose a format

| Area | Reference |
| --- | --- |
| Textures and images | [JoyImpact textures (`.jit`)](JIT.md) |
| Game data | [Binary tables (`.bin`)](TABLE.md) |
| Models | [Static meshes (`.MS3`)](MS3.md) · [Skinned meshes (`.msh`)](MSH.md) · [Skeletons (`.bon`)](BON.md) |
| Characters and motion | [Character assembly](CHARACTER.md) · [Animation (`.an2`)](AN2.md) |
| World | [Terrain and sectors](TERRAIN.md) · [Object placement](ZDAT.md) · [Navigation mesh](NVI.md) |
| Presentation | [Effects](EFFECTS.md) · [UI, icons, strings, and audio](UI.md) |
| Toolkit output | [Runtime asset pack](RUNTIME-PACK.md) |

## Reading the evidence

The pages distinguish `[CONFIRMED]` findings, `[CONFIRMED-UNUSED]` fields, `[OUT-OF-SCOPE]` material, and `[HYPOTHESIS]` or `[UNKNOWN]` observations. Results are scoped to the samples and client versions examined. The [field audit](FIELD-AUDIT.md) is a historical snapshot; check the current format pages and [extraction coverage](../EXTRACTION-COVERAGE.md) for later changes.

[Documentation home](../INDEX.md) · [Known limitations](../LIMITATIONS.md) · [Verification](../VERIFICATION.md)
