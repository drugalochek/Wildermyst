//! Block set of the prototype world and its shared render resources.
//!
//! Block types are registered once into the [`world_core::BlockRegistry`]
//! (wrapped as the [`Blocks`] resource). Blocks are data, not entities:
//! chunks store `BlockId`s, and later stages load these definitions from
//! `data/blocks/` instead of this hard-coded table.
//!
//! Rendering uses one texture atlas (colour + glow) and one material per
//! render layer — opaque, cutout (leaves, plants) and translucent (water,
//! ice) — so every chunk needs at most three draw calls.

use std::sync::Arc;

use bevy::prelude::*;
use voxel_engine::{AtlasLayout, TerrainPalette, TileStyle, generate_atlas};
use world_core::{
    BlockDefinition, BlockFaceTextures, BlockId, BlockKey, BlockRegistry, BlockShape, RenderLayer,
    VerticalHalf,
};

use crate::render_bridge::pixel_art_image;

/// Seed of the prototype textures (independent of the world seed).
const TEXTURE_SEED: u64 = 0x5717_D3A5;
/// Texels per block edge.
const TILE_SIZE: u32 = 16;

/// The block registry as a Bevy resource (shared with background meshing).
#[derive(Resource, Deref)]
pub struct Blocks(pub Arc<BlockRegistry>);

/// Runtime ids of the prototype blocks.
#[derive(Resource, Clone, Copy, Debug)]
pub struct PrototypeBlocks {
    /// Every block the terrain generator places.
    pub terrain: TerrainPalette,
    /// Building-only block.
    pub granite_slab: BlockId,
}

impl PrototypeBlocks {
    /// Blocks used by the terrain generator.
    pub fn terrain_palette(&self) -> TerrainPalette {
        self.terrain
    }

    /// Blocks on the desktop number keys `1`…`9`, `0`.
    pub fn hotbar(&self) -> [BlockId; 10] {
        let t = &self.terrain;
        [
            t.stone,
            t.soil,
            t.grass,
            self.granite_slab,
            t.oak_log,
            t.oak_leaves,
            t.sand,
            t.sandstone,
            t.crystal,
            t.red_flower,
        ]
    }
}

/// Shared block materials (one per [`RenderLayer`]) and the atlas layout.
#[derive(Resource, Clone)]
pub struct BlockRenderAssets {
    pub atlas: AtlasLayout,
    pub opaque_material: Handle<StandardMaterial>,
    pub cutout_material: Handle<StandardMaterial>,
    pub translucent_material: Handle<StandardMaterial>,
}

impl BlockRenderAssets {
    pub fn material(&self, layer: RenderLayer) -> Handle<StandardMaterial> {
        match layer {
            RenderLayer::Opaque => self.opaque_material.clone(),
            RenderLayer::Cutout => self.cutout_material.clone(),
            RenderLayer::Translucent => self.translucent_material.clone(),
        }
    }
}

pub struct BlocksPlugin;

impl Plugin for BlocksPlugin {
    fn build(&self, app: &mut App) {
        let (registry, ids) = prototype_registry();
        app.insert_resource(Blocks(Arc::new(registry)))
            .insert_resource(ids)
            .add_systems(PreStartup, create_block_render_assets);
    }
}

fn key(name: &str) -> BlockKey {
    BlockKey::new(format!("wildermyst:{name}")).expect("prototype block keys are valid")
}

/// How a block is built from its tiles.
#[derive(Clone, Copy)]
enum Kind {
    /// Opaque full block with one texture.
    Cube(TileStyle),
    /// Opaque full block: top, sides, bottom.
    Column(TileStyle, TileStyle, TileStyle),
    /// Alpha-tested full block (leaves).
    Foliage(TileStyle),
    /// Non-solid crossed-quad plant.
    Plant(TileStyle),
    /// Solid translucent block (ice).
    Glassy(TileStyle),
    /// Liquid (water).
    Liquid(TileStyle),
}

