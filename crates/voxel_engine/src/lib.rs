//! Renderer-independent voxel meshing and texture generation.
//!
//! World identity, block definitions, coordinates and chunk dimensions live
//! exclusively in `world_core`. This crate consumes those definitions and
//! produces engine-agnostic mesh buffers for the Bevy integration layer.

pub mod atlas;
pub mod block_mesher;
pub mod mesh;
pub mod texture;

pub use atlas::{AtlasLayout, UvRect};
pub use block_mesher::{mesh_block, visible_faces};
pub use mesh::MeshData;
pub use texture::{GeneratedAtlas, RgbaImage, TileStyle, generate_atlas, generate_tile};
