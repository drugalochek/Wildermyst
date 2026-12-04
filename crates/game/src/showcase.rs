//! Stage-1 test scene: the first voxel blocks, lighting and sky.
//!
//! TEMPORARY by design: a handful of blocks kept in a small map and meshed
//! into ONE mesh/entity (no entity per block) with neighbour-aware face
//! culling. The Chunk System (stage 2) replaces this module with chunk
//! storage + chunk meshing; the meshing calls stay the same.

use std::collections::HashMap;

use bevy::prelude::*;
use voxel_engine::{MeshData, mesh_block, visible_faces};
use world_core::{BlockId, BlockPos};

use crate::blocks::{BlockRenderAssets, Blocks, PrototypeBlocks};
use crate::render_bridge::mesh_from_data;

/// Half-size of the grass platform (platform is `(2 * R + 1)²` blocks).
const PLATFORM_RADIUS: i32 = 6;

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

/// Meshes `blocks` into one mesh, hiding faces covered by neighbours.
pub fn mesh_layout(
    blocks: &HashMap<BlockPos, BlockId>,
    registry: &world_core::BlockRegistry,
    atlas: &voxel_engine::AtlasLayout,
) -> MeshData {
    let mut mesh = MeshData::with_quad_capacity(blocks.len() * 2);
    // Sorted iteration keeps the vertex order deterministic.
    let mut positions: Vec<_> = blocks.keys().copied().collect();
    positions.sort_unstable();
    for pos in positions {
        let def = registry.get_or_air(blocks[&pos]);
        let visible =
            visible_faces(def, |face| blocks.get(&pos.neighbor(face)).map(|&id| registry.get_or_air(id)));
        mesh_block(def, [pos.x as f32, pos.y as f32, pos.z as f32], visible, atlas, &mut mesh);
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
    info!("test scene: {} blocks -> {} quads in 1 mesh", layout.len(), data.triangle_count() / 2);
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
            shadow_maps_enabled: true,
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
    use voxel_engine::AtlasLayout;

    #[test]
    fn hidden_faces_are_culled() {
        let (registry, ids) = prototype_registry();
        let layout = test_layout(&ids);
        let atlas = AtlasLayout::for_tile_count(4, 16);
        let mesh = mesh_layout(&layout, &registry, &atlas);
        assert!(mesh.validate().is_ok());
        // Far fewer quads than 6 per block: interior faces are not emitted.
        let quads = mesh.triangle_count() / 2;
        assert!(quads < layout.len() * 6 / 2, "{quads} quads for {} blocks", layout.len());
    }
}
