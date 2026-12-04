//! Compact chunk storage and neighbour-aware chunk meshing.
//!
//! Chunk cells store only runtime `BlockId` values. Definitions remain in
//! `world_core::BlockRegistry`; no Bevy types or per-block ECS entities are
//! involved. A `ChunkMap` owns chunks of one shared dimension and resolves
//! world-space neighbour samples across chunk boundaries.

use std::collections::HashMap;
use std::fmt;

use world_core::{BlockId, BlockPos, BlockRegistry, ChunkDimensions, ChunkPos, LocalBlockPos};

use crate::{AtlasLayout, MeshData, mesh_block, visible_faces};

/// Dense chunk data in the canonical world_core X/Z/Y index layout.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chunk {
    dimensions: ChunkDimensions,
    blocks: Vec<BlockId>,
}

impl Chunk {
    /// Creates an empty chunk. Air is represented by `BlockId::AIR`.
    pub fn new(dimensions: ChunkDimensions) -> Self {
        Self { dimensions, blocks: vec![BlockId::AIR; dimensions.volume()] }
    }

    pub const fn dimensions(&self) -> ChunkDimensions {
        self.dimensions
    }

    /// Reads a local cell; out-of-range coordinates return `None`.
    pub fn get(&self, local: LocalBlockPos) -> Option<BlockId> {
        self.dimensions.contains(local).then(|| self.blocks[self.dimensions.local_index(local)])
    }

    /// Writes a local cell; returns false when the coordinate is out of range.
    pub fn set(&mut self, local: LocalBlockPos, block: BlockId) -> bool {
        if !self.dimensions.contains(local) {
            return false;
        }
        let index = self.dimensions.local_index(local);
        self.blocks[index] = block;
        true
    }

    pub fn blocks(&self) -> &[BlockId] {
        &self.blocks
    }

    pub fn is_empty(&self) -> bool {
        self.blocks.iter().all(|block| block.is_air())
    }
}

/// A chunk map cannot mix different chunk dimensions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChunkDimensionsMismatch {
    pub expected: ChunkDimensions,
    pub actual: ChunkDimensions,
}

impl fmt::Display for ChunkDimensionsMismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "chunk dimensions mismatch: map uses edge {}, chunk uses edge {}",
            self.expected.edge(),
            self.actual.edge()
        )
    }
}

impl std::error::Error for ChunkDimensionsMismatch {}

/// Loaded chunks, all using the same power-of-two dimensions.
#[derive(Clone, Debug)]
pub struct ChunkMap {
    dimensions: ChunkDimensions,
    chunks: HashMap<ChunkPos, Chunk>,
}

impl ChunkMap {
    pub fn new(dimensions: ChunkDimensions) -> Self {
        Self { dimensions, chunks: HashMap::new() }
    }

    pub const fn dimensions(&self) -> ChunkDimensions {
        self.dimensions
    }

    /// Inserts a chunk, returning the replaced chunk if one existed.
    pub fn insert(
        &mut self,
        position: ChunkPos,
        chunk: Chunk,
    ) -> Result<Option<Chunk>, ChunkDimensionsMismatch> {
        if chunk.dimensions() != self.dimensions {
            return Err(ChunkDimensionsMismatch {
                expected: self.dimensions,
                actual: chunk.dimensions(),
            });
        }
        Ok(self.chunks.insert(position, chunk))
    }

    pub fn get(&self, position: ChunkPos) -> Option<&Chunk> {
        self.chunks.get(&position)
    }

    pub fn get_mut(&mut self, position: ChunkPos) -> Option<&mut Chunk> {
        self.chunks.get_mut(&position)
    }

    pub fn remove(&mut self, position: ChunkPos) -> Option<Chunk> {
        self.chunks.remove(&position)
    }

    pub fn len(&self) -> usize {
        self.chunks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.chunks.is_empty()
    }

    /// Returns None when the containing chunk is not loaded, otherwise its block id.
    pub fn block_at(&self, world_position: BlockPos) -> Option<BlockId> {
        let (chunk_position, local_position) = self.dimensions.split(world_position);
        self.chunks.get(&chunk_position)?.get(local_position)
    }
}

