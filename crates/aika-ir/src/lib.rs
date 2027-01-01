//! Version-agnostic Intermediate Representation (IR) for Aika Online assets.
//!
//! Parsers in `aika-formats` decode version-specific binary structures into these
//! canonical IR types before `aika-convert` exports them to glTF 2.0, PNG, or JSON.

/// Decoded RGBA8 texture ready for PNG or glTF embedding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextureIr {
    /// Name of this asset or scene element.
    pub name: String,
    /// Texture width in pixels.
    pub width: u32,
    /// Texture height in pixels.
    pub height: u32,
    /// Decoded pixels as consecutive red, green, blue and alpha bytes.
    pub rgba8: Vec<u8>,
}

/// Alpha blending behavior for materials exported to glTF 2.0.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AlphaModeIr {
    /// Render the material without alpha blending.
    Opaque,
    /// Discard fragments whose alpha is below the cutoff.
    Mask {
        /// Alpha threshold used for the mask.
        cutoff: f32,
    },
    /// Blend fragments using their alpha values.
    Blend,
}

/// Canonical PBR material description for static and skinned meshes.
#[derive(Debug, Clone, PartialEq)]
pub struct MaterialIr {
    /// Name of this asset or scene element.
    pub name: String,
    /// RGBA multiplier applied to the base color.
    pub base_color_factor: [f32; 4],
    /// Index into the owning asset's texture list, or `None` for a flat placeholder.
    pub base_color_texture: Option<usize>,
    /// Alpha mode used when rendering this material.
    pub alpha_mode: AlphaModeIr,
    /// Whether both sides of each triangle are rendered.
    pub double_sided: bool,
    /// Original texture slot name if resolution failed (for honest reporting).
    pub unresolved_texture: Option<String>,
}

/// One draw-call primitive in glTF right-handed (`+Y` up) coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct MeshPrimitiveIr {
    /// Vertex positions in the primitive.
    pub positions: Vec<[f32; 3]>,
    /// Per-vertex normal vectors.
    pub normals: Vec<[f32; 3]>,
    /// Primary per-vertex texture coordinates.
    pub uvs: Vec<[f32; 2]>,
    /// Optional second set of per-vertex texture coordinates.
    pub uvs1: Option<Vec<[f32; 2]>>,
    /// Optional per-vertex RGBA colors, with eight bits per channel.
    pub colors_rgba8: Option<Vec<[u8; 4]>>,
    /// Indices forming the mesh triangles.
    pub indices: Vec<u32>,
    /// Index of the material used by this primitive.
    pub material_index: usize,
}

/// Static multi-primitive mesh ready for `.glb` export (`.MS3`).
#[derive(Debug, Clone, PartialEq)]
pub struct StaticMeshIr {
    /// Name of this asset or scene element.
    pub name: String,
    /// Mesh primitives that make up this asset.
    pub primitives: Vec<MeshPrimitiveIr>,
    /// Materials referenced by the mesh primitives.
    pub materials: Vec<MaterialIr>,
    /// Textures referenced by the materials.
    pub textures: Vec<TextureIr>,
}

/// Canonical bone node in right-handed glTF bind pose.
#[derive(Debug, Clone, PartialEq)]
pub struct BoneIr {
    /// Identifier of this bone.
    pub bone_id: i32,
    /// Name of this asset or scene element.
    pub name: String,
    /// Index of the parent bone, or `None` for a root.
    pub parent_index: Option<usize>,
    /// Translation relative to the parent bone.
    pub local_translation: [f32; 3],
    /// Rotation relative to the parent bone, as an XYZW quaternion.
    pub local_rotation_xyzw: [f32; 4],
    /// Scale relative to the parent bone.
    pub local_scale: [f32; 3],
    /// Column-major 4x4 inverse bind matrix in right-handed glTF coordinates.
    pub inverse_bind_matrix: [f32; 16],
}

