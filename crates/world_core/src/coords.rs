//! World / chunk / local block coordinates and the configurable chunk size.

use std::fmt;

use crate::face::BlockFace;

/// Absolute block position in the world (integer cell coordinates).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BlockPos {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl BlockPos {
    pub const fn new(x: i32, y: i32, z: i32) -> Self {
        BlockPos { x, y, z }
    }

    /// The neighbouring cell across `face`.
    pub const fn neighbor(self, face: BlockFace) -> Self {
        let [dx, dy, dz] = face.normal();
        BlockPos::new(self.x + dx, self.y + dy, self.z + dz)
    }
}

/// Position of a chunk in chunk units.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ChunkPos {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl ChunkPos {
    pub const fn new(x: i32, y: i32, z: i32) -> Self {
        ChunkPos { x, y, z }
    }
}

/// Block position inside a chunk, each component in `0..edge`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct LocalBlockPos {
    pub x: u8,
    pub y: u8,
    pub z: u8,
}

impl LocalBlockPos {
    pub const fn new(x: u8, y: u8, z: u8) -> Self {
        LocalBlockPos { x, y, z }
    }
}

/// Error for an unsupported chunk edge length.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidChunkEdge(pub u32);

impl fmt::Display for InvalidChunkEdge {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "chunk edge {} is not supported (power of two in {}..={})",
            self.0,
            ChunkDimensions::MIN_EDGE,
            ChunkDimensions::MAX_EDGE
        )
    }
}

impl std::error::Error for InvalidChunkEdge {}

/// Cubic chunk size, configurable at world creation (default 32³).
///
/// The edge must be a power of two in `8..=64`: a power of two keeps
/// world→chunk conversion a shift/mask, the upper bound keeps local
/// coordinates in `u8` and a chunk volume small enough for fast remeshing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ChunkDimensions {
    edge: u32,
    shift: u32,
}

impl Default for ChunkDimensions {
    fn default() -> Self {
        ChunkDimensions::DEFAULT
    }
}

impl ChunkDimensions {
    pub const MIN_EDGE: u32 = 8;
    pub const MAX_EDGE: u32 = 64;
    /// Prototype default: 32×32×32 blocks.
    pub const DEFAULT: ChunkDimensions = ChunkDimensions { edge: 32, shift: 5 };

    pub const fn new(edge: u32) -> Result<Self, InvalidChunkEdge> {
        if edge < Self::MIN_EDGE || edge > Self::MAX_EDGE || !edge.is_power_of_two() {
            return Err(InvalidChunkEdge(edge));
        }
        Ok(ChunkDimensions { edge, shift: edge.trailing_zeros() })
    }

    /// Blocks along one edge.
    #[inline]
    pub const fn edge(self) -> u32 {
        self.edge
    }

    /// Blocks in one chunk.
    #[inline]
    pub const fn volume(self) -> usize {
        (self.edge * self.edge * self.edge) as usize
    }

    /// Chunk containing a world block position (floor division, works for negatives).
    #[inline]
    pub const fn chunk_of(self, pos: BlockPos) -> ChunkPos {
        ChunkPos::new(pos.x >> self.shift, pos.y >> self.shift, pos.z >> self.shift)
    }

    /// Position of `pos` inside its chunk.
    #[inline]
    pub const fn local_of(self, pos: BlockPos) -> LocalBlockPos {
        let mask = (self.edge - 1) as i32;
        LocalBlockPos::new((pos.x & mask) as u8, (pos.y & mask) as u8, (pos.z & mask) as u8)
    }

    /// Splits a world position into chunk and local parts.
    #[inline]
    pub const fn split(self, pos: BlockPos) -> (ChunkPos, LocalBlockPos) {
        (self.chunk_of(pos), self.local_of(pos))
    }

    /// World position of the minimum corner block of `chunk`.
    #[inline]
    pub const fn chunk_origin(self, chunk: ChunkPos) -> BlockPos {
        BlockPos::new(chunk.x << self.shift, chunk.y << self.shift, chunk.z << self.shift)
    }

