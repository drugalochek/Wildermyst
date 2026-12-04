//! # world_core
//!
//! Engine-agnostic foundation of the Wildermyst world. This crate has **no
//! Bevy dependency**: it defines the data model (blocks, shapes, faces,
//! coordinates, chunk configuration, deterministic hashing) shared by the
//! voxel engine, world generation, gameplay and persistence.

pub mod block;
pub mod coords;
pub mod face;
pub mod hash;
pub mod registry;

pub use block::{
    BlockDefinition, BlockFaceTextures, BlockId, BlockKey, BlockKeyError, BlockShape, CellBox, RenderLayer,
    TextureSlot, VerticalHalf,
};
pub use coords::{BlockPos, ChunkDimensions, ChunkPos, InvalidChunkEdge, LocalBlockPos};
pub use face::{BlockFace, FaceMask};
pub use registry::{BlockRegistry, RegistryError};