/// One skinned draw-call primitive in glTF right-handed (`+Y` up) coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct SkinnedPrimitiveIr {
    /// Name of this asset or scene element.
    pub name: String,
    /// Vertex positions in the primitive.
    pub positions: Vec<[f32; 3]>,
    /// Per-vertex normal vectors.
    pub normals: Vec<[f32; 3]>,
    /// Primary per-vertex texture coordinates.
    pub uvs: Vec<[f32; 2]>,
    /// Indices into `SkinnedCharacterIr::bones`.
    pub joints: Vec<[u16; 4]>,
    /// Normalized skinning weights summing to `1.0`.
    pub weights: Vec<[f32; 4]>,
    /// Indices forming the mesh triangles.
    pub indices: Vec<u32>,
    /// Index of the material used by this primitive.
    pub material_index: usize,
    /// Optional per-part inverse bind matrices (one per bone in `SkinnedCharacterIr::bones`),
    /// populated only when a multi-part `.msh` was authored in a bind pose that diverges
    /// from the unified skeleton's bind matrices.
    pub inverse_bind_matrices: Option<Vec<[f32; 16]>>,
}

/// Assembled skinned character/mob/equipment ready for glTF 2.0 `.glb` export.
#[derive(Debug, Clone, PartialEq)]
pub struct SkinnedCharacterIr {
    /// Name of this asset or scene element.
    pub name: String,
    /// Bones that make up the skeleton.
    pub bones: Vec<BoneIr>,
    /// Mesh primitives that make up this asset.
    pub primitives: Vec<SkinnedPrimitiveIr>,
    /// Materials referenced by the mesh primitives.
    pub materials: Vec<MaterialIr>,
    /// Textures referenced by the materials.
    pub textures: Vec<TextureIr>,
    /// Animation clips associated with the character.
    pub animations: Vec<AnimationClipIr>,
}

/// Animation event marker extracted from `.an2` headers (`0x14..0x3C`, 5 bytes/event).
#[derive(Debug, Clone, PartialEq)]
pub struct AnimationEventIr {
    /// Source frame index of the event.
    pub frame: u32,
    /// Event time in seconds.
    pub time_sec: f32,
    /// Flags stored for this event.
    pub flags: u8,
}

/// Weapon-trail window extracted from `.an2` headers (`0x3C..0x4C`, 4 bytes/slot).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnimationTrailWindowIr {
    /// Index of the trail-window slot in the source header.
    pub slot: u8,
    /// Start frame of the first trail.
    pub trail0_start: u8,
    /// Start frame of the second trail.
    pub trail1_start: u8,
    /// End frame of the first trail.
    pub trail0_end: u8,
    /// End frame of the second trail.
    pub trail1_end: u8,
}

/// Per-bone animation track in right-handed glTF local-to-parent space.
#[derive(Debug, Clone, PartialEq)]
pub struct BoneChannelIr {
    /// Index of the bone animated by this channel.
    pub bone_index: usize,
    /// Per-frame translations relative to the parent bone.
    pub translations: Vec<[f32; 3]>,
    /// Per-frame rotations as XYZW quaternions.
    pub rotations_xyzw: Vec<[f32; 4]>,
    /// Optional per-frame scales.
    pub scales: Option<Vec<[f32; 3]>>,
}

/// Ready-to-export glTF 2.0 animation clip (converted to RH local-to-parent space).
#[derive(Debug, Clone, PartialEq)]
pub struct AnimationClipIr {
    /// Name of this asset or scene element.
    pub name: String,
    /// Source animation filename without its extension.
    pub source_stem: String,
    /// Animation format version read from the source.
    pub source_version: u32,
    /// Playback rate in frames per second.
    pub fps: f32,
    /// Sample times in seconds.
    pub timestamps: Vec<f32>,
    /// Per-bone animation channels.
    pub channels: Vec<BoneChannelIr>,
    /// Events extracted from the animation header.
    pub events: Vec<AnimationEventIr>,
    /// Weapon-trail windows extracted from the animation header.
    pub trail_windows: Vec<AnimationTrailWindowIr>,
}

/// Canonical 3D vertex for skinned meshes (`.msh`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VertexIr {
    /// Vertex position.
    pub position: [f32; 3],
    /// Vertex normal vector.
    pub normal: [f32; 3],
    /// Vertex texture coordinates.
    pub uv: [f32; 2],
    /// Bone indices influencing this vertex.
    pub joint_indices: [u8; 4],
    /// Skinning weights corresponding to the joint indices.
    pub joint_weights: [f32; 4],
}

