//! Prototype block set and its shared render resources.
//!
//! Block types are registered once into the [`world_core::BlockRegistry`]
//! (wrapped as the [`Blocks`] resource). Blocks are data, not entities:
//! later stages store `BlockId`s in chunks and load definitions from
//! `data/blocks/` instead of this hard-coded list.

use bevy::prelude::*;
use voxel_engine::{AtlasLayout, TileStyle, generate_atlas};
use world_core::{
    BlockDefinition, BlockFaceTextures, BlockId, BlockKey, BlockRegistry, BlockShape, TextureSlot,
    VerticalHalf,
};

use crate::render_bridge::pixel_art_image;

/// Seed of the prototype textures (independent of the future world seed).
const TEXTURE_SEED: u64 = 0x5717_D3A5;
/// Texels per block edge.
const TILE_SIZE: u32 = 16;

/// Atlas tiles, in [`TextureSlot`] order.
const TILES: [TileStyle; 4] =
    [TileStyle::Granite, TileStyle::Soil, TileStyle::GrassTop, TileStyle::GrassSide];
const GRANITE: TextureSlot = TextureSlot(0);
const SOIL: TextureSlot = TextureSlot(1);
const GRASS_TOP: TextureSlot = TextureSlot(2);
const GRASS_SIDE: TextureSlot = TextureSlot(3);

/// The block registry as a Bevy resource.
#[derive(Resource, Deref)]
pub struct Blocks(pub BlockRegistry);

/// Runtime ids of the prototype blocks.
#[derive(Resource, Clone, Copy, Debug)]
pub struct PrototypeBlocks {
    pub granite: BlockId,
    pub soil: BlockId,
    pub grass_soil: BlockId,
    pub granite_slab: BlockId,
}

/// Shared block material and atlas layout (one material for all opaque blocks
/// keeps draw calls batched).
#[derive(Resource, Clone)]
pub struct BlockRenderAssets {
    pub atlas: AtlasLayout,
    pub opaque_material: Handle<StandardMaterial>,
}

pub struct BlocksPlugin;

impl Plugin for BlocksPlugin {
    fn build(&self, app: &mut App) {
        let (registry, ids) = prototype_registry();
        app.insert_resource(Blocks(registry))
            .insert_resource(ids)
            .add_systems(PreStartup, create_block_render_assets);
    }
}

fn key(name: &str) -> BlockKey {
    BlockKey::new(format!("wildermyst:{name}")).expect("prototype block keys are valid")
}

/// Builds the registry with the prototype blocks.
pub fn prototype_registry() -> (BlockRegistry, PrototypeBlocks) {
    let mut registry = BlockRegistry::new();
    let mut add = |def| registry.register(def).expect("prototype blocks are unique");
    let granite = add(BlockDefinition::solid(
        key("granite"),
        "Granite",
        BlockShape::Full,
        BlockFaceTextures::uniform(GRANITE),
    ));
    let soil =
        add(BlockDefinition::solid(key("loam"), "Loam", BlockShape::Full, BlockFaceTextures::uniform(SOIL)));
    let grass_soil = add(BlockDefinition::solid(
        key("grassy_loam"),
        "Grassy Loam",
        BlockShape::Full,
        BlockFaceTextures::top_side_bottom(GRASS_TOP, GRASS_SIDE, SOIL),
    ));
    let granite_slab = add(BlockDefinition::solid(
        key("granite_slab"),
        "Granite Slab",
        BlockShape::Slab(VerticalHalf::Bottom),
        BlockFaceTextures::uniform(GRANITE),
    ));
    (registry, PrototypeBlocks { granite, soil, grass_soil, granite_slab })
}

fn create_block_render_assets(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let atlas = generate_atlas(&TILES, TEXTURE_SEED, TILE_SIZE);
    let texture = images.add(pixel_art_image(atlas.image));
    let opaque_material = materials.add(StandardMaterial {
        base_color_texture: Some(texture),
        perceptual_roughness: 0.95,
        reflectance: 0.1,
        ..default()
    });
    commands.insert_resource(BlockRenderAssets { atlas: atlas.layout, opaque_material });
}
