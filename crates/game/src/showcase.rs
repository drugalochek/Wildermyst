//! Stage-1 test scene: the first voxel blocks, lighting and sky.
//!
//! The showcase remains a small deterministic test layout, but it now flows
//! through the real chunk storage and cross-chunk mesher. It is temporary
//! presentation code; chunk streaming will replace the hard-coded layout.

use std::collections::HashMap;

use bevy::prelude::*;
use voxel_engine::{AtlasLayout, Chunk, ChunkMap, MeshData, mesh_chunk};
use world_core::{BlockId, BlockPos, BlockRegistry, ChunkDimensions};

use crate::blocks::{BlockRenderAssets, Blocks, PrototypeBlocks};
use crate::render_bridge::mesh_from_data;

/// Half-size of the grass platform (platform is `(2 * R + 1)²` blocks).
const PLATFORM_RADIUS: i32 = 6;
/// Small test chunks keep the showcase exercising chunk seams in a compact area.
const SHOWCASE_CHUNK_EDGE: u32 = 8;

pub struct ShowcasePlugin;

impl Plugin for ShowcasePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ClearColor(Color::srgb(0.53, 0.72, 0.92)))
            .insert_resource(GlobalAmbientLight {
                color: Color::srgb(0.75, 0.82, 1.0),
                brightness: 400.0,
                ..default()
            })
            .add_systems(Startup, (spawn_test_blocks, spawn_sun));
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

/// Builds the test layout through the production chunk storage and mesher.
///
/// The returned showcase mesh is in world coordinates for the single preview
/// entity. The runtime chunk renderer will keep one mesh/entity per chunk.
pub fn mesh_layout(
    blocks: &HashMap<BlockPos, BlockId>,
    registry: &BlockRegistry,
    atlas: &AtlasLayout,
) -> MeshData {
    let dimensions =
        ChunkDimensions::new(SHOWCASE_CHUNK_EDGE).expect("showcase chunk edge is a supported power of two");
    let mut chunks = ChunkMap::new(dimensions);
    let mut chunk_positions = Vec::new();

    for (&world_position, &block_id) in blocks {
        let (chunk_position, local_position) = dimensions.split(world_position);
        if chunks.get(chunk_position).is_none() {
            chunks
                .insert(chunk_position, Chunk::new(dimensions))
                .expect("all showcase chunks use the same dimensions");
            chunk_positions.push(chunk_position);
        }
        let stored = chunks.get_mut(chunk_position).expect("chunk was inserted before writing");
        // Do not put side effects inside debug_assert!: release builds remove
        // the entire expression, which would leave every showcase chunk empty.
        let written = stored.set(local_position, block_id);
        debug_assert!(written, "showcase block must fit inside its chunk");
    }

    // Stable ordering makes preview mesh generation deterministic despite the
    // input HashMap's randomized iteration order.
    chunk_positions.sort_unstable();

    let mut mesh = MeshData::new();
    for chunk_position in chunk_positions {
        let mut chunk_mesh = mesh_chunk(chunk_position, &chunks, registry, atlas);
        let origin = dimensions.chunk_origin(chunk_position);
        for position in &mut chunk_mesh.positions {
            position[0] += origin.x as f32;
            position[1] += origin.y as f32;
            position[2] += origin.z as f32;
        }
        mesh.append(&chunk_mesh);
    }
    mesh
}

fn spawn_test_blocks(
    mut commands: Commands,
    blocks: Res<Blocks>,
    ids: Res<PrototypeBlocks>,
    render: Res<BlockRenderAssets>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let layout = test_layout(&ids);
    let data = mesh_layout(&layout, &blocks, &render.atlas);
    info!("test scene: {} blocks -> {} quads across chunk meshes", layout.len(), data.triangle_count() / 2);
    commands.spawn((
        Name::new("Test Blocks"),
        Mesh3d(meshes.add(mesh_from_data(data))),
        MeshMaterial3d(render.opaque_material.clone()),
        Transform::IDENTITY,
    ));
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

    #[test]
    fn showcase_uses_chunk_mesher_and_culls_hidden_faces() {
        let (registry, ids) = prototype_registry();
        let layout = test_layout(&ids);
        let atlas = AtlasLayout::for_tile_count(4, 16);
        let mesh = mesh_layout(&layout, &registry, &atlas);
        assert!(mesh.validate().is_ok());
        let quads = mesh.triangle_count() / 2;
        assert!(quads > 0, "showcase mesh must contain visible voxel faces");
        // Far fewer quads than 6 per block: interior and chunk-border faces are culled.
        assert!(quads < layout.len() * 6 / 2, "{quads} quads for {} blocks", layout.len());
    }
}