/// Canonical skinned mesh (`.msh`).
#[derive(Debug, Clone, PartialEq)]
pub struct MeshIr {
    /// Name of this asset or scene element.
    pub name: String,
    /// Optional source part slot.
    pub part_slot: Option<u32>,
    /// Vertices in this mesh.
    pub vertices: Vec<VertexIr>,
    /// Indices forming the mesh triangles.
    pub indices: Vec<u16>,
    /// Bone identifiers referenced by the mesh.
    pub bone_ids: Vec<i32>,
    /// Inverse bind matrices associated with the mesh bones.
    pub inverse_bind_matrices: Vec<[[f32; 4]; 4]>,
    /// Source texture names referenced by the mesh.
    pub textures: Vec<String>,
}

/// Single bone relationship from `.bon`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BoneNodeIr {
    /// Identifier of this bone.
    pub bone_id: i32,
    /// Identifier of the parent bone.
    pub parent_id: i32,
}

/// Skeleton hierarchy (`.bon`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkeletonIr {
    /// Name of this asset or scene element.
    pub name: String,
    /// Bones that make up the skeleton.
    pub bones: Vec<BoneNodeIr>,
}

/// Single bone transform sample inside an animation frame (`.an2` v2 or v3).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoneKeyframeIr {
    /// Scale along each axis.
    pub scale: [f32; 3],
    /// Translation along each axis.
    pub translation: [f32; 3],
    /// Rotation represented as an XYZW quaternion.
    pub rotation_xyzw: [f32; 4],
}

/// Skeletal animation clip (`.an2`).
#[derive(Debug, Clone, PartialEq)]
pub struct AnimationIr {
    /// Name of the animation clip.
    pub name: String,
    /// Animation format version read from the source.
    pub source_version: u32,
    /// Number of animation frames.
    pub num_frames: u32,
    /// Number of bones per frame.
    pub num_bones: u32,
    /// Frame-major (`num_frames * num_bones`) transforms.
    pub tracks: Vec<BoneKeyframeIr>,
}

/// Version-agnostic terrain sector data (`.hgt` / `.akm` / `.att` / `.clr`).
#[derive(Debug, Clone, PartialEq)]
pub struct TerrainIr {
    /// Sector coordinate along the X axis.
    pub sector_x: u8,
    /// Sector coordinate along the Y axis.
    pub sector_y: u8,
    /// Number of height samples along one grid dimension.
    pub grid_dim: usize,
    /// Size of the terrain sector in world units.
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
    /// Source identifier of the placed mesh.
    pub mesh_id: u32,
    /// Resolved mesh name, if available.
    pub mesh_name: Option<String>,
    /// Translation along each axis.
    pub translation: [f32; 3],
    /// Rotation represented as an XYZW quaternion.
    pub rotation_xyzw: [f32; 4],
    /// Scale along each axis.
    pub scale: [f32; 3],
}

/// Navigation mesh for a sector (`NaviMeshData.nvi`), converted to RH glTF space (`+Y` up).
#[derive(Debug, Clone, PartialEq)]
pub struct NavMeshIr {
    /// Sector coordinate along the X axis.
    pub sector_x: u32,
    /// Sector coordinate along the Y axis.
    pub sector_y: u32,
    /// Navigation mesh vertex positions.
    pub vertices: Vec<[f32; 3]>,
    /// Indices forming the mesh triangles.
    pub indices: Vec<u32>,
}

/// One scene node in a multi-mesh glTF 2.0 scene (supports instancing via `mesh_index`).
#[derive(Debug, Clone, PartialEq)]
pub struct SceneNodeIr {
    /// Name of the scene node.
    pub name: String,
    /// Index of the mesh instanced by this node.
    pub mesh_index: usize,
    /// Translation along each axis.
    pub translation: [f32; 3],
    /// Rotation represented as an XYZW quaternion.
    pub rotation_xyzw: [f32; 4],
    /// Scale along each axis.
    pub scale: [f32; 3],
}

/// Multi-mesh glTF 2.0 scene (terrain + instanced static objects) ready for `.glb` export.
#[derive(Debug, Clone, PartialEq)]
pub struct SceneIr {
    /// Name of the scene.
    pub name: String,
    /// Named meshes and their primitives.
    pub meshes: Vec<(String, Vec<MeshPrimitiveIr>)>,
    /// Scene nodes that reference the meshes.
    pub nodes: Vec<SceneNodeIr>,
    /// Materials referenced by the scene meshes.
    pub materials: Vec<MaterialIr>,
    /// Textures referenced by the scene materials.
    pub textures: Vec<TextureIr>,
}