    /// Inverse of [`ChunkDimensions::split`].
    #[inline]
    pub const fn to_world(self, chunk: ChunkPos, local: LocalBlockPos) -> BlockPos {
        let o = self.chunk_origin(chunk);
        BlockPos::new(o.x + local.x as i32, o.y + local.y as i32, o.z + local.z as i32)
    }

    /// Linear index inside a chunk's block array. Layout: X fastest, then Z, then Y
    /// (horizontal layers are contiguous — friendly to column/heightmap access).
    #[inline]
    pub const fn local_index(self, local: LocalBlockPos) -> usize {
        let e = self.edge as usize;
        local.x as usize + local.z as usize * e + local.y as usize * e * e
    }

    /// Inverse of [`ChunkDimensions::local_index`].
    #[inline]
    pub const fn local_from_index(self, index: usize) -> LocalBlockPos {
        let e = self.edge as usize;
        LocalBlockPos::new((index % e) as u8, (index / (e * e)) as u8, ((index / e) % e) as u8)
    }

    /// Whether `local` lies inside the chunk.
    #[inline]
    pub const fn contains(self, local: LocalBlockPos) -> bool {
        (local.x as u32) < self.edge && (local.y as u32) < self.edge && (local.z as u32) < self.edge
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_edge() {
        assert_eq!(ChunkDimensions::new(32), Ok(ChunkDimensions::DEFAULT));
        assert!(ChunkDimensions::new(8).is_ok());
        assert!(ChunkDimensions::new(64).is_ok());
        assert_eq!(ChunkDimensions::new(4), Err(InvalidChunkEdge(4)));
        assert_eq!(ChunkDimensions::new(48), Err(InvalidChunkEdge(48)));
        assert_eq!(ChunkDimensions::new(128), Err(InvalidChunkEdge(128)));
        assert_eq!(ChunkDimensions::default().volume(), 32 * 32 * 32);
    }

    #[test]
    fn negative_coordinates_floor_into_chunks() {
        let dims = ChunkDimensions::DEFAULT;
        assert_eq!(dims.chunk_of(BlockPos::new(-1, 0, 31)), ChunkPos::new(-1, 0, 0));
        assert_eq!(dims.chunk_of(BlockPos::new(-32, -33, 32)), ChunkPos::new(-1, -2, 1));
        assert_eq!(dims.local_of(BlockPos::new(-1, -32, 33)), LocalBlockPos::new(31, 0, 1));
    }

    #[test]
    fn split_roundtrip() {
        for edge in [8, 16, 32, 64] {
            let dims = ChunkDimensions::new(edge).unwrap();
            for x in (-70..70).step_by(7) {
                for y in (-70..70).step_by(11) {
                    for z in (-70..70).step_by(13) {
                        let pos = BlockPos::new(x, y, z);
                        let (chunk, local) = dims.split(pos);
                        assert!(dims.contains(local));
                        assert_eq!(dims.to_world(chunk, local), pos);
                    }
                }
            }
        }
    }

    #[test]
    fn local_index_roundtrip_and_bounds() {
        let dims = ChunkDimensions::new(16).unwrap();
        for index in 0..dims.volume() {
            assert_eq!(dims.local_index(dims.local_from_index(index)), index);
        }
        assert_eq!(dims.local_index(LocalBlockPos::new(15, 15, 15)), dims.volume() - 1);
        assert_eq!(dims.local_index(LocalBlockPos::new(1, 0, 0)), 1);
        assert_eq!(dims.local_index(LocalBlockPos::new(0, 0, 1)), 16);
        assert_eq!(dims.local_index(LocalBlockPos::new(0, 1, 0)), 256);
    }

    #[test]
    fn neighbor_follows_face_normal() {
        let p = BlockPos::new(5, -3, 0);
        assert_eq!(p.neighbor(BlockFace::PosY), BlockPos::new(5, -2, 0));
        assert_eq!(p.neighbor(BlockFace::NegZ), BlockPos::new(5, -3, -1));
    }
}
