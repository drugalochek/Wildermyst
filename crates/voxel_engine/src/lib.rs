//! Renderer-independent voxel storage, meshing and texture generation.
//!
//! World identity, block definitions, coordinates and chunk dimensions live
//! exclusively in `world_core`. This crate stores `BlockId` values in chunks,
//! samples neighbouring chunks, and produces engine-agnostic mesh buffers.

pub mod atlas;
pub mod block_mesher;
pub mod chunk;
pub mod mesh;
pub mod save;
pub mod sky;
pub mod terrain;
pub mod texture;

pub use atlas::{AtlasLayout, UvRect};
pub use block_mesher::{
    LIQUID_SURFACE, mesh_block, mesh_block_shaded, mesh_box_shaded, mesh_cross, mesh_liquid, visible_faces,
};
pub use chunk::{
    AO_LEVELS, Chunk, ChunkDimensionsMismatch, ChunkMap, ChunkNeighborhood, ao_level, mesh_chunk,
    mesh_neighborhood,
};
pub use mesh::{ChunkMesh, MeshData};
pub use save::{LoadedSave, PlayerSave, SAVE_VERSION, SaveError, WorldEdits, WorldSave};
pub use sky::{SkyState, advance_time, sky_at, sun_direction};
pub use terrain::{Biome, Climate, Column, SEA_LEVEL, TerrainGenerator, TerrainPalette};
pub use texture::{
    GeneratedAtlas, RgbaImage, TileAlpha, TileStyle, generate_atlas, generate_glow_tile, generate_tile,
};
