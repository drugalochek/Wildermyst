//! Conversion of engine-agnostic voxel data into Bevy render assets.
//!
//! The only place where `voxel_engine` types meet Bevy GPU types.

use bevy::asset::RenderAssetUsages;
use bevy::image::{Image, ImageSampler};
use bevy::mesh::{Indices, Mesh};
use bevy::render::render_resource::{Extent3d, PrimitiveTopology, TextureDimension, TextureFormat};
use voxel_engine::{MeshData, RgbaImage};

/// Uploads [`MeshData`] as a triangle-list [`Mesh`].
///
/// The CPU copy is dropped after upload (`RENDER_WORLD` only): chunk meshes
/// are rebuilt from voxel data, never read back.
pub fn mesh_from_data(data: MeshData) -> Mesh {
    debug_assert!(data.validate().is_ok(), "{:?}", data.validate());
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, data.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, data.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, data.uvs)
        // Ambient occlusion; `StandardMaterial` multiplies it into the base colour.
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, data.colors)
        .with_inserted_indices(Indices::U32(data.indices))
}

/// Uploads an sRGB RGBA8 image with nearest-neighbour sampling —
/// crisp pixel-art texels are part of the Wildermyst voxel look.
pub fn pixel_art_image(img: RgbaImage) -> Image {
    let mut image = Image::new(
        Extent3d { width: img.width, height: img.height, depth_or_array_layers: 1 },
        TextureDimension::D2,
        img.pixels,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::nearest();
    image
}
