//! Engine-independent skeletal character model.
//!
//! A model is a small bone hierarchy. Every bone owns the geometry that moves
//! with it ("rigid skinning": each vertex belongs to exactly one bone), which
//! is how Blockbench models work and keeps the renderer simple: one mesh per
//! bone, animated by bone rotations only.
//!
//! Units are Blockbench units (16 per block). Coordinates: +Y up, the model
//! faces −Z (same as the game camera).

use crate::animation::Animation;
use crate::math::Vec3;

/// Triangle geometry of one bone, in bone-local space (relative to the
/// bone's pivot, rest pose).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BoneMesh {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// Texture coordinates in `0..=1`, `v` growing downwards.
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
}

impl BoneMesh {
    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }
}

/// One bone (Blockbench group).
#[derive(Clone, Debug, PartialEq)]
pub struct Bone {
    pub name: String,
    /// Index of the parent bone; bones are stored parents-first.
    pub parent: Option<usize>,
    /// Rotation pivot in model space.
    pub pivot: Vec3,
    /// Rest rotation, Blockbench Euler degrees (order ZYX).
    pub rest_rotation: Vec3,
    pub mesh: BoneMesh,
}

impl Bone {
    /// Translation of this bone relative to its parent's pivot.
    pub fn offset_from_parent(&self, bones: &[Bone]) -> Vec3 {
        let parent = self.parent.map_or([0.0; 3], |p| bones[p].pivot);
        crate::math::sub(self.pivot, parent)
    }
}

/// Embedded RGBA texture as an encoded PNG file.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelTexture {
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// A complete animated character model.
#[derive(Clone, Debug, PartialEq)]
pub struct CharacterModel {
    pub bones: Vec<Bone>,
    pub animations: Vec<Animation>,
    pub texture: Option<ModelTexture>,
    /// Rest-pose bounds of all geometry, model space.
    pub bounds_min: Vec3,
    pub bounds_max: Vec3,
}

impl CharacterModel {
    pub fn bone_index(&self, name: &str) -> Option<usize> {
        self.bones.iter().position(|b| b.name == name)
    }

    pub fn animation_index(&self, name: &str) -> Option<usize> {
        self.animations.iter().position(|a| a.name == name)
    }

    pub fn height(&self) -> f32 {
        self.bounds_max[1] - self.bounds_min[1]
    }
}
