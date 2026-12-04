//! Player-made world changes and the save file format.
//!
//! The terrain itself is never stored: it is regenerated from the world
//! seed. A save only holds the *edits* — blocks the player placed or broke —
//! plus a little world and player state. Edits are kept per chunk in
//! [`WorldEdits`] for the whole session, so a chunk that is unloaded and
//! generated again later gets its edits back ([`WorldEdits::apply`]).
//!
//! # File format (version 1, little-endian)
//!
//! ```text
//! magic      8 bytes  "WMSAVE\0" + version byte
//! edge       u32      chunk edge of the stored local coordinates
//! seed       u64      world seed
//! time       f32      time of day, 0..1
//! player     u8       0 = none, 1 = present, followed by
//!                     eye x/y/z, yaw, pitch (5 × f32) and flying (u8)
//! palette    u32 n, then n × (u16 length + UTF-8 block key)
//! chunks     u32 n, then n × (i32 x, y, z, u32 m,
//!                             m × (u8 x, y, z + u16 palette index))
//! ```
//!
//! Blocks are stored by [`world_core::BlockKey`] through the palette, so
//! runtime [`BlockId`]s may change between game versions. Edits whose key is
//! no longer registered are skipped when loading (the generated block stays).

use std::collections::BTreeMap;
use std::fmt;

use world_core::{BlockId, BlockKey, BlockPos, BlockRegistry, ChunkDimensions, ChunkPos, LocalBlockPos};

use crate::chunk::Chunk;

/// Current save format version.
pub const SAVE_VERSION: u8 = 1;
const MAGIC: &[u8; 7] = b"WMSAVE\0";

/// Blocks changed by the player, grouped by chunk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorldEdits {
    dimensions: ChunkDimensions,
    chunks: BTreeMap<ChunkPos, BTreeMap<u32, BlockId>>,
}

impl WorldEdits {
    pub fn new(dimensions: ChunkDimensions) -> Self {
        WorldEdits { dimensions, chunks: BTreeMap::new() }
    }

    pub const fn dimensions(&self) -> ChunkDimensions {
        self.dimensions
    }

    /// Remembers that the block at `position` is now `block`.
    pub fn record(&mut self, position: BlockPos, block: BlockId) {
        let (chunk, local) = self.dimensions.split(position);
        let index = self.dimensions.local_index(local) as u32;
        self.chunks.entry(chunk).or_default().insert(index, block);
    }

    /// The recorded block at `position`, if it was edited.
    pub fn get(&self, position: BlockPos) -> Option<BlockId> {
        let (chunk, local) = self.dimensions.split(position);
        self.chunks.get(&chunk)?.get(&(self.dimensions.local_index(local) as u32)).copied()
    }

    /// Writes the edits of chunk `position` into `chunk` (a freshly generated
    /// one). Returns how many blocks were written.
    pub fn apply(&self, position: ChunkPos, chunk: &mut Chunk) -> usize {
        let Some(edits) = self.chunks.get(&position) else {
            return 0;
        };
        debug_assert_eq!(chunk.dimensions(), self.dimensions);
        for (&index, &block) in edits {
            chunk.set(self.dimensions.local_from_index(index as usize), block);
        }
        edits.len()
    }

    /// Whether chunk `position` has edits.
    pub fn has_chunk(&self, position: ChunkPos) -> bool {
        self.chunks.contains_key(&position)
    }

    /// Edited chunks of the chunk column `(x, z)`, bottom to top.
    pub fn chunks_in_column(&self, x: i32, z: i32) -> impl Iterator<Item = ChunkPos> + '_ {
        self.chunks.keys().copied().filter(move |p| p.x == x && p.z == z)
    }

    /// Number of edited blocks.
    pub fn len(&self) -> usize {
        self.chunks.values().map(BTreeMap::len).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.chunks.is_empty()
    }

    /// Every edit as `(world position, block)`, in chunk order.
    pub fn iter(&self) -> impl Iterator<Item = (BlockPos, BlockId)> + '_ {
        self.chunks.iter().flat_map(move |(&chunk, edits)| {
            edits.iter().map(move |(&index, &block)| {
                (self.dimensions.to_world(chunk, self.dimensions.local_from_index(index as usize)), block)
            })
        })
    }
}

/// Player state stored in a save.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayerSave {
    /// Eye position.
    pub eye: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub flying: bool,
}

