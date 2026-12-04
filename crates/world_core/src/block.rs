//! Block identity, geometry shape and render properties.
//!
//! A block *type* is described once by a [`BlockDefinition`] stored in the
//! [`crate::registry::BlockRegistry`]; the world itself only stores compact
//! [`BlockId`]s (never one ECS entity per block).

use std::fmt;

use crate::face::BlockFace;

/// Compact runtime id of a block type. `BlockId::AIR` (0) is always "empty".
///
/// Runtime ids are assigned by registration order and are **not** stable
/// across game versions; saves must store [`BlockKey`]s (palette) instead.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BlockId(pub u16);

impl BlockId {
    pub const AIR: BlockId = BlockId(0);

    #[inline]
    pub const fn is_air(self) -> bool {
        self.0 == 0
    }

    #[inline]
    pub const fn index(self) -> usize {
        self.0 as usize
    }
}

/// Stable, namespaced block identifier, e.g. `wildermyst:grass_soil`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BlockKey(String);

/// Why a string is not a valid [`BlockKey`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BlockKeyError {
    MissingNamespace,
    EmptyPart,
    InvalidCharacter(char),
}

impl fmt::Display for BlockKeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BlockKeyError::MissingNamespace => write!(f, "block key must look like `namespace:name`"),
            BlockKeyError::EmptyPart => write!(f, "block key namespace and name must not be empty"),
            BlockKeyError::InvalidCharacter(c) => {
                write!(f, "invalid character {c:?} in block key (allowed: a-z, 0-9, `_`)")
            }
        }
    }
}

impl std::error::Error for BlockKeyError {}

impl BlockKey {
    /// Parses `namespace:name` where both parts use `[a-z0-9_]`.
    pub fn new(key: impl Into<String>) -> Result<Self, BlockKeyError> {
        let key = key.into();
        let (namespace, name) = key.split_once(':').ok_or(BlockKeyError::MissingNamespace)?;
        if namespace.is_empty() || name.is_empty() {
            return Err(BlockKeyError::EmptyPart);
        }
        for c in namespace.chars().chain(name.chars()) {
            if !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') {
                return Err(BlockKeyError::InvalidCharacter(c));
            }
        }
        Ok(BlockKey(key))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn namespace(&self) -> &str {
        self.0.split_once(':').map_or("", |(ns, _)| ns)
    }

    pub fn name(&self) -> &str {
        self.0.split_once(':').map_or("", |(_, n)| n)
    }
}

impl fmt::Display for BlockKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Which half of the cell a half-block occupies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VerticalHalf {
    Bottom,
    Top,
}

/// Geometric shape of a block inside its unit cell.
///
/// The world stays strictly cubic: every shape is an axis-aligned part of the
/// cell. Stairs and decorative slopes will be added as further variants.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BlockShape {
    /// Nothing to render or collide with (air).
    Empty,
    /// Full 1×1×1 cube.
    Full,
    /// Half-height block (slab).
    Slab(VerticalHalf),
    /// Two crossed vertical quads inside the cell (grass, flowers). Never
    /// touches the cell boundary, so it neither hides nor is hidden by
    /// neighbours.
    Cross,
}

/// Axis-aligned box in cell-local coordinates (`0.0..=1.0`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CellBox {
    pub min: [f32; 3],
    pub max: [f32; 3],
}

impl CellBox {
    pub const UNIT: CellBox = CellBox { min: [0.0; 3], max: [1.0; 3] };
}

impl BlockShape {
    /// Bounding box of the shape inside its cell, `None` for [`BlockShape::Empty`].
    pub const fn cell_box(self) -> Option<CellBox> {
        match self {
            BlockShape::Empty => None,
            BlockShape::Full => Some(CellBox::UNIT),
            BlockShape::Slab(VerticalHalf::Bottom) => {
                Some(CellBox { min: [0.0, 0.0, 0.0], max: [1.0, 0.5, 1.0] })
            }
            BlockShape::Slab(VerticalHalf::Top) => {
                Some(CellBox { min: [0.0, 0.5, 0.0], max: [1.0, 1.0, 1.0] })
            }
            BlockShape::Cross => Some(CellBox { min: [0.15, 0.0, 0.15], max: [0.85, 0.8, 0.85] }),
        }
    }

    /// Whether the shape lies on the cell boundary at `face`
    /// (only such faces can be hidden by a neighbour).
    pub fn touches_boundary(self, face: BlockFace) -> bool {
        let Some(b) = self.cell_box() else {
            return false;
        };
        if self == BlockShape::Cross {
            return false;
        }
        match face {
            BlockFace::PosX => b.max[0] >= 1.0,
            BlockFace::NegX => b.min[0] <= 0.0,
            BlockFace::PosY => b.max[1] >= 1.0,
            BlockFace::NegY => b.min[1] <= 0.0,
            BlockFace::PosZ => b.max[2] >= 1.0,
            BlockFace::NegZ => b.min[2] <= 0.0,
        }
    }

