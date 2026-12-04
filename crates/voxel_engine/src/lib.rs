//! Engine-independent voxel data and deterministic terrain generation.

/// The initial block palette. Air is stored explicitly to keep chunk indexing simple.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum BlockKind {
    Air,
    Grass,
    Dirt,
    Stone,
}

impl BlockKind {
    /// Returns whether this block occupies a solid voxel cell.
    pub const fn is_solid(self) -> bool {
        !matches!(self, Self::Air)
    }
}

/// Integer dimensions of a chunk. All axes must be non-zero.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ChunkDimensions {
    pub x: u32,
    pub y: u32,
    pub z: u32,
}

impl ChunkDimensions {
    pub const DEFAULT: Self = Self { x: 32, y: 32, z: 32 };

    pub const fn new(x: u32, y: u32, z: u32) -> Option<Self> {
        if x == 0 || y == 0 || z == 0 { None } else { Some(Self { x, y, z }) }
    }

    pub fn volume(self) -> Option<usize> {
        (self.x as usize).checked_mul(self.y as usize)?.checked_mul(self.z as usize)
    }
}

/// Chunk position in chunk coordinates, not world-voxel coordinates.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ChunkCoord {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

/// Dense, x-major voxel storage. Out-of-bounds reads return None.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Chunk {
    dimensions: ChunkDimensions,
    blocks: Vec<BlockKind>,
}

impl Chunk {
    pub fn new(dimensions: ChunkDimensions) -> Self {
        let volume = dimensions.volume().expect("chunk volume exceeds addressable memory");
        Self { dimensions, blocks: vec![BlockKind::Air; volume] }
    }

    pub const fn dimensions(&self) -> ChunkDimensions { self.dimensions }

    pub fn get(&self, x: u32, y: u32, z: u32) -> Option<BlockKind> {
        self.index_of(x, y, z).map(|index| self.blocks[index])
    }

    pub fn set(&mut self, x: u32, y: u32, z: u32, block: BlockKind) -> bool {
        if let Some(index) = self.index_of(x, y, z) {
            self.blocks[index] = block;
            true
        } else {
            false
        }
    }

    pub fn blocks(&self) -> &[BlockKind] { &self.blocks }

    fn index_of(&self, x: u32, y: u32, z: u32) -> Option<usize> {
        let d = self.dimensions;
        if x >= d.x || y >= d.y || z >= d.z { return None; }
        Some((y as usize * d.z as usize + z as usize) * d.x as usize + x as usize)
    }
}

/// Seeded height-map terrain generator. It uses integer hashing only, so results
/// are stable across platforms and do not depend on floating-point behavior.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TerrainGenerator {
    seed: u64,
    base_height: i32,
    height_variation: i32,
}

impl TerrainGenerator {
    pub const fn new(seed: u64, base_height: i32, height_variation: i32) -> Self {
        Self { seed, base_height, height_variation: if height_variation < 0 { 0 } else { height_variation } }
    }

    pub fn surface_height(self, world_x: i32, world_z: i32) -> i32 {
        if self.height_variation == 0 { return self.base_height; }
        let hash = coordinate_hash(self.seed, world_x, world_z);
        self.base_height + (hash % (self.height_variation as u64 * 2 + 1)) as i32
            - self.height_variation
    }

    pub fn generate_chunk(self, coord: ChunkCoord, dimensions: ChunkDimensions) -> Chunk {
        let mut chunk = Chunk::new(dimensions);
        let origin_x = coord.x.saturating_mul(dimensions.x as i32);
        let origin_y = coord.y.saturating_mul(dimensions.y as i32);
        let origin_z = coord.z.saturating_mul(dimensions.z as i32);

        for z in 0..dimensions.z {
            for x in 0..dimensions.x {
                let world_x = origin_x.saturating_add(x as i32);
                let world_z = origin_z.saturating_add(z as i32);
                let surface = self.surface_height(world_x, world_z);
                for y in 0..dimensions.y {
                    let world_y = origin_y.saturating_add(y as i32);
                    let block = if world_y > surface {
                        BlockKind::Air
                    } else if world_y == surface {
                        BlockKind::Grass
                    } else if world_y >= surface.saturating_sub(3) {
                        BlockKind::Dirt
                    } else {
                        BlockKind::Stone
                    };
                    chunk.set(x, y, z, block);
                }
            }
        }
        chunk
    }
}

fn coordinate_hash(seed: u64, x: i32, z: i32) -> u64 {
    let mut value = seed
        ^ (x as u32 as u64).wrapping_mul(0x9E37_79B1_85EB_CA87)
        ^ (z as u32 as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    value ^= value >> 30;
    value = value.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    value ^= value >> 27;
    value = value.wrapping_mul(0x94D0_49BB_1331_11EB);
    value ^ (value >> 31)
}

/// One vertex in a chunk mesh. Block identity is retained for material selection.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VoxelVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub block: BlockKind,
}