/// Everything a save file holds.
#[derive(Clone, Debug, PartialEq)]
pub struct WorldSave {
    pub seed: u64,
    /// Time of day in `0.0..1.0` (0 = midnight, 0.5 = noon).
    pub time_of_day: f32,
    pub player: Option<PlayerSave>,
    pub edits: WorldEdits,
}

/// Why a save could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveError {
    /// Not a Wildermyst save.
    BadMagic,
    /// Written by a newer (or unknown) format version.
    UnsupportedVersion(u8),
    /// The file ends in the middle of a record.
    Truncated,
    /// Structurally invalid data (bad chunk edge, palette index, key …).
    Corrupt(&'static str),
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SaveError::BadMagic => write!(f, "not a Wildermyst save file"),
            SaveError::UnsupportedVersion(v) => write!(f, "unsupported save version {v}"),
            SaveError::Truncated => write!(f, "save file is truncated"),
            SaveError::Corrupt(what) => write!(f, "save file is corrupt: {what}"),
        }
    }
}

impl std::error::Error for SaveError {}

/// Result of [`WorldSave::decode`].
#[derive(Clone, Debug, PartialEq)]
pub struct LoadedSave {
    pub save: WorldSave,
    /// Edits dropped because their block key is not registered any more.
    pub skipped_edits: usize,
}

impl WorldSave {
    /// Serializes the save; block ids are translated to keys via `registry`.
    pub fn encode(&self, registry: &BlockRegistry) -> Vec<u8> {
        let dims = self.edits.dimensions;
        let mut out = Vec::with_capacity(64 + self.edits.len() * 5);
        out.extend_from_slice(MAGIC);
        out.push(SAVE_VERSION);
        out.extend_from_slice(&dims.edge().to_le_bytes());
        out.extend_from_slice(&self.seed.to_le_bytes());
        out.extend_from_slice(&self.time_of_day.to_le_bytes());
        match self.player {
            None => out.push(0),
            Some(p) => {
                out.push(1);
                for v in [p.eye[0], p.eye[1], p.eye[2], p.yaw, p.pitch] {
                    out.extend_from_slice(&v.to_le_bytes());
                }
                out.push(u8::from(p.flying));
            }
        }

        // Palette of the blocks actually used by edits.
        let mut palette: Vec<BlockId> = Vec::new();
        let mut palette_index: BTreeMap<BlockId, u16> = BTreeMap::new();
        for edits in self.edits.chunks.values() {
            for &block in edits.values() {
                palette_index.entry(block).or_insert_with(|| {
                    palette.push(block);
                    (palette.len() - 1) as u16
                });
            }
        }
        out.extend_from_slice(&(palette.len() as u32).to_le_bytes());
        for block in &palette {
            let key = registry.get_or_air(*block).key.as_str().as_bytes();
            out.extend_from_slice(&(key.len() as u16).to_le_bytes());
            out.extend_from_slice(key);
        }

        out.extend_from_slice(&(self.edits.chunks.len() as u32).to_le_bytes());
        for (chunk, edits) in &self.edits.chunks {
            for v in [chunk.x, chunk.y, chunk.z] {
                out.extend_from_slice(&v.to_le_bytes());
            }
            out.extend_from_slice(&(edits.len() as u32).to_le_bytes());
            for (&index, block) in edits {
                let local = dims.local_from_index(index as usize);
                out.extend_from_slice(&[local.x, local.y, local.z]);
                out.extend_from_slice(&palette_index[block].to_le_bytes());
            }
        }
        out
    }

