//! Runtime voxel world: chunk storage, dirty tracking and one mesh entity
//! per chunk.
//!
//! Every block edit goes through [`VoxelWorld::set_block`], which marks the
//! edited chunk — and neighbouring chunks when the block sits on a chunk
//! boundary — as dirty. Dirty chunks are re-meshed once per frame, so many
//! edits in one frame cost one rebuild per affected chunk.

use std::collections::{BTreeSet, HashMap};

use bevy::prelude::*;
use voxel_engine::{ChunkMap, mesh_chunk};
use world_core::{BlockId, BlockPos, ChunkDimensions, ChunkPos};

use crate::blocks::{BlockRenderAssets, Blocks};
use crate::render_bridge::mesh_from_data;

/// Edge length of runtime chunks, in blocks.
pub const WORLD_CHUNK_EDGE: u32 = 16;

/// Chunk data of the loaded world plus the bookkeeping needed to keep the
/// rendered chunk meshes in sync with it.
#[derive(Resource, Debug)]
pub struct VoxelWorld {
    chunks: ChunkMap,
    dirty: BTreeSet<ChunkPos>,
    entities: HashMap<ChunkPos, Entity>,
}

impl VoxelWorld {
    pub fn new(dimensions: ChunkDimensions) -> Self {
        VoxelWorld { chunks: ChunkMap::new(dimensions), dirty: BTreeSet::new(), entities: HashMap::new() }
    }

    /// Read access to the chunk data (sampling, raycasts, collision).
    pub fn chunks(&self) -> &ChunkMap {
        &self.chunks
    }

    /// Changes one block and marks every chunk whose mesh it affects.
    /// Returns the previous block.
    pub fn set_block(&mut self, position: BlockPos, block: BlockId) -> BlockId {
        let previous = self.chunks.set_block(position, block);
        if previous != block {
            self.dirty.extend(self.chunks.affected_chunks(position));
        }
        previous
    }

    /// Chunks waiting for a mesh rebuild, in deterministic order.
    pub fn dirty_chunks(&self) -> impl Iterator<Item = ChunkPos> + '_ {
        self.dirty.iter().copied()
    }

    fn take_dirty(&mut self) -> BTreeSet<ChunkPos> {
        std::mem::take(&mut self.dirty)
    }
}

impl Default for VoxelWorld {
    fn default() -> Self {
        let dimensions =
            ChunkDimensions::new(WORLD_CHUNK_EDGE).expect("world chunk edge is a supported power of two");
        VoxelWorld::new(dimensions)
    }
}

pub struct VoxelWorldPlugin;

impl Plugin for VoxelWorldPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<VoxelWorld>()
            .add_systems(Update, remesh_dirty_chunks.after(crate::interaction::apply_block_actions));
    }
}

/// Rebuilds the meshes of all dirty chunks; spawns, updates or despawns the
/// chunk entities accordingly.
fn remesh_dirty_chunks(
    mut commands: Commands,
    mut world: ResMut<VoxelWorld>,
    blocks: Res<Blocks>,
    render: Option<Res<BlockRenderAssets>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let Some(render) = render else {
        return;
    };
    if world.dirty.is_empty() {
        return;
    }
    let dirty = world.take_dirty();
    let world = &mut *world;
    let dimensions = world.chunks.dimensions();
    for position in dirty {
        let data = mesh_chunk(position, &world.chunks, &blocks.0, &render.atlas);
        if data.is_empty() {
            if let Some(entity) = world.entities.remove(&position) {
                commands.entity(entity).despawn();
            }
            continue;
        }
        let mesh = Mesh3d(meshes.add(mesh_from_data(data)));
        match world.entities.get(&position) {
            Some(&entity) => {
                commands.entity(entity).insert(mesh);
            }
            None => {
                let origin = dimensions.chunk_origin(position);
                let entity = commands
                    .spawn((
                        Name::new(format!("Chunk {} {} {}", position.x, position.y, position.z)),
                        mesh,
                        MeshMaterial3d(render.opaque_material.clone()),
                        Transform::from_xyz(origin.x as f32, origin.y as f32, origin.z as f32),
                    ))
                    .id();
                world.entities.insert(position, entity);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_mark_own_and_boundary_neighbour_chunks_dirty() {
        let mut world = VoxelWorld::default();
        let edge = WORLD_CHUNK_EDGE as i32;
        world.set_block(BlockPos::new(0, 0, 0), BlockId(1));
        world.set_block(BlockPos::new(-1, 0, 0), BlockId(1));
        world.take_dirty();

        // Unchanged writes do not cause rebuilds.
        assert_eq!(world.set_block(BlockPos::new(0, 0, 0), BlockId(1)), BlockId(1));
        assert_eq!(world.dirty_chunks().count(), 0);

        // Removing a boundary block re-meshes both chunks sharing the seam.
        assert_eq!(world.set_block(BlockPos::new(0, 0, 0), BlockId::AIR), BlockId(1));
        assert_eq!(
            world.dirty_chunks().collect::<Vec<_>>(),
            vec![ChunkPos::new(-1, 0, 0), ChunkPos::new(0, 0, 0)]
        );
        world.take_dirty();

        // An interior edit touches only its own chunk.
        world.set_block(BlockPos::new(edge / 2, 1, edge / 2), BlockId(1));
        assert_eq!(world.dirty_chunks().collect::<Vec<_>>(), vec![ChunkPos::new(0, 0, 0)]);
    }
}