    /// Whether the shape completely covers the cell side `face`,
    /// i.e. it hides the adjacent face of the neighbouring block.
    pub fn covers_face(self, face: BlockFace) -> bool {
        match self {
            BlockShape::Empty | BlockShape::Cross => false,
            BlockShape::Full => true,
            BlockShape::Slab(VerticalHalf::Bottom) => face == BlockFace::NegY,
            BlockShape::Slab(VerticalHalf::Top) => face == BlockFace::PosY,
        }
    }
}

/// How a block is rendered; drives culling and render-pass selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RenderLayer {
    /// Solid, hides neighbouring faces.
    Opaque,
    /// Alpha-tested (leaves, grass tufts) — does not hide neighbours.
    Cutout,
    /// Blended (water, ice, glass) — does not hide neighbours.
    Translucent,
}

/// Index of a texture tile in the block texture set (atlas tile or array layer).
/// Resolved by the renderer; the core never knows about GPU resources.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TextureSlot(pub u16);

/// Texture per face of a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockFaceTextures([TextureSlot; 6]);

impl BlockFaceTextures {
    /// Same texture on all six faces.
    pub const fn uniform(slot: TextureSlot) -> Self {
        BlockFaceTextures([slot; 6])
    }

    /// Classic "top / sides / bottom" layout (e.g. grass-covered soil).
    pub const fn top_side_bottom(top: TextureSlot, side: TextureSlot, bottom: TextureSlot) -> Self {
        let mut faces = [side; 6];
        faces[BlockFace::PosY.index()] = top;
        faces[BlockFace::NegY.index()] = bottom;
        BlockFaceTextures(faces)
    }

    #[inline]
    pub const fn get(&self, face: BlockFace) -> TextureSlot {
        self.0[face.index()]
    }
}

/// Static description of a block type.
#[derive(Clone, Debug, PartialEq)]
pub struct BlockDefinition {
    pub key: BlockKey,
    pub display_name: String,
    pub shape: BlockShape,
    pub render_layer: RenderLayer,
    pub textures: BlockFaceTextures,
    /// Takes part in collisions.
    pub solid: bool,
    /// Faces between two blocks of this same type are hidden (water,
    /// leaves) even though the block does not occlude other neighbours.
    pub cull_same: bool,
    /// Liquid: not solid, not targetable, can be swum in and replaced.
    pub fluid: bool,
}

impl BlockDefinition {
    /// Opaque solid block with the given shape and textures.
    pub fn solid(
        key: BlockKey,
        display_name: impl Into<String>,
        shape: BlockShape,
        textures: BlockFaceTextures,
    ) -> Self {
        BlockDefinition {
            key,
            display_name: display_name.into(),
            shape,
            render_layer: RenderLayer::Opaque,
            textures,
            solid: true,
            cull_same: false,
            fluid: false,
        }
    }

    /// Solid full block with alpha-tested textures (leaves). Neighbouring
    /// blocks of the same type hide their shared faces.
    pub fn cutout(key: BlockKey, display_name: impl Into<String>, textures: BlockFaceTextures) -> Self {
        BlockDefinition {
            render_layer: RenderLayer::Cutout,
            cull_same: true,
            ..Self::solid(key, display_name, BlockShape::Full, textures)
        }
    }

    /// Non-solid crossed-quad plant (grass, flowers, mushrooms).
    pub fn plant(key: BlockKey, display_name: impl Into<String>, texture: TextureSlot) -> Self {
        BlockDefinition {
            render_layer: RenderLayer::Cutout,
            solid: false,
            ..Self::solid(key, display_name, BlockShape::Cross, BlockFaceTextures::uniform(texture))
        }
    }

    /// Translucent liquid filling the cell.
    pub fn liquid(key: BlockKey, display_name: impl Into<String>, texture: TextureSlot) -> Self {
        BlockDefinition {
            render_layer: RenderLayer::Translucent,
            solid: false,
            cull_same: true,
            fluid: true,
            ..Self::solid(key, display_name, BlockShape::Full, BlockFaceTextures::uniform(texture))
        }
    }

    /// Whether this block hides the face of a neighbour that touches its side `face`.
    pub fn occludes(&self, face: BlockFace) -> bool {
        self.render_layer == RenderLayer::Opaque && self.shape.covers_face(face)
    }

    pub fn is_empty(&self) -> bool {
        self.shape == BlockShape::Empty
    }