    /// Reads a save written by [`WorldSave::encode`]. Edits are converted to
    /// `dimensions` (the save may use another chunk edge).
    pub fn decode(
        bytes: &[u8],
        registry: &BlockRegistry,
        dimensions: ChunkDimensions,
    ) -> Result<LoadedSave, SaveError> {
        let mut r = Reader { bytes, at: 0 };
        if r.take(MAGIC.len()).map_err(|_| SaveError::BadMagic)? != MAGIC {
            return Err(SaveError::BadMagic);
        }
        let version = r.u8()?;
        if version != SAVE_VERSION {
            return Err(SaveError::UnsupportedVersion(version));
        }
        let stored = ChunkDimensions::new(r.u32()?).map_err(|_| SaveError::Corrupt("chunk edge"))?;
        let seed = r.u64()?;
        let time_of_day = r.f32()?;
        let player = match r.u8()? {
            0 => None,
            1 => {
                let [x, y, z, yaw, pitch] = [r.f32()?, r.f32()?, r.f32()?, r.f32()?, r.f32()?];
                let flying = r.u8()? != 0;
                Some(PlayerSave { eye: [x, y, z], yaw, pitch, flying })
            }
            _ => return Err(SaveError::Corrupt("player flag")),
        };

        let palette_len = r.u32()? as usize;
        let mut palette = Vec::with_capacity(palette_len.min(4096));
        for _ in 0..palette_len {
            let len = r.u16()? as usize;
            let key = std::str::from_utf8(r.take(len)?).map_err(|_| SaveError::Corrupt("block key"))?;
            let key = BlockKey::new(key).map_err(|_| SaveError::Corrupt("block key"))?;
            palette.push(registry.id_of(&key));
        }

        let mut edits = WorldEdits::new(dimensions);
        let mut skipped_edits = 0;
        let chunk_count = r.u32()?;
        for _ in 0..chunk_count {
            let chunk = ChunkPos::new(r.i32()?, r.i32()?, r.i32()?);
            let count = r.u32()?;
            for _ in 0..count {
                let local = LocalBlockPos::new(r.u8()?, r.u8()?, r.u8()?);
                if !stored.contains(local) {
                    return Err(SaveError::Corrupt("local position"));
                }
                let entry = palette.get(r.u16()? as usize).ok_or(SaveError::Corrupt("palette index"))?;
                match entry {
                    Some(block) => edits.record(stored.to_world(chunk, local), *block),
                    None => skipped_edits += 1,
                }
            }
        }
        if r.at != bytes.len() {
            return Err(SaveError::Corrupt("trailing data"));
        }
        Ok(LoadedSave { save: WorldSave { seed, time_of_day, player, edits }, skipped_edits })
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], SaveError> {
        let end =
            self.at.checked_add(n).filter(|&end| end <= self.bytes.len()).ok_or(SaveError::Truncated)?;
        let slice = &self.bytes[self.at..end];
        self.at = end;
        Ok(slice)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], SaveError> {
        Ok(self.take(N)?.try_into().expect("take returns exactly N bytes"))
    }

    fn u8(&mut self) -> Result<u8, SaveError> {
        Ok(self.array::<1>()?[0])
    }

    fn u16(&mut self) -> Result<u16, SaveError> {
        self.array().map(u16::from_le_bytes)
    }

    fn u32(&mut self) -> Result<u32, SaveError> {
        self.array().map(u32::from_le_bytes)
    }

    fn i32(&mut self) -> Result<i32, SaveError> {
        self.array().map(i32::from_le_bytes)
    }

    fn u64(&mut self) -> Result<u64, SaveError> {
        self.array().map(u64::from_le_bytes)
    }

    fn f32(&mut self) -> Result<f32, SaveError> {
        self.array().map(f32::from_le_bytes)
    }
}

#[cfg(test)]
mod tests {
    use world_core::{BlockDefinition, BlockFaceTextures, BlockShape, TextureSlot};

    use super::*;

    fn registry(names: &[&str]) -> (BlockRegistry, Vec<BlockId>) {
        let mut registry = BlockRegistry::new();
        let ids = names
            .iter()
            .map(|name| {
                registry
                    .register(BlockDefinition::solid(
                        BlockKey::new(format!("test:{name}")).unwrap(),
                        *name,
                        BlockShape::Full,
                        BlockFaceTextures::uniform(TextureSlot(0)),
                    ))
                    .unwrap()
            })
            .collect();
        (registry, ids)
    }

    fn dims(edge: u32) -> ChunkDimensions {
        ChunkDimensions::new(edge).unwrap()
    }

    fn sample_save(ids: &[BlockId]) -> WorldSave {
        let mut edits = WorldEdits::new(dims(16));
        edits.record(BlockPos::new(1, 2, 3), ids[0]);
        edits.record(BlockPos::new(-1, -40, 17), ids[1]);
        edits.record(BlockPos::new(100, 70, -100), BlockId::AIR);
        edits.record(BlockPos::new(1, 2, 3), ids[1]); // overwritten
        WorldSave {
            seed: 0xDEAD_BEEF_1234,
            time_of_day: 0.37,
            player: Some(PlayerSave { eye: [1.5, 20.25, -3.0], yaw: 1.0, pitch: -0.5, flying: true }),
            edits,
        }
    }

