# Research Credits & Format References

This page credits the community work that helped inform the project. For the toolkit’s own findings, begin with the [format index](FORMATS/README.md).

All code in `aika-toolkit` is a clean-room Rust implementation written from binary format specifications and validated directly against real client files. No source code is copied from third-party tools.

We gratefully acknowledge the public community research and open-source tools whose format documentation and prior investigations helped formulate initial hypotheses (subsequently audited and corrected against official client binaries):

- **Community `.bin` Table & Cipher Research**: public documentation and open-source utilities such as `lemestwo/Aika-Utils` (`BinDecrypt`, `BinEncrypt`, `BinToJson`) and Delphi table editors (`BinParser`, `ItemListEditor`, `SkillDataEditor`, `SetItemEditor`) for early documentation of positional `.bin` ciphers (`BinKey1`/`BinKey2`/`BinKey3`, `mod 5`, `MN`, `curse`) and table field layouts.
- **Community `.msh` Research**: public mesh viewer projects (such as `Mesh Viewer`) for early notes on Direct3D 9 skinned mesh headers and bone matrix layouts (with FVF strides, skinning weight order, UV orientation (no V-flip), and 2-byte trailing flags independently verified against official client files).
- **Community `.jit` & Icon Atlas Research**: public `jit2png` / icon atlas notes documenting the `JT31`/`JT33`/`JT35` 12-byte header structure and highlighting `JT20` and non-linear `ItemIcons` atlas segments.
- **Open Standards & Specifications**: Microsoft Direct3D 9 / DDS (`BC1`/`BC2`/`BC3`/`DX10`) specifications, Truevision TGA 2.0 specification, Khronos glTF 2.0 specification, and NIST FIPS 180-4 (SHA-256).
