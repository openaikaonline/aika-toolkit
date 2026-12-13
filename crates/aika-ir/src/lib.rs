//! Version-agnostic Intermediate Representation (IR) for Aika Online assets.
//!
//! Parsers in `aika-formats` decode version-specific binary structures into these
//! canonical IR types before `aika-convert` exports them to glTF 2.0, PNG, or JSON.

/// Decoded RGBA8 texture ready for PNG or glTF embedding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextureIr {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub rgba8: Vec<u8>,
}

/// Alpha blending behavior for materials exported to glTF 2.0.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AlphaModeIr {
    Opaque,
    Mask { cutoff: f32 },
    Blend,
}

/// Canonical PBR material description for static and skinned meshes.
#[derive(Debug, Clone, PartialEq)]
pub struct MaterialIr {
    pub name: String,
    pub base_color_factor: [f32; 4],
    /// Index into `StaticMeshIr::textures`, or `None` for flat placeholder materials.
    pub base_color_texture: Option<usize>,
    pub alpha_mode: AlphaModeIr,
    pub double_sided: bool,
    /// Original texture slot name if resolution failed (for honest reporting).
    pub unresolved_texture: Option<String>,
}

/// One draw-call primitive in glTF right-handed (`+Y` up) coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct MeshPrimitiveIr {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub uvs1: Option<Vec<[f32; 2]>>,
    pub colors_rgba8: Option<Vec<[u8; 4]>>,
    pub indices: Vec<u32>,
    pub material_index: usize,
}

/// Static multi-primitive mesh ready for `.glb` export (`.MS3`).
#[derive(Debug, Clone, PartialEq)]
pub struct StaticMeshIr {
    pub name: String,
    pub primitives: Vec<MeshPrimitiveIr>,
    pub materials: Vec<MaterialIr>,
    pub textures: Vec<TextureIr>,
}

/// Canonical bone node in right-handed glTF bind pose.
#[derive(Debug, Clone, PartialEq)]
pub struct BoneIr {
    pub bone_id: i32,
    pub name: String,
    pub parent_index: Option<usize>,
    pub local_translation: [f32; 3],
    pub local_rotation_xyzw: [f32; 4],
    pub local_scale: [f32; 3],
    /// Column-major 4x4 inverse bind matrix in right-handed glTF coordinates.
    pub inverse_bind_matrix: [f32; 16],
}

/// One skinned draw-call primitive in glTF right-handed (`+Y` up) coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct SkinnedPrimitiveIr {
    pub name: String,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    /// Indices into `SkinnedCharacterIr::bones`.
    pub joints: Vec<[u16; 4]>,
    /// Normalized skinning weights summing to `1.0`.
    pub weights: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
    pub material_index: usize,
    /// Optional per-part inverse bind matrices (one per bone in `SkinnedCharacterIr::bones`),
    /// populated only when a multi-part `.msh` was authored in a bind pose that diverges
    /// from the unified skeleton's bind matrices.
    pub inverse_bind_matrices: Option<Vec<[f32; 16]>>,
}

/// Assembled skinned character/mob/equipment ready for glTF 2.0 `.glb` export.
#[derive(Debug, Clone, PartialEq)]
pub struct SkinnedCharacterIr {
    pub name: String,
    pub bones: Vec<BoneIr>,
    pub primitives: Vec<SkinnedPrimitiveIr>,
    pub materials: Vec<MaterialIr>,
    pub textures: Vec<TextureIr>,
    pub animations: Vec<AnimationClipIr>,
}

/// Animation event marker extracted from `.an2` headers (`0x14..0x3C`, 5 bytes/event).
#[derive(Debug, Clone, PartialEq)]
pub struct AnimationEventIr {
    pub frame: u32,
    pub time_sec: f32,
    pub flags: u8,
}

/// Weapon-trail window extracted from `.an2` headers (`0x3C..0x4C`, 4 bytes/slot).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnimationTrailWindowIr {
    pub slot: u8,
    pub trail0_start: u8,
    pub trail1_start: u8,
    pub trail0_end: u8,
    pub trail1_end: u8,
}

/// Per-bone animation track in right-handed glTF local-to-parent space.
#[derive(Debug, Clone, PartialEq)]
pub struct BoneChannelIr {
    pub bone_index: usize,
    pub translations: Vec<[f32; 3]>,
    pub rotations_xyzw: Vec<[f32; 4]>,
    pub scales: Option<Vec<[f32; 3]>>,
}

/// Ready-to-export glTF 2.0 animation clip (converted to RH local-to-parent space).
#[derive(Debug, Clone, PartialEq)]
pub struct AnimationClipIr {
    pub name: String,
    pub source_stem: String,
    pub source_version: u32,
    pub fps: f32,
    pub timestamps: Vec<f32>,
    pub channels: Vec<BoneChannelIr>,
    pub events: Vec<AnimationEventIr>,
    pub trail_windows: Vec<AnimationTrailWindowIr>,
}

/// Canonical 3D vertex for skinned meshes (`.msh`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VertexIr {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub joint_indices: [u8; 4],
    pub joint_weights: [f32; 4],
}

/// Canonical skinned mesh (`.msh`).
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

/// Version-agnostic terrain sector data (`.hgt` / `.akm` / `.att` / `.clr`).
#[derive(Debug, Clone, PartialEq)]
pub struct TerrainIr {
    pub sector_x: u8,
    pub sector_y: u8,
    pub grid_dim: usize,
    pub world_size: f32,
    /// Row-major (`row = Z`, `col = X`) heights in world units (`+Y` up).
    pub heights_y: Vec<f32>,
    /// Optional row-major RGB8 vertex/ground colors decoded from `.clr`.
    pub colors_rgb8: Option<Vec<[u8; 3]>>,
    /// Optional row-major `256x256` cell attribute bitmasks from `.att`.
    pub attributes: Option<Vec<u16>>,
}

/// One placed static object instance in a map sector (`z*.dat`), converted to RH glTF space.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedObjectIr {
    pub mesh_id: u32,
    pub mesh_name: Option<String>,
    pub translation: [f32; 3],
    pub rotation_xyzw: [f32; 4],
    pub scale: [f32; 3],
}

/// Navigation mesh for a sector (`NaviMeshData.nvi`), converted to RH glTF space (`+Y` up).
#[derive(Debug, Clone, PartialEq)]
pub struct NavMeshIr {
    pub sector_x: u32,
    pub sector_y: u32,
    pub vertices: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
}

/// One scene node in a multi-mesh glTF 2.0 scene (supports instancing via `mesh_index`).
#[derive(Debug, Clone, PartialEq)]
pub struct SceneNodeIr {
    pub name: String,
    pub mesh_index: usize,
    pub translation: [f32; 3],
    pub rotation_xyzw: [f32; 4],
    pub scale: [f32; 3],
}

/// Multi-mesh glTF 2.0 scene (terrain + instanced static objects) ready for `.glb` export.
#[derive(Debug, Clone, PartialEq)]
pub struct SceneIr {
    pub name: String,
    pub meshes: Vec<(String, Vec<MeshPrimitiveIr>)>,
    pub nodes: Vec<SceneNodeIr>,
    pub materials: Vec<MaterialIr>,
    pub textures: Vec<TextureIr>,
}
