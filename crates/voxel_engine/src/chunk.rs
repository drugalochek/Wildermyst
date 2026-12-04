//! Compact chunk storage and neighbour-aware chunk meshing.
//!
//! Chunk cells store only runtime `BlockId` values. Definitions remain in
//! `world_core::BlockRegistry`; no Bevy types or per-block ECS entities are
//! involved. A `ChunkMap` owns chunks of one shared dimension and resolves
//! world-space neighbour samples across chunk boundaries.

use std::collections::HashMap;
use std::fmt;

use world_core::hash::{hash3, unit_f32};
use world_core::{
    BlockFace, BlockId, BlockPos, BlockRegistry, BlockShape, CellBox, ChunkDimensions, ChunkPos,
    LocalBlockPos, RenderLayer,
};

use crate::block_mesher::{mesh_block_shaded, mesh_cross, mesh_liquid};
use crate::mesh::ChunkMesh;
use crate::{AtlasLayout, MeshData, visible_faces};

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
            return Err(ChunkDimensionsMismatch { expected: self.dimensions, actual: chunk.dimensions() });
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

    /// Positions of all loaded chunks (unordered).
    pub fn positions(&self) -> impl Iterator<Item = ChunkPos> + '_ {
        self.chunks.keys().copied()
    }

    /// Writes `block` at a world position and returns the previous block.
    ///
    /// Writing a non-air block into an unloaded chunk creates an empty chunk
    /// there first; writing air into an unloaded chunk changes nothing.
    pub fn set_block(&mut self, world_position: BlockPos, block: BlockId) -> BlockId {
        let (chunk_position, local_position) = self.dimensions.split(world_position);
        let dimensions = self.dimensions;
        let chunk = match self.chunks.get_mut(&chunk_position) {
            Some(chunk) => chunk,
            None if block.is_air() => return BlockId::AIR,
            None => self.chunks.entry(chunk_position).or_insert_with(|| Chunk::new(dimensions)),
        };
        let previous = chunk.get(local_position).unwrap_or(BlockId::AIR);
        let written = chunk.set(local_position, block);
        debug_assert!(written, "split() always yields an in-bounds local position");
        previous
    }

    /// Loaded chunks whose meshes can change when the block at
    /// `world_position` changes: its own chunk, plus each face-adjacent chunk
    /// when the block lies on that chunk boundary. Sorted and deduplicated.
    pub fn affected_chunks(&self, world_position: BlockPos) -> Vec<ChunkPos> {
        let own = self.dimensions.chunk_of(world_position);
        let mut affected: Vec<ChunkPos> = std::iter::once(own)
            .chain(
                BlockFace::ALL
                    .into_iter()
                    .map(|face| self.dimensions.chunk_of(world_position.neighbor(face))),
            )
            .filter(|position| self.chunks.contains_key(position))
            .collect();
        affected.sort_unstable();
        affected.dedup();
        affected
    }

    /// Collision box of the block at `world_position` (cell-local), `None`
    /// for air, non-solid blocks and unloaded chunks.
    pub fn collision_box_at(&self, registry: &BlockRegistry, world_position: BlockPos) -> Option<CellBox> {
        let definition = registry.get_or_air(self.block_at(world_position)?);
        if definition.solid { definition.shape.cell_box() } else { None }
    }

    /// Shape box used for targeting (raycasts): any block except air and liquids.
    pub fn target_box_at(&self, registry: &BlockRegistry, world_position: BlockPos) -> Option<CellBox> {
        let definition = registry.get_or_air(self.block_at(world_position)?);
        if definition.is_targetable() { definition.shape.cell_box() } else { None }
    }
}

/// Snapshot of one chunk plus a one-block border taken from its 26
/// neighbours — everything needed to mesh the chunk, including ambient
/// occlusion. Owning its data lets meshing run on a background thread while
/// the live [`ChunkMap`] keeps changing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChunkNeighborhood {
    position: ChunkPos,
    dimensions: ChunkDimensions,
    /// `(edge + 2)³` cells; `None` = neighbour chunk not loaded.
    cells: Vec<Option<BlockId>>,
}