/// Builds one chunk mesh in chunk-local coordinates.
///
/// Neighbour samples cross into loaded adjacent chunks. An unloaded neighbour
/// is treated as unknown/empty and the boundary face is emitted; callers must
/// mark both chunks dirty when a neighbouring chunk loads or unloads.
pub fn mesh_chunk(
    position: ChunkPos,
    chunks: &ChunkMap,
    registry: &BlockRegistry,
    atlas: &AtlasLayout,
) -> MeshData {
    let Some(chunk) = chunks.get(position) else {
        return MeshData::new();
    };
    let dimensions = chunks.dimensions();
    let edge = dimensions.edge();
    let edge_area = edge as usize * edge as usize;
    let mut mesh = MeshData::with_quad_capacity(edge_area * 6);

    for y in 0..edge {
        for z in 0..edge {
            for x in 0..edge {
                let local = LocalBlockPos::new(x as u8, y as u8, z as u8);
                let block_id = chunk.get(local).unwrap_or(BlockId::AIR);
                let definition = registry.get_or_air(block_id);
                if definition.is_empty() {
                    continue;
                }

                let world_position = dimensions.to_world(position, local);
                let visible = visible_faces(definition, |face| {
                    let neighbour_position = world_position.neighbor(face);
                    chunks
                        .block_at(neighbour_position)
                        .map(|id| registry.get_or_air(id))
                });

                if !visible.is_empty() {
                    mesh_block(
                        definition,
                        [x as f32, y as f32, z as f32],
                        visible,
                        atlas,
                        &mut mesh,
                    );
                }
            }
        }
    }

    mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    use world_core::{
        BlockDefinition, BlockFaceTextures, BlockKey, BlockShape, TextureSlot,
    };

    fn dimensions() -> ChunkDimensions {
        ChunkDimensions::new(8).unwrap()
    }

    fn registry() -> (BlockRegistry, BlockId) {
        let mut registry = BlockRegistry::new();
        let id = registry
            .register(BlockDefinition::solid(
                BlockKey::new("wildermyst:test_stone").unwrap(),
                "Test Stone",
                BlockShape::Full,
                BlockFaceTextures::uniform(TextureSlot(0)),
            ))
            .unwrap();
        (registry, id)
    }

    fn atlas() -> AtlasLayout {
        AtlasLayout { columns: 1, rows: 1, tile_size: 16 }
    }

    #[test]
    fn chunk_stores_block_ids_with_core_indexing() {
        let dims = dimensions();
        let mut chunk = Chunk::new(dims);
        let local = LocalBlockPos::new(7, 3, 5);
        assert_eq!(chunk.blocks().len(), dims.volume());
        assert_eq!(chunk.get(local), Some(BlockId::AIR));
        assert!(chunk.set(local, BlockId(9)));
        assert_eq!(chunk.get(local), Some(BlockId(9)));
        assert!(!chunk.set(LocalBlockPos::new(8, 0, 0), BlockId(1)));
        assert_eq!(chunk.get(LocalBlockPos::new(0, 8, 0)), None);
    }

    #[test]
    fn chunk_map_rejects_mixed_dimensions() {
        let dims = dimensions();
        let mut map = ChunkMap::new(dims);
        let other = Chunk::new(ChunkDimensions::new(16).unwrap());
        assert!(map.insert(ChunkPos::default(), other).is_err());
        assert!(map.is_empty());
    }

    #[test]
    fn world_sampling_handles_negative_chunk_coordinates() {
        let dims = dimensions();
        let mut map = ChunkMap::new(dims);
        let mut chunk = Chunk::new(dims);
        let local = LocalBlockPos::new(7, 0, 0);
        chunk.set(local, BlockId(4));
        map.insert(ChunkPos::new(-1, 0, 0), chunk).unwrap();
        assert_eq!(map.block_at(BlockPos::new(-1, 0, 0)), Some(BlockId(4)));
        assert_eq!(map.block_at(BlockPos::new(0, 0, 0)), None);
    }

    #[test]
    fn one_block_emits_six_faces_when_neighbours_are_unloaded() {
        let dims = dimensions();
        let (registry, stone) = registry();
        let mut map = ChunkMap::new(dims);
        let mut chunk = Chunk::new(dims);
        chunk.set(LocalBlockPos::new(3, 3, 3), stone);
        map.insert(ChunkPos::default(), chunk).unwrap();

        let mesh = mesh_chunk(ChunkPos::default(), &map, &registry, &atlas());
        assert!(mesh.validate().is_ok());
        assert_eq!(mesh.triangle_count() / 2, 6);
    }

    #[test]
    fn adjacent_chunks_cull_the_shared_boundary_faces() {
        let dims = dimensions();
        let (registry, stone) = registry();
        let mut map = ChunkMap::new(dims);

        let mut left = Chunk::new(dims);
        left.set(LocalBlockPos::new(7, 3, 3), stone);
        map.insert(ChunkPos::new(0, 0, 0), left).unwrap();

        let mut right = Chunk::new(dims);
        right.set(LocalBlockPos::new(0, 3, 3), stone);
        map.insert(ChunkPos::new(1, 0, 0), right).unwrap();

        let left_mesh = mesh_chunk(ChunkPos::new(0, 0, 0), &map, &registry, &atlas());
        let right_mesh = mesh_chunk(ChunkPos::new(1, 0, 0), &map, &registry, &atlas());
        assert_eq!(left_mesh.triangle_count() / 2, 5);
        assert_eq!(right_mesh.triangle_count() / 2, 5);
    }
}