    #[test]
    fn edits_overwrite_and_apply_to_regenerated_chunks() {
        let (_, ids) = registry(&["a", "b"]);
        let save = sample_save(&ids);
        assert_eq!(save.edits.len(), 3);
        assert_eq!(save.edits.get(BlockPos::new(1, 2, 3)), Some(ids[1]));
        assert_eq!(save.edits.get(BlockPos::new(1, 2, 4)), None);

        let mut chunk = Chunk::new(dims(16));
        chunk.set(LocalBlockPos::new(15, 8, 1), ids[0]);
        // (-1, -40, 17) lies in chunk (-1, -3, 1) at local (15, 8, 1).
        let position = ChunkPos::new(-1, -3, 1);
        assert!(save.edits.has_chunk(position));
        assert_eq!(save.edits.apply(position, &mut chunk), 1);
        assert_eq!(chunk.get(LocalBlockPos::new(15, 8, 1)), Some(ids[1]));
        assert_eq!(save.edits.apply(ChunkPos::new(9, 9, 9), &mut chunk), 0);
        assert_eq!(save.edits.chunks_in_column(-1, 1).collect::<Vec<_>>(), vec![position]);
    }

    #[test]
    fn saves_round_trip() {
        let (registry, ids) = registry(&["a", "b"]);
        let save = sample_save(&ids);
        let bytes = save.encode(&registry);
        let loaded = WorldSave::decode(&bytes, &registry, dims(16)).unwrap();
        assert_eq!(loaded.skipped_edits, 0);
        assert_eq!(loaded.save, save);

        let empty = WorldSave { seed: 1, time_of_day: 0.0, player: None, edits: WorldEdits::new(dims(16)) };
        assert_eq!(WorldSave::decode(&empty.encode(&registry), &registry, dims(16)).unwrap().save, empty);
    }

    #[test]
    fn blocks_are_stored_by_key_not_runtime_id() {
        let (old_registry, old_ids) = registry(&["a", "b"]);
        let bytes = sample_save(&old_ids).encode(&old_registry);
        // A later version registers blocks in another order and dropped `a`.
        let (new_registry, new_ids) = registry(&["c", "b"]);
        let loaded = WorldSave::decode(&bytes, &new_registry, dims(16)).unwrap();
        assert_eq!(loaded.skipped_edits, 0, "`a` was overwritten by `b` before saving");
        assert_eq!(loaded.save.edits.get(BlockPos::new(1, 2, 3)), Some(new_ids[1]));
        assert_eq!(loaded.save.edits.get(BlockPos::new(100, 70, -100)), Some(BlockId::AIR));

        let mut edits = WorldEdits::new(dims(16));
        edits.record(BlockPos::new(0, 0, 0), old_ids[0]);
        let save = WorldSave { seed: 1, time_of_day: 0.5, player: None, edits };
        let loaded = WorldSave::decode(&save.encode(&old_registry), &new_registry, dims(16)).unwrap();
        assert_eq!(loaded.skipped_edits, 1);
        assert!(loaded.save.edits.is_empty());
    }

    #[test]
    fn edits_survive_a_chunk_size_change() {
        let (registry, ids) = registry(&["a", "b"]);
        let save = sample_save(&ids);
        let loaded = WorldSave::decode(&save.encode(&registry), &registry, dims(32)).unwrap().save;
        assert_eq!(loaded.edits.dimensions(), dims(32));
        let mut a: Vec<_> = save.edits.iter().collect();
        let mut b: Vec<_> = loaded.edits.iter().collect();
        a.sort();
        b.sort();
        assert_eq!(a, b);
    }

    #[test]
    fn broken_files_are_rejected() {
        let (registry, ids) = registry(&["a", "b"]);
        let bytes = sample_save(&ids).encode(&registry);
        let decode = |b: &[u8]| WorldSave::decode(b, &registry, dims(16)).map(|_| ());
        assert_eq!(decode(b"hello"), Err(SaveError::BadMagic));
        assert_eq!(decode(b"something else entirely"), Err(SaveError::BadMagic));
        let mut newer = bytes.clone();
        newer[7] = SAVE_VERSION + 1;
        assert_eq!(decode(&newer), Err(SaveError::UnsupportedVersion(SAVE_VERSION + 1)));
        for cut in [8, 20, bytes.len() / 2, bytes.len() - 1] {
            assert_eq!(decode(&bytes[..cut]), Err(SaveError::Truncated), "cut at {cut}");
        }
        let mut longer = bytes.clone();
        longer.push(0);
        assert_eq!(decode(&longer), Err(SaveError::Corrupt("trailing data")));
        let mut bad_edge = bytes;
        bad_edge[8] = 3;
        assert_eq!(decode(&bad_edge), Err(SaveError::Corrupt("chunk edge")));
    }
}