impl ChunkNeighborhood {
    /// Copies chunk `position` and the border cells of its loaded neighbours.
    pub fn capture(chunks: &ChunkMap, position: ChunkPos) -> Self {
        let dimensions = chunks.dimensions();
        let edge = dimensions.edge() as i32;
        let size = (edge + 2) as usize;
        let mut cells = vec![None; size * size * size];
        // Local index range of a neighbour chunk at offset -1/0/+1 per axis.
        let range = |offset: i32| match offset {
            -1 => (edge - 1)..edge,
            0 => 0..edge,
            _ => 0..1,
        };
        for oy in -1..=1 {
            for oz in -1..=1 {
                for ox in -1..=1 {
                    let neighbour = ChunkPos::new(position.x + ox, position.y + oy, position.z + oz);
                    let Some(chunk) = chunks.get(neighbour) else { continue };
                    for y in range(oy) {
                        for z in range(oz) {
                            for x in range(ox) {
                                let local = LocalBlockPos::new(x as u8, y as u8, z as u8);
                                let (px, py, pz) = (x + ox * edge, y + oy * edge, z + oz * edge);
                                let index = Self::index_in(size, px, py, pz);
                                cells[index] = chunk.get(local);
                            }
                        }
                    }
                }
            }
        }
        ChunkNeighborhood { position, dimensions, cells }
    }

    pub const fn position(&self) -> ChunkPos {
        self.position
    }

    fn index_in(size: usize, x: i32, y: i32, z: i32) -> usize {
        ((y + 1) as usize * size + (z + 1) as usize) * size + (x + 1) as usize
    }

    /// Block at chunk-local coordinates `-1..=edge`; `None` outside the
    /// snapshot or in an unloaded neighbour.
    pub fn get(&self, x: i32, y: i32, z: i32) -> Option<BlockId> {
        let edge = self.dimensions.edge() as i32;
        let inside = |v: i32| (-1..=edge).contains(&v);
        if !(inside(x) && inside(y) && inside(z)) {
            return None;
        }
        self.cells[Self::index_in((edge + 2) as usize, x, y, z)]
    }
}

/// Brightness per ambient-occlusion level (0 = corner fully enclosed).
/// Values are linear-light multipliers.
pub const AO_LEVELS: [f32; 4] = [0.42, 0.62, 0.8, 1.0];

/// Classic voxel AO level of one face corner from its two edge neighbours
/// and the diagonal neighbour in the layer in front of the face.
pub const fn ao_level(side_a: bool, side_b: bool, corner: bool) -> usize {
    if side_a && side_b { 0 } else { 3 - (side_a as usize + side_b as usize + corner as usize) }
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
) -> ChunkMesh {
    if chunks.get(position).is_none() {
        return ChunkMesh::new();
    }
    mesh_neighborhood(&ChunkNeighborhood::capture(chunks, position), registry, atlas)
}

/// Seed of the per-cell plant offset (pure function of the world position,
/// so plants keep their place across re-meshes).
const PLANT_JITTER_SEED: u64 = 0x91A7_7E55;
/// Largest horizontal plant offset from the cell centre.
const PLANT_JITTER: f32 = 0.18;
/// Plant brightness at the foot and at the tip (fake self-shadowing).
const PLANT_SHADE: [f32; 2] = [0.68, 1.0];

