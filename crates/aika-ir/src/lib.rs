//! Version-agnostic Intermediate Representation (IR) for Aika Online assets.
//!
//! Parsers in `aika-formats` decode version-specific binary structures into these
//! canonical IR types before `aika-convert` exports them to glTF 2.0, PNG, or JSON.

/// Decoded RGBA8 or compressed texture ready for PNG/glTF export.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextureIr {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub rgba8: Vec<u8>,
}

/// Canonical 3D vertex in right-handed/glTF-ready or engine-neutral space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VertexIr {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub joint_indices: [u8; 4],
    pub joint_weights: [f32; 4],
}

/// Canonical mesh (skinned `.msh` or static `.MS3`).
#[derive(Debug, Clone, PartialEq)]
pub struct MeshIr {
    pub name: String,
    pub part_slot: Option<u32>,
    pub vertices: Vec<VertexIr>,
    pub indices: Vec<u16>,
    pub bone_ids: Vec<i32>,
    pub inverse_bind_matrices: Vec<[[f32; 4]; 4]>,
    pub textures: Vec<String>,
}

/// Single bone relationship from `.bon`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BoneNodeIr {
    pub bone_id: i32,
    pub parent_id: i32,
}

/// Skeleton hierarchy (`.bon`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkeletonIr {
    pub name: String,
    pub bones: Vec<BoneNodeIr>,
}

/// Single bone transform sample inside an animation frame (`.an2` v2 or v3).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoneKeyframeIr {
    pub scale: [f32; 3],
    pub translation: [f32; 3],
    pub rotation_xyzw: [f32; 4],
}

/// Skeletal animation clip (`.an2`).
#[derive(Debug, Clone, PartialEq)]
pub struct AnimationIr {
    pub name: String,
    pub source_version: u32,
    pub num_frames: u32,
    pub num_bones: u32,
    /// Frame-major (`num_frames * num_bones`) transforms.
    pub tracks: Vec<BoneKeyframeIr>,
}
