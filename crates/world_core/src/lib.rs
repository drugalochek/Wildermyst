//! # world_core
//!
//! Engine-agnostic foundation of the Wildermyst world. This crate has **no
//! Bevy dependency**: it defines the data model (blocks, shapes, faces,
//! coordinates, chunk configuration, deterministic hashing and noise) and the shared
//! spatial queries (voxel raycasting, box collision) used by the voxel
//! engine, world generation, gameplay and persistence.

pub mod block;
pub mod collision;
pub mod coords;
pub mod face;
pub mod hash;
pub mod noise;
pub mod raycast;
pub mod registry;

pub use block::{
    BlockDefinition, BlockFaceTextures, BlockId, BlockKey, BlockKeyError, BlockShape, CellBox, RenderLayer,
    TextureSlot, VerticalHalf,
};
pub use collision::{Aabb, MoveResult, move_aabb};
pub use coords::{BlockPos, ChunkDimensions, ChunkPos, InvalidChunkEdge, LocalBlockPos};
pub use face::{BlockFace, FaceMask};
pub use noise::{Fbm, value_noise_2d, value_noise_3d};
pub use raycast::{RaycastHit, raycast};
pub use registry::{BlockRegistry, RegistryError};
