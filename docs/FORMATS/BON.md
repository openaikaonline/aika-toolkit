# Skeleton Hierarchy Format (`.bon`)

A `.bon` file describes a skeleton hierarchy. This page covers its layout and explains how it relates to the bind pose and [skinned meshes](MSH.md).

This document specifies the binary layout of Aika Online skeleton hierarchy files (`<client>/Ani/*.bon`), implemented in `aika-formats::bon`.

Validated against **100%** of `.bon` files in both official clients:

- `header12_suffix6_sl304`: `152 / 152` OK (`0` failed), bone counts `2..156`.
- `header12_suffix11_sl72`: `154 / 154` OK (`0` failed), bone counts `2..156`.

---

## 1. Binary Layout `[CONFIRMED]`

A `.bon` file is a flat, unencrypted array of `N` fixed 8-byte records (`file_size == N * 8`):

| Offset (record) | Type | Field | Status | Notes |
| :--- | :--- | :--- | :--- | :--- |
| `0x00` | `i32` | `raw_parent_id` | `[CONFIRMED]` | Parent identifier exactly as stored (`0..N-1`), or root sentinel (`-1` or `-2`). The exported `parent_index` resolves this to an index in `0..N-1`, or `null` for roots. |
| `0x04` | `i32` | `bone_id` | `[CONFIRMED]` | Sequential bone identifier (`0..N-1`). |

---

## 2. Observed Hierarchy Edge Cases `[CONFIRMED]`

1. **Standard single-root skeletons (`149 / 152` in Client A; `151 / 154` in Client B)**: Bone `0` has `parent_id = -1` (or `-2`); all other bones `i > 0` reference a valid parent `0 <= parent_id < N` with no cycles.
2. **Self-parented root (`2` files in both clients: `MT07.bon`, `MT08.bon`)**: Bone `0` stores `(parent_id = 0, bone_id = 0)` instead of `(-1, 0)`. `aika-formats::bon` treats `parent_id == bone_id == i` as a root (`parent_index = None`) and sets `has_self_parent_root = true`.
3. **Multi-root skeleton (`1` file in both clients: `MT86.bon`, 80 bones)**: Both bone `0` (`(-2, 0)`) and bone `79` (`(-2, 79)`) are roots. `aika-convert` exports both root joints in glTF `scenes[0].nodes` under the same `skin.joints` list.
4. **Acyclicity**: Verified acyclic on `100%` of `.bon` files in both clients.

---

## 3. Bind Pose Source

`.bon` stores **topology only** (parent-child relationships, no transforms). Bind-pose bone transforms are recovered from the inverse bind matrices stored inside the `.msh` parts bound to that skeleton (see [MSH.md](MSH.md)).