/// Registry key, display name and construction of every terrain role, in
/// [`TerrainPalette::NAMES`] order.
const TERRAIN_BLOCKS: [(&str, &str, &str, Kind); 37] = {
    use Kind::*;
    use TileStyle as T;
    [
        ("stone", "granite", "Granite", Cube(T::Granite)),
        ("deep_stone", "deepslate", "Deepslate", Cube(T::DeepSlate)),
        ("soil", "loam", "Loam", Cube(T::Soil)),
        ("grass", "grassy_loam", "Grassy Loam", Column(T::GrassTop, T::GrassSide, T::Soil)),
        ("sand", "sand", "Sand", Cube(T::Sand)),
        ("sandstone", "sandstone", "Sandstone", Cube(T::Sandstone)),
        ("gravel", "gravel", "Gravel", Cube(T::Gravel)),
        ("snow", "snow", "Snow", Cube(T::Snow)),
        ("snowy_soil", "snowy_loam", "Snowy Loam", Column(T::Snow, T::SnowySide, T::Soil)),
        ("ice", "ice", "Ice", Glassy(T::Ice)),
        ("water", "water", "Water", Liquid(T::Water)),
        (
            "mystic_grass",
            "mystic_grass",
            "Mystic Grass",
            Column(T::MysticGrassTop, T::MysticGrassSide, T::Soil),
        ),
        ("mycelium", "mycelium", "Mycelium", Column(T::MyceliumTop, T::MyceliumSide, T::Soil)),
        ("crystal", "crystal", "Glow Crystal", Cube(T::Crystal)),
        ("coal_ore", "coal_ore", "Coal Ore", Cube(T::CoalOre)),
        ("iron_ore", "iron_ore", "Iron Ore", Cube(T::IronOre)),
        ("gold_ore", "gold_ore", "Gold Ore", Cube(T::GoldOre)),
        ("crystal_ore", "crystal_ore", "Crystal Ore", Cube(T::CrystalOre)),
        ("oak_log", "oak_log", "Oak Log", Column(T::LogTop, T::LogBark, T::LogTop)),
        ("oak_leaves", "oak_leaves", "Oak Leaves", Foliage(T::Leaves)),
        ("birch_log", "birch_log", "Birch Log", Column(T::BirchTop, T::BirchBark, T::BirchTop)),
        ("birch_leaves", "birch_leaves", "Birch Leaves", Foliage(T::BirchLeaves)),
        ("spruce_log", "spruce_log", "Spruce Log", Column(T::SpruceTop, T::SpruceBark, T::SpruceTop)),
        ("spruce_leaves", "spruce_leaves", "Spruce Needles", Foliage(T::SpruceLeaves)),
        ("mystic_log", "mystic_log", "Mystwood Log", Column(T::MysticTop, T::MysticBark, T::MysticTop)),
        ("mystic_leaves", "mystic_leaves", "Mystwood Leaves", Foliage(T::MysticLeaves)),
        ("mushroom_stem", "mushroom_stem", "Mushroom Stem", Cube(T::MushroomStem)),
        ("mushroom_cap", "mushroom_cap", "Mushroom Cap", Cube(T::MushroomCap)),
        ("cactus", "cactus", "Cactus", Column(T::CactusTop, T::CactusSide, T::CactusTop)),
        ("tall_grass", "tall_grass", "Tall Grass", Plant(T::TallGrass)),
        ("fern", "fern", "Fern", Plant(T::Fern)),
        ("red_flower", "poppy", "Poppy", Plant(T::RedFlower)),
        ("blue_flower", "cornflower", "Cornflower", Plant(T::BlueFlower)),
        ("dead_bush", "dead_bush", "Dead Bush", Plant(T::DeadBush)),
        ("mushroom", "mushroom", "Mushroom", Plant(T::Mushroom)),
        ("glowcap", "glowcap", "Glowcap", Plant(T::Glowcap)),
    ]
};

fn definition(name: &str, display: &str, kind: Kind) -> BlockDefinition {
    let (key, display) = (key(name), display.to_owned());
    match kind {
        Kind::Cube(t) => {
            BlockDefinition::solid(key, display, BlockShape::Full, BlockFaceTextures::uniform(t.slot()))
        }
        Kind::Column(top, side, bottom) => BlockDefinition::solid(
            key,
            display,
            BlockShape::Full,
            BlockFaceTextures::top_side_bottom(top.slot(), side.slot(), bottom.slot()),
        ),
        Kind::Foliage(t) => BlockDefinition::cutout(key, display, BlockFaceTextures::uniform(t.slot())),
        Kind::Plant(t) => BlockDefinition::plant(key, display, t.slot()),
        Kind::Glassy(t) => BlockDefinition {
            render_layer: RenderLayer::Translucent,
            cull_same: true,
            ..BlockDefinition::solid(key, display, BlockShape::Full, BlockFaceTextures::uniform(t.slot()))
        },
        Kind::Liquid(t) => BlockDefinition::liquid(key, display, t.slot()),
    }
}

