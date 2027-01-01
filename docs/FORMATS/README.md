# Asset Format Specifications

All specifications are derived clean-room from binary inspection, client behavior verification, and cross-version validation. Fields are tagged `[CONFIRMED]`, `[CONFIRMED-UNUSED]`, `[OUT-OF-SCOPE]`, `[HYPOTHESIS]`, or `[UNKNOWN]`. See [../STATUS.md](../STATUS.md) and [../VERIFICATION.md](../VERIFICATION.md) for the full coverage matrix.

- [Field Audit — every struct and every Aika-sourced field](FIELD-AUDIT.md)

- [JoyImpact Textures (`.jit` — BC1/BC2/BC3/BC7/TGA)](JIT.md)
- [Encrypted Binary Data Tables (`.bin`)](TABLE.md)
- [Static Meshes (`.MS3`)](MS3.md)
- [Skeleton Hierarchy (`.bon`)](BON.md)
- [Skinned Meshes (`.msh`)](MSH.md)
- [Character Assembly & Table Linking](CHARACTER.md)
- [Skeletal Animations (`.an2`, `An2Chunk.bin`, `AniTable.bin`)](AN2.md)
- [Terrain & Map Sectors (`.hgt`, `.akm`, `.att`, `.clr`, `Env/*Tile`)](TERRAIN.md)
- [Sector Object Placement (`Env/z01XXYY.dat`)](ZDAT.md)
- [Global Navigation Mesh (`Env/NaviMeshData.nvi`)](NVI.md)
- [Visual Effects (`Effect/*.bin`, `JT30` BC7)](EFFECTS.md)
- [UI Assets, Icons, Strings & Audio Inventory (`UI/*`, `Sound/*`, `Shader/*`)](UI.md)