/// Indexed triangle mesh produced from a chunk.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChunkMesh {
    pub vertices: Vec<VoxelVertex>,
    pub indices: Vec<u32>,
}

impl ChunkMesh {
    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    pub fn quad_count(&self) -> usize {
        self.indices.len() / 6
    }
}

/// Builds a greedy surface mesh. Hidden faces are discarded and coplanar faces
/// of the same block type are merged into rectangles.
pub fn greedy_mesh(chunk: &Chunk) -> ChunkMesh {
    let dimensions = chunk.dimensions();
    let dims = [dimensions.x as usize, dimensions.y as usize, dimensions.z as usize];
    let mut mesh = ChunkMesh::default();

    for axis in 0..3 {
        let u_axis = (axis + 1) % 3;
        let v_axis = (axis + 2) % 3;
        let mut mask = vec![None; dims[u_axis] * dims[v_axis]];

        for slice in 0..dims[axis] {
            for sign in [-1_i32, 1_i32] {
                mask.fill(None);

                for v in 0..dims[v_axis] {
                    for u in 0..dims[u_axis] {
                        let mut position = [0_usize; 3];
                        position[axis] = slice;
                        position[u_axis] = u;
                        position[v_axis] = v;

                        let block = chunk
                            .get(position[0] as u32, position[1] as u32, position[2] as u32)
                            .unwrap_or(BlockKind::Air);
                        if !block.is_solid() {
                            continue;
                        }

                        let neighbor_axis = position[axis] as i32 + sign;
                        let neighbor_is_solid = if neighbor_axis < 0
                            || neighbor_axis >= dims[axis] as i32
                        {
                            false
                        } else {
                            position[axis] = neighbor_axis as usize;
                            chunk
                                .get(
                                    position[0] as u32,
                                    position[1] as u32,
                                    position[2] as u32,
                                )
                                .is_some_and(BlockKind::is_solid)
                        };

                        if !neighbor_is_solid {
                            mask[v * dims[u_axis] + u] = Some(block);
                        }
                    }
                }

                for v in 0..dims[v_axis] {
                    let mut u = 0;
                    while u < dims[u_axis] {
                        let Some(block) = mask[v * dims[u_axis] + u] else {
                            u += 1;
                            continue;
                        };

                        let mut width = 1;
                        while u + width < dims[u_axis]
                            && mask[v * dims[u_axis] + u + width] == Some(block)
                        {
                            width += 1;
                        }

                        let mut height = 1;
                        'height: while v + height < dims[v_axis] {
                            for offset in 0..width {
                                if mask[(v + height) * dims[u_axis] + u + offset] != Some(block) {
                                    break 'height;
                                }
                            }
                            height += 1;
                        }

                        let plane = if sign > 0 { slice + 1 } else { slice };
                        let mut origin = [0.0_f32; 3];
                        origin[axis] = plane as f32;
                        origin[u_axis] = u as f32;
                        origin[v_axis] = v as f32;

                        let mut u_extent = [0.0_f32; 3];
                        u_extent[u_axis] = width as f32;
                        let mut v_extent = [0.0_f32; 3];
                        v_extent[v_axis] = height as f32;

                        let mut corners = [
                            origin,
                            [
                                origin[0] + u_extent[0],
                                origin[1] + u_extent[1],
                                origin[2] + u_extent[2],
                            ],
                            [
                                origin[0] + u_extent[0] + v_extent[0],
                                origin[1] + u_extent[1] + v_extent[1],
                                origin[2] + u_extent[2] + v_extent[2],
                            ],
                            [
                                origin[0] + v_extent[0],
                                origin[1] + v_extent[1],
                                origin[2] + v_extent[2],
                            ],
                        ];

                        if sign < 0 {
                            corners.swap(1, 3);
                        }

                        let mut normal = [0.0_f32; 3];
                        normal[axis] = sign as f32;
                        let first = mesh.vertices.len() as u32;
                        for position in corners {
                            mesh.vertices.push(VoxelVertex {
                                position,
                                normal,
                                block,
                            });
                        }
                        mesh.indices.extend_from_slice(&[
                            first,
                            first + 1,
                            first + 2,
                            first,
                            first + 2,
                            first + 3,
                        ]);

                        for row in 0..height {
                            for column in 0..width {
                                mask[(v + row) * dims[u_axis] + u + column] = None;
                            }
                        }
                        u += width;
                    }
                }
            }
        }
    }

    mesh
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_voxel_mesh_has_six_faces() {
        let dims = ChunkDimensions::new(1, 1, 1).unwrap();
        let mut chunk = Chunk::new(dims);
        chunk.set(0, 0, 0, BlockKind::Stone);
        let mesh = greedy_mesh(&chunk);
        assert_eq!(mesh.quad_count(), 6);
        assert_eq!(mesh.vertices.len(), 24);
        assert_eq!(mesh.indices.len(), 36);
    }

    #[test]
    fn greedy_meshing_merges_a_solid_box_to_six_quads() {
        let dims = ChunkDimensions::new(4, 3, 2).unwrap();
        let mut chunk = Chunk::new(dims);
        for z in 0..2 {
            for y in 0..3 {
                for x in 0..4 {
                    chunk.set(x, y, z, BlockKind::Dirt);
                }
            }
        }
        let mesh = greedy_mesh(&chunk);
        assert_eq!(mesh.quad_count(), 6);
        assert_eq!(mesh.vertices.len(), 24);
    }

    #[test]
    fn empty_chunk_produces_no_geometry() {
        let chunk = Chunk::new(ChunkDimensions::new(3, 3, 3).unwrap());
        assert!(greedy_mesh(&chunk).is_empty());
    }

    #[test]
    fn adjacent_solid_voxels_do_not_emit_internal_face() {
        let dims = ChunkDimensions::new(2, 1, 1).unwrap();
        let mut chunk = Chunk::new(dims);
        chunk.set(0, 0, 0, BlockKind::Stone);
        chunk.set(1, 0, 0, BlockKind::Stone);
        let mesh = greedy_mesh(&chunk);
        assert_eq!(mesh.quad_count(), 6);
    }

    #[test]
    fn initial_block_kinds_have_expected_solidity() {
        assert!(!BlockKind::Air.is_solid());
        for block in [BlockKind::Grass, BlockKind::Dirt, BlockKind::Stone] {
            assert!(block.is_solid());
        }
    }

    #[test]
    fn block_kinds_are_distinct() {
        let blocks = [BlockKind::Air, BlockKind::Grass, BlockKind::Dirt, BlockKind::Stone];
        for (index, block) in blocks.iter().enumerate() {
            assert!(!blocks[index + 1..].contains(block));
        }
    }

    #[test]
    fn chunk_starts_empty_and_supports_bounded_access() {
        let dims = ChunkDimensions::new(4, 3, 2).unwrap();
        let mut chunk = Chunk::new(dims);
        assert_eq!(chunk.blocks().len(), 24);
        assert_eq!(chunk.get(1, 1, 1), Some(BlockKind::Air));
        assert!(chunk.set(1, 1, 1, BlockKind::Stone));
        assert_eq!(chunk.get(1, 1, 1), Some(BlockKind::Stone));
        assert!(!chunk.set(4, 0, 0, BlockKind::Grass));
        assert_eq!(chunk.get(0, 3, 0), None);
    }

    #[test]
    fn chunk_dimensions_reject_zero_and_overflow() {
        assert_eq!(ChunkDimensions::new(0, 1, 1), None);
        assert_eq!(ChunkDimensions::new(2, 3, 4).unwrap().volume(), Some(24));
        assert_eq!(ChunkDimensions::new(u32::MAX, u32::MAX, u32::MAX).unwrap().volume(), None);
    }

    #[test]
    fn terrain_generation_is_deterministic_for_same_seed_and_position() {
        let generator = TerrainGenerator::new(12345, 8, 3);
        let coord = ChunkCoord { x: -1, y: 0, z: 2 };
        let a = generator.generate_chunk(coord, ChunkDimensions::DEFAULT);
        let b = generator.generate_chunk(coord, ChunkDimensions::DEFAULT);
        assert_eq!(a, b);
    }

    #[test]
    fn terrain_generation_changes_with_seed() {
        let dims = ChunkDimensions::new(8, 16, 8).unwrap();
        let coord = ChunkCoord { x: 0, y: 0, z: 0 };
        let a = TerrainGenerator::new(1, 8, 8).generate_chunk(coord, dims);
        let b = TerrainGenerator::new(2, 8, 8).generate_chunk(coord, dims);
        assert_ne!(a, b);
    }

    #[test]
    fn generated_columns_have_grass_dirt_stone_and_air_layers() {
        let dims = ChunkDimensions::new(1, 16, 1).unwrap();
        let chunk = TerrainGenerator::new(7, 8, 0).generate_chunk(
            ChunkCoord { x: 0, y: 0, z: 0 }, dims
        );
        assert_eq!(chunk.get(0, 8, 0), Some(BlockKind::Grass));
        assert_eq!(chunk.get(0, 7, 0), Some(BlockKind::Dirt));
        assert_eq!(chunk.get(0, 4, 0), Some(BlockKind::Stone));
        assert_eq!(chunk.get(0, 9, 0), Some(BlockKind::Air));
    }
}

/// Block rendering and texture primitives.
pub mod atlas;
pub mod block_mesher;
pub mod mesh;
pub mod texture;

pub use atlas::{AtlasLayout, UvRect};
pub use block_mesher::{mesh_block, visible_faces};
pub use mesh::MeshData;
pub use texture::{GeneratedAtlas, RgbaImage, TileStyle, generate_atlas, generate_tile};
