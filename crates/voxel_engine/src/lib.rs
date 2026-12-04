//! Renderer-independent voxel storage, meshing and texture generation.
//!
//! World identity, block definitions, coordinates and chunk dimensions live
//! exclusively in `world_core`. This crate stores `BlockId` values in chunks,
//! samples neighbouring chunks, and produces engine-agnostic mesh buffers.

pub mod atlas;
pub mod block_mesher;
pub mod chunk;
pub mod mesh;
pub mod texture;

pub use atlas::{AtlasLayout, UvRect};
pub use block_mesher::{mesh_block, visible_faces};
pub use chunk::{Chunk, ChunkDimensionsMismatch, ChunkMap, mesh_chunk};
pub use mesh::MeshData;
pub use texture::{GeneratedAtlas, RgbaImage, TileStyle, generate_atlas, generate_tile};