/// Builds the registry with the prototype blocks.
pub fn prototype_registry() -> (BlockRegistry, PrototypeBlocks) {
    let mut registry = BlockRegistry::new();
    let mut roles = Vec::with_capacity(TERRAIN_BLOCKS.len());
    for (role, name, display, kind) in TERRAIN_BLOCKS {
        let id = registry.register(definition(name, display, kind)).expect("prototype blocks are unique");
        roles.push((role, id));
    }
    let terrain = TerrainPalette::from_fn(|role| {
        roles.iter().find(|(r, _)| *r == role).map(|&(_, id)| id).expect("every terrain role has a block")
    });
    let granite_slab = registry
        .register(BlockDefinition::solid(
            key("granite_slab"),
            "Granite Slab",
            BlockShape::Slab(VerticalHalf::Bottom),
            BlockFaceTextures::uniform(TileStyle::Granite.slot()),
        ))
        .expect("prototype blocks are unique");
    (registry, PrototypeBlocks { terrain, granite_slab })
}

fn create_block_render_assets(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let atlas = generate_atlas(&TileStyle::ALL, TEXTURE_SEED, TILE_SIZE);
    let texture = images.add(pixel_art_image(atlas.image));
    let glow = images.add(pixel_art_image(atlas.glow));
    let material = |alpha_mode: AlphaMode, roughness: f32, reflectance: f32| StandardMaterial {
        base_color_texture: Some(texture.clone()),
        // The glow atlas is black except for crystals, glowcaps and
        // mystwood sap, so one emissive texture serves every block.
        emissive: LinearRgba::rgb(1.6, 1.6, 1.6),
        emissive_texture: Some(glow.clone()),
        perceptual_roughness: roughness,
        reflectance,
        alpha_mode,
        ..default()
    };
    let opaque_material = materials.add(material(AlphaMode::Opaque, 0.95, 0.1));
    let cutout_material = materials.add(material(AlphaMode::Mask(0.5), 0.9, 0.1));
    let translucent_material = materials.add(material(AlphaMode::Blend, 0.12, 0.45));
    commands.insert_resource(BlockRenderAssets {
        atlas: atlas.layout,
        opaque_material,
        cutout_material,
        translucent_material,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terrain_table_matches_the_palette_roles() {
        let roles: Vec<&str> = TERRAIN_BLOCKS.iter().map(|b| b.0).collect();
        assert_eq!(roles, TerrainPalette::NAMES);
    }

    #[test]
    fn registry_has_distinct_blocks_with_matching_layers() {
        let (registry, ids) = prototype_registry();
        let mut all = ids.terrain.ids();
        all.push(ids.granite_slab);
        let unique: std::collections::HashSet<_> = all.iter().collect();
        assert_eq!(unique.len(), all.len());
        assert!(all.iter().all(|id| !id.is_air()));

        let def = |id| registry.get_or_air(id);
        let t = ids.terrain;
        assert!(def(t.water).fluid && !def(t.water).solid);
        assert_eq!(def(t.water).render_layer, RenderLayer::Translucent);
        assert!(def(t.ice).solid && def(t.ice).render_layer == RenderLayer::Translucent);
        assert_eq!(def(t.oak_leaves).render_layer, RenderLayer::Cutout);
        assert!(def(t.tall_grass).is_replaceable() && !def(t.tall_grass).solid);
        assert!(!def(t.stone).is_replaceable());
        // Every texture slot used by a block exists in the atlas.
        for (_, block) in registry.iter() {
            for face in world_core::BlockFace::ALL {
                assert!(
                    (block.textures.get(face).0 as usize) < TileStyle::ALL.len(),
                    "{}",
                    block.key.as_str()
                );
            }
        }
        // Tile transparency agrees with the block's render layer.
        for (_, name, _, kind) in TERRAIN_BLOCKS {
            let (tile, layer) = match kind {
                Kind::Cube(t) | Kind::Column(t, _, _) => (t, RenderLayer::Opaque),
                Kind::Foliage(t) | Kind::Plant(t) => (t, RenderLayer::Cutout),
                Kind::Glassy(t) | Kind::Liquid(t) => (t, RenderLayer::Translucent),
            };
            let expected = match layer {
                RenderLayer::Opaque => voxel_engine::TileAlpha::Opaque,
                RenderLayer::Cutout => voxel_engine::TileAlpha::Cutout,
                RenderLayer::Translucent => voxel_engine::TileAlpha::Translucent,
            };
            assert_eq!(tile.alpha(), expected, "{name}");
        }
    }
}
