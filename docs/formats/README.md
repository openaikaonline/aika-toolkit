# Asset Format Specifications

All specifications are derived clean-room from binary inspection, client behavior verification, and cross-version validation. Every field is tagged `[CONFIRMED]`, `[CONFIRMED-UNUSED]`, or `[OUT-OF-SCOPE]`. See [../status.md](../status.md) and [../verification.md](../verification.md) for the full coverage matrix.

- [JoyImpact Textures (`.jit` — BC1/BC2/BC3/BC7/TGA)](jit.md)
- [Encrypted Binary Data Tables (`.bin`)](table.md)
- [Static Meshes (`.MS3`)](ms3.md)
- [Skeleton Hierarchy (`.bon`)](bon.md)
- [Skinned Meshes (`.msh`)](msh.md)
- [Character Assembly & Table Linking](character.md)
- [Skeletal Animations (`.an2`, `An2Chunk.bin`, `AniTable.bin`)](an2.md)
- [Terrain & Map Sectors (`.hgt`, `.akm`, `.att`, `.clr`, `Env/*Tile`)](terrain.md)
- [Sector Object Placement (`Env/z01XXYY.dat`)](zdat.md)
- [Global Navigation Mesh (`Env/NaviMeshData.nvi`)](nvi.md)
- [Visual Effects (`Effect/*.bin`, `JT30` BC7)](effects.md)
- [UI Assets, Icons, Strings & Audio Inventory (`UI/*`, `Sound/*`, `Shader/*`)](ui.md)