    /// Whether `neighbour`, touching this block's side `face`, hides that face.
    pub fn hidden_by(&self, face: BlockFace, neighbour: &BlockDefinition) -> bool {
        self.shape.touches_boundary(face)
            && (neighbour.occludes(face.opposite()) || (self.cull_same && neighbour.key == self.key))
    }

    /// Placing a block may overwrite this one (air, liquids, plants).
    pub fn is_replaceable(&self) -> bool {
        self.is_empty() || self.fluid || self.shape == BlockShape::Cross
    }

    /// Can be hit by the block-targeting ray (everything but air and liquids).
    pub fn is_targetable(&self) -> bool {
        !self.is_empty() && !self.fluid
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(name: &str) -> BlockKey {
        BlockKey::new(format!("t:{name}")).unwrap()
    }

    #[test]
    fn cutout_liquid_and_plant_culling() {
        let stone = BlockDefinition::solid(
            key("stone"),
            "Stone",
            BlockShape::Full,
            BlockFaceTextures::uniform(TextureSlot(0)),
        );
        let leaves =
            BlockDefinition::cutout(key("leaves"), "Leaves", BlockFaceTextures::uniform(TextureSlot(1)));
        let water = BlockDefinition::liquid(key("water"), "Water", TextureSlot(2));
        let grass = BlockDefinition::plant(key("grass"), "Grass", TextureSlot(3));
        // Same-type faces disappear; leaves and water never hide other blocks.
        assert!(leaves.hidden_by(BlockFace::PosX, &leaves));
        assert!(water.hidden_by(BlockFace::PosY, &water));
        assert!(!stone.hidden_by(BlockFace::PosX, &leaves));
        assert!(!stone.hidden_by(BlockFace::PosX, &water));
        assert!(water.hidden_by(BlockFace::NegY, &stone));
        assert!(!water.hidden_by(BlockFace::PosX, &leaves));
        // Plants are inside the cell: never hidden and never hiding.
        assert!(!grass.hidden_by(BlockFace::NegY, &stone));
        assert!(!stone.hidden_by(BlockFace::PosY, &grass));
        assert!(!grass.solid && grass.is_replaceable() && grass.is_targetable());
        assert!(!water.solid && water.is_replaceable() && !water.is_targetable());
        assert!(leaves.solid && !leaves.is_replaceable());
    }

    #[test]
    fn block_key_validation() {
        let key = BlockKey::new("wildermyst:grass_soil").unwrap();
        assert_eq!(key.namespace(), "wildermyst");
        assert_eq!(key.name(), "grass_soil");
        assert_eq!(BlockKey::new("grass"), Err(BlockKeyError::MissingNamespace));
        assert_eq!(BlockKey::new(":grass"), Err(BlockKeyError::EmptyPart));
        assert_eq!(BlockKey::new("wm:Grass"), Err(BlockKeyError::InvalidCharacter('G')));
    }

    #[test]
    fn slab_geometry_and_occlusion() {
        let bottom = BlockShape::Slab(VerticalHalf::Bottom);
        assert!(bottom.touches_boundary(BlockFace::NegY));
        assert!(bottom.touches_boundary(BlockFace::PosX));
        assert!(!bottom.touches_boundary(BlockFace::PosY));
        assert!(bottom.covers_face(BlockFace::NegY));
        assert!(!bottom.covers_face(BlockFace::PosX));
        let top = BlockShape::Slab(VerticalHalf::Top);
        assert!(!top.touches_boundary(BlockFace::NegY));
        assert!(top.covers_face(BlockFace::PosY));
    }

    #[test]
    fn full_block_covers_everything_empty_nothing() {
        for face in BlockFace::ALL {
            assert!(BlockShape::Full.covers_face(face));
            assert!(BlockShape::Full.touches_boundary(face));
            assert!(!BlockShape::Empty.covers_face(face));
            assert!(!BlockShape::Empty.touches_boundary(face));
        }
    }

    #[test]
    fn top_side_bottom_textures() {
        let t = BlockFaceTextures::top_side_bottom(TextureSlot(1), TextureSlot(2), TextureSlot(3));
        assert_eq!(t.get(BlockFace::PosY), TextureSlot(1));
        assert_eq!(t.get(BlockFace::NegY), TextureSlot(3));
        for face in BlockFace::ALL.into_iter().filter(|f| f.is_side()) {
            assert_eq!(t.get(face), TextureSlot(2));
        }
    }

    #[test]
    fn only_opaque_blocks_occlude() {
        let key = BlockKey::new("wildermyst:test").unwrap();
        let mut def =
            BlockDefinition::solid(key, "Test", BlockShape::Full, BlockFaceTextures::uniform(TextureSlot(0)));
        assert!(def.occludes(BlockFace::PosY));
        def.render_layer = RenderLayer::Cutout;
        assert!(!def.occludes(BlockFace::PosY));
    }
}