/// Meshes the centre chunk of a snapshot into opaque, cutout and
/// translucent layers, with per-corner ambient occlusion on full blocks.
/// Pure function of its inputs: safe on any thread.
pub fn mesh_neighborhood(
    snapshot: &ChunkNeighborhood,
    registry: &BlockRegistry,
    atlas: &AtlasLayout,
) -> ChunkMesh {
    let edge = snapshot.dimensions.edge() as i32;
    let edge_area = (edge * edge) as usize;
    let mut mesh = ChunkMesh { opaque: MeshData::with_quad_capacity(edge_area * 6), ..ChunkMesh::default() };
    let definition_at = |x: i32, y: i32, z: i32| snapshot.get(x, y, z).map(|id| registry.get_or_air(id));
    let occluder = |x: i32, y: i32, z: i32| {
        definition_at(x, y, z)
            .is_some_and(|d| d.shape == BlockShape::Full && d.render_layer != RenderLayer::Translucent)
    };
    let base = snapshot.dimensions.chunk_origin(snapshot.position);

    for y in 0..edge {
        for z in 0..edge {
            for x in 0..edge {
                let Some(definition) = definition_at(x, y, z) else { continue };
                if definition.is_empty() {
                    continue;
                }
                let origin = [x as f32, y as f32, z as f32];
                let out = mesh.layer_mut(definition.render_layer);
                if definition.shape == BlockShape::Cross {
                    let h = hash3(PLANT_JITTER_SEED, base.x + x, base.y + y, base.z + z);
                    let offset = |bits: u64| (unit_f32(bits) * 2.0 - 1.0) * PLANT_JITTER;
                    let jitter = [offset(h), offset(h.rotate_left(32))];
                    mesh_cross(definition, origin, jitter, atlas, out, PLANT_SHADE);
                    continue;
                }
                let visible = visible_faces(definition, |face| {
                    let [dx, dy, dz] = face.normal();
                    definition_at(x + dx, y + dy, z + dz)
                });
                if definition.fluid {
                    let covered = definition_at(x, y + 1, z).is_some_and(|above| above.key == definition.key);
                    if !visible.is_empty() || !covered {
                        mesh_liquid(definition, origin, visible, covered, atlas, out);
                    }
                    continue;
                }
                if visible.is_empty() {
                    continue;
                }
                let full = definition.shape == BlockShape::Full;
                mesh_block_shaded(definition, origin, visible, atlas, out, |face, corner| {
                    if !full {
                        return 1.0;
                    }
                    let n = face.normal();
                    let front = [x + n[0], y + n[1], z + n[2]];
                    // The two tangent axes, each stepping towards the corner.
                    let mut steps = [[0; 3]; 2];
                    let mut k = 0;
                    for axis in 0..3 {
                        if n[axis] == 0 {
                            steps[k][axis] = if corner[axis] > 0.5 { 1 } else { -1 };
                            k += 1;
                        }
                    }
                    let at = |s: [i32; 3]| occluder(front[0] + s[0], front[1] + s[1], front[2] + s[2]);
                    let [a, b] = steps;
                    let diagonal = [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
                    AO_LEVELS[ao_level(at(a), at(b), at(diagonal))]
                });
            }
        }
    }

    mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LIQUID_SURFACE;
    use world_core::{BlockDefinition, BlockFaceTextures, BlockKey, BlockShape, TextureSlot};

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
    fn set_block_creates_chunks_and_reports_affected_neighbours() {
        let dims = dimensions();
        let mut map = ChunkMap::new(dims);
        // Air into an unloaded chunk is a no-op.
        assert_eq!(map.set_block(BlockPos::new(3, 3, 3), BlockId::AIR), BlockId::AIR);
        assert!(map.is_empty());
        // A real block creates the chunk; overwriting returns the old id.
        assert_eq!(map.set_block(BlockPos::new(-1, 3, 3), BlockId(2)), BlockId::AIR);
        assert_eq!(map.set_block(BlockPos::new(-1, 3, 3), BlockId(5)), BlockId(2));
        assert_eq!(map.block_at(BlockPos::new(-1, 3, 3)), Some(BlockId(5)));
        assert_eq!(map.positions().collect::<Vec<_>>(), vec![ChunkPos::new(-1, 0, 0)]);

        map.set_block(BlockPos::new(0, 3, 3), BlockId(2));
        // x = -1 is the +X boundary of chunk -1 and touches chunk 0.
        assert_eq!(
            map.affected_chunks(BlockPos::new(-1, 3, 3)),
            vec![ChunkPos::new(-1, 0, 0), ChunkPos::new(0, 0, 0)]
        );
        // Interior cell only affects its own chunk.
        assert_eq!(map.affected_chunks(BlockPos::new(-4, 3, 3)), vec![ChunkPos::new(-1, 0, 0)]);
    }

    #[test]
    fn collision_and_target_boxes_follow_block_definitions() {
        let dims = dimensions();
        let (registry, stone) = registry();
        let mut map = ChunkMap::new(dims);
        map.set_block(BlockPos::new(1, 1, 1), stone);
        assert_eq!(map.collision_box_at(&registry, BlockPos::new(1, 1, 1)), Some(CellBox::UNIT));
        assert_eq!(map.target_box_at(&registry, BlockPos::new(1, 1, 1)), Some(CellBox::UNIT));
        assert_eq!(map.collision_box_at(&registry, BlockPos::new(2, 1, 1)), None);
        assert_eq!(map.collision_box_at(&registry, BlockPos::new(100, 1, 1)), None);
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
        assert_eq!(mesh.opaque.triangle_count() / 2, 6);
        assert!(mesh.cutout.is_empty() && mesh.translucent.is_empty());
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

    #[test]
    fn neighborhood_copies_border_cells_from_all_26_neighbours() {
        let dims = dimensions();
        let (_, id) = registry();
        let mut map = ChunkMap::new(dims);
        // Diagonal neighbour corner block and a face neighbour block.
        map.set_block(BlockPos::new(-1, -1, -1), id);
        map.set_block(BlockPos::new(8, 3, 4), id);
        map.set_block(BlockPos::new(9, 3, 4), id); // not on the border: ignored
        map.set_block(BlockPos::new(2, 2, 2), id);
        let snapshot = ChunkNeighborhood::capture(&map, ChunkPos::new(0, 0, 0));
        assert_eq!(snapshot.get(-1, -1, -1), Some(id));
        assert_eq!(snapshot.get(8, 3, 4), Some(id));
        assert_eq!(snapshot.get(8, 3, 5), Some(BlockId::AIR));
        assert_eq!(snapshot.get(2, 2, 2), Some(id));
        // Unloaded neighbour (+Y) and out-of-snapshot samples are unknown.
        assert_eq!(snapshot.get(0, 8, 0), None);
        assert_eq!(snapshot.get(10, 0, 0), None);
    }

    #[test]
    fn ambient_occlusion_darkens_corners_next_to_walls() {
        assert_eq!(ao_level(false, false, false), 3);
        assert_eq!(ao_level(true, false, false), 2);
        assert_eq!(ao_level(false, false, true), 2);
        assert_eq!(ao_level(true, false, true), 1);
        assert_eq!(ao_level(true, true, false), 0);

        let dims = dimensions();
        let (registry, id) = registry();
        let mut map = ChunkMap::new(dims);
        let lonely = mesh_chunk(
            ChunkPos::new(0, 0, 0),
            &{
                let mut m = ChunkMap::new(dims);
                m.set_block(BlockPos::new(2, 2, 2), id);
                m
            },
            &registry,
            &atlas(),
        );
        assert!(lonely.opaque.colors.iter().all(|c| c[0] == 1.0), "a lone block has no occlusion");

        for p in [[2, 2, 2], [3, 2, 2], [3, 3, 2]] {
            map.set_block(BlockPos::new(p[0], p[1], p[2]), id);
        }
        let mesh = mesh_chunk(ChunkPos::new(0, 0, 0), &map, &registry, &atlas());
        assert!(mesh.validate().is_ok());
        assert!(mesh.opaque.colors.iter().all(|c| AO_LEVELS.contains(&c[0])));
        assert!(mesh.opaque.colors.iter().any(|c| c[0] < 1.0), "the inner corner must be occluded");
    }

    fn mixed_registry() -> (BlockRegistry, [BlockId; 4]) {
        let (mut registry, stone) = registry();
        let key = |name: &str| BlockKey::new(format!("wildermyst:test_{name}")).unwrap();
        let water =
            registry.register(BlockDefinition::liquid(key("water"), "Water", TextureSlot(0))).unwrap();
        let leaves = registry
            .register(BlockDefinition::cutout(
                key("leaves"),
                "Leaves",
                BlockFaceTextures::uniform(TextureSlot(0)),
            ))
            .unwrap();
        let grass = registry.register(BlockDefinition::plant(key("grass"), "Grass", TextureSlot(0))).unwrap();
        (registry, [stone, water, leaves, grass])
    }

    #[test]
    fn water_leaves_and_plants_go_to_their_own_layers() {
        let dims = dimensions();
        let (registry, [stone, water, leaves, grass]) = mixed_registry();
        let mut map = ChunkMap::new(dims);
        map.set_block(BlockPos::new(1, 1, 1), stone);
        map.set_block(BlockPos::new(3, 1, 1), leaves);
        map.set_block(BlockPos::new(4, 1, 1), leaves);
        map.set_block(BlockPos::new(1, 2, 1), grass);
        map.set_block(BlockPos::new(6, 1, 1), water);
        map.set_block(BlockPos::new(6, 1, 2), water);
        let mesh = mesh_chunk(ChunkPos::new(0, 0, 0), &map, &registry, &atlas());
        assert!(mesh.validate().is_ok());
        // Stone: 6 faces; the plant above does not hide its top.
        assert_eq!(mesh.opaque.triangle_count() / 2, 6);
        // Two leaves share one hidden face pair: 10 faces; plant: 2 two-sided quads.
        assert_eq!(mesh.cutout.triangle_count() / 2, 10 + 4);
        // Two water cells: 10 outer faces + 2 underside surfaces.
        assert_eq!(mesh.translucent.triangle_count() / 2, 12);
        let top = mesh.translucent.positions.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
        assert!((top - (1.0 + LIQUID_SURFACE)).abs() < 1e-6, "open water surface is lowered");
        assert_eq!(mesh.triangle_count(), mesh.opaque.triangle_count() + 28 + 24);
    }

    #[test]
    fn submerged_blocks_keep_their_faces_and_water_hides_nothing() {
        let dims = dimensions();
        let (registry, [stone, water, ..]) = mixed_registry();
        let mut map = ChunkMap::new(dims);
        map.set_block(BlockPos::new(2, 2, 2), stone);
        map.set_block(BlockPos::new(3, 2, 2), water);
        map.set_block(BlockPos::new(3, 3, 2), water);
        let mesh = mesh_chunk(ChunkPos::new(0, 0, 0), &map, &registry, &atlas());
        // Stone keeps the face towards the water; the water face towards stone is hidden.
        assert_eq!(mesh.opaque.triangle_count() / 2, 6);
        // Lower cell: 4 sides (one to stone hidden → 3) + bottom; covered, no surface.
        // Upper cell: 4 sides + lowered top + its underside.
        assert_eq!(mesh.translucent.triangle_count() / 2, 4 + 6);
        // Ambient occlusion ignores water.
        assert!(mesh.opaque.colors.iter().all(|c| c[0] == 1.0));
    }

    #[test]
    fn plants_are_jittered_deterministically_and_not_targetable_water() {
        let dims = dimensions();
        let (registry, [_, water, _, grass]) = mixed_registry();
        let mut map = ChunkMap::new(dims);
        map.set_block(BlockPos::new(2, 2, 2), grass);
        map.set_block(BlockPos::new(5, 2, 2), water);
        let a = mesh_chunk(ChunkPos::new(0, 0, 0), &map, &registry, &atlas());
        let b = mesh_chunk(ChunkPos::new(0, 0, 0), &map, &registry, &atlas());
        assert_eq!(a, b);
        for p in &a.cutout.positions {
            assert!((1.6..=3.4).contains(&p[0]) && (1.6..=3.4).contains(&p[2]), "plant left its cell: {p:?}");
        }
        assert!(map.target_box_at(&registry, BlockPos::new(2, 2, 2)).is_some());
        assert!(map.target_box_at(&registry, BlockPos::new(5, 2, 2)).is_none());
        assert!(map.collision_box_at(&registry, BlockPos::new(2, 2, 2)).is_none());
        assert!(map.collision_box_at(&registry, BlockPos::new(5, 2, 2)).is_none());
    }
}
