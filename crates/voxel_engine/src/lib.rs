//! Renderer-independent voxel storage, meshing and texture generation.
//!
//! World identity, block definitions, coordinates and chunk dimensions live
//! exclusively in `world_core`. This crate stores `BlockId` values in chunks,
//! samples neighbouring chunks, and produces engine-agnostic mesh buffers.

pub mod atlas;
pub mod block_mesher;
pub mod chunk;
pub mod mesh;
pub mod terrain;
pub mod texture;

pub use atlas::{AtlasLayout, UvRect};
pub use block_mesher::{mesh_block, mesh_block_shaded, visible_faces};
pub use chunk::{
    AO_LEVELS, Chunk, ChunkDimensionsMismatch, ChunkMap, ChunkNeighborhood, ao_level, mesh_chunk,
    mesh_neighborhood,
};
pub use mesh::MeshData;
pub use terrain::{TerrainGenerator, TerrainPalette};
pub use texture::{GeneratedAtlas, RgbaImage, TileStyle, generate_atlas, generate_tile};
