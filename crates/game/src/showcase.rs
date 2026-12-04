//! Stage-1 test scene: the first voxel blocks, lighting and sky.
//!
//! The showcase is a small deterministic test layout written into the
//! runtime [`VoxelWorld`] (real chunk storage, per-chunk meshes, editable).
//! It is temporary content; world generation and chunk streaming will
//! replace the hard-coded layout.

use std::collections::HashMap;

use bevy::prelude::*;
use world_core::{BlockId, BlockPos};

use crate::blocks::PrototypeBlocks;
use crate::world::VoxelWorld;

/// Half-size of the grass platform (platform is `(2 * R + 1)²` blocks).
/// Spans several chunks, so edits along chunk seams can be tested.
const PLATFORM_RADIUS: i32 = 12;

pub struct ShowcasePlugin;

impl Plugin for ShowcasePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ClearColor(Color::srgb(0.53, 0.72, 0.92)))
            .insert_resource(GlobalAmbientLight {
                color: Color::srgb(0.75, 0.82, 1.0),
                brightness: 400.0,
                ..default()
            })
            .add_systems(Startup, (build_test_world, spawn_sun));
    }
}

/// Block layout of the test scene.
pub fn test_layout(ids: &PrototypeBlocks) -> HashMap<BlockPos, BlockId> {
    let mut blocks = HashMap::new();
    for x in -PLATFORM_RADIUS..=PLATFORM_RADIUS {
        for z in -PLATFORM_RADIUS..=PLATFORM_RADIUS {
            blocks.insert(BlockPos::new(x, 0, z), ids.grass_soil);
            blocks.insert(BlockPos::new(x, -1, z), ids.soil);
        }
    }
    // The first test voxel block, right in front of the camera.
    blocks.insert(BlockPos::new(0, 1, 0), ids.grass_soil);
    // Material and shape samples next to it.
    blocks.insert(BlockPos::new(-2, 1, 0), ids.granite);
    blocks.insert(BlockPos::new(2, 1, 0), ids.granite_slab);
    blocks.insert(BlockPos::new(-2, 1, -2), ids.granite);
    blocks.insert(BlockPos::new(-2, 2, -2), ids.granite);
    blocks.insert(BlockPos::new(-1, 1, -2), ids.granite_slab);
    blocks
}

/// Writes the test layout into the runtime world; the world plugin meshes
/// the touched chunks on the next frame.
fn build_test_world(mut world: ResMut<VoxelWorld>, ids: Res<PrototypeBlocks>) {
    let layout = test_layout(&ids);
    for (&position, &block) in &layout {
        world.set_block(position, block);
    }
    info!("test scene: {} blocks in {} chunks", layout.len(), world.dirty_chunks().count());
}

fn spawn_sun(mut commands: Commands) {
    commands.spawn((
        Name::new("Sun"),
        DirectionalLight {
            illuminance: light_consts::lux::FULL_DAYLIGHT,
            // Shadow maps crash some Android devices (bevyengine/bevy#8214).
            shadow_maps_enabled: cfg!(not(target_os = "android")),
            ..default()
        },
        // Low morning sun from the south-east: long shadows show block shapes.
        Transform::from_xyz(4.0, 8.0, 6.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blocks::prototype_registry;
    use voxel_engine::{AtlasLayout, mesh_chunk};

    #[test]
    fn showcase_chunks_mesh_and_cull_hidden_faces() {
        let (registry, ids) = prototype_registry();
        let layout = test_layout(&ids);
        let mut world = VoxelWorld::default();
        for (&position, &block) in &layout {
            world.set_block(position, block);
        }
        let atlas = AtlasLayout::for_tile_count(4, 16);
        let chunks: Vec<_> = world.dirty_chunks().collect();
        assert!(chunks.len() > 1, "the platform must span chunk seams");
        let mut quads = 0;
        for position in chunks {
            let mesh = mesh_chunk(position, world.chunks(), &registry, &atlas);
            assert!(mesh.validate().is_ok());
            quads += mesh.triangle_count() / 2;
        }
        assert!(quads > 0, "showcase must contain visible voxel faces");
        // Far fewer quads than 6 per block: interior and chunk-border faces are culled.
        assert!(quads < layout.len() * 6 / 2, "{quads} quads for {} blocks", layout.len());
    }
}
