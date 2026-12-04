//! Renderer-independent mesh buffers.
//!
//! Meshers write into [`MeshData`]; the game layer converts it into a Bevy
//! `Mesh` once. Keeping this type engine-agnostic lets meshing run in
//! background tasks and be unit-tested without a GPU.

use world_core::RenderLayer;

/// Indexed triangle-list geometry with per-vertex position, normal, UV and
/// linear RGBA colour (used as a light multiplier: ambient occlusion).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MeshData {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub colors: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
}

impl MeshData {
    pub fn new() -> Self {
        Self::default()
    }

    /// Pre-allocates room for `quads` quads.
    pub fn with_quad_capacity(quads: usize) -> Self {
        MeshData {
            positions: Vec::with_capacity(quads * 4),
            normals: Vec::with_capacity(quads * 4),
            uvs: Vec::with_capacity(quads * 4),
            colors: Vec::with_capacity(quads * 4),
            indices: Vec::with_capacity(quads * 6),
        }
    }

    pub fn vertex_count(&self) -> usize {
        self.positions.len()
    }

    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }

    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    pub fn clear(&mut self) {
        self.positions.clear();
        self.normals.clear();
        self.uvs.clear();
        self.colors.clear();
        self.indices.clear();
    }

    /// Appends a planar quad. `corners` must be counter-clockwise when seen
    /// from the side the `normal` points to (Bevy's front-face convention),
    /// ordered bottom-left, bottom-right, top-right, top-left.
    pub fn push_quad(&mut self, corners: [[f32; 3]; 4], normal: [f32; 3], uvs: [[f32; 2]; 4]) {
        self.push_quad_shaded(corners, normal, uvs, [1.0; 4]);
    }

    /// Like [`MeshData::push_quad`], with a brightness factor per corner.
    ///
    /// The quad is split along the diagonal through the darker corner pair,
    /// so occlusion gradients stay symmetric instead of showing a crease
    /// (the classic voxel AO anisotropy fix).
    pub fn push_quad_shaded(
        &mut self,
        corners: [[f32; 3]; 4],
        normal: [f32; 3],
        uvs: [[f32; 2]; 4],
        shade: [f32; 4],
    ) {
        let base = u32::try_from(self.positions.len()).expect("mesh exceeds u32 vertex indices");
        self.positions.extend_from_slice(&corners);
        self.normals.extend_from_slice(&[normal; 4]);
        self.uvs.extend_from_slice(&uvs);
        self.colors.extend(shade.map(|s| [s, s, s, 1.0]));
        if shade[0] + shade[2] > shade[1] + shade[3] {
            self.indices.extend_from_slice(&[base + 1, base + 2, base + 3, base + 1, base + 3, base]);
        } else {
            self.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
    }

    /// Appends another mesh (indices are rebased).
    pub fn append(&mut self, other: &MeshData) {
        let base = u32::try_from(self.positions.len()).expect("mesh exceeds u32 vertex indices");
        self.positions.extend_from_slice(&other.positions);
        self.normals.extend_from_slice(&other.normals);
        self.uvs.extend_from_slice(&other.uvs);
        self.colors.extend_from_slice(&other.colors);
        self.indices.extend(other.indices.iter().map(|i| i + base));
    }

    /// Checks internal consistency (equal attribute lengths, indices in range).
    pub fn validate(&self) -> Result<(), String> {
        let n = self.positions.len();
        if self.normals.len() != n || self.uvs.len() != n || self.colors.len() != n {
            return Err(format!(
                "attribute length mismatch: positions {n}, normals {}, uvs {}, colors {}",
                self.normals.len(),
                self.uvs.len(),
                self.colors.len()
            ));
        }
        if !self.indices.len().is_multiple_of(3) {
            return Err(format!("index count {} is not a multiple of 3", self.indices.len()));
        }
        if let Some(bad) = self.indices.iter().find(|&&i| i as usize >= n) {
            return Err(format!("index {bad} out of range ({n} vertices)"));
        }
        Ok(())
    }
}

/// The three render layers of one chunk: opaque geometry, alpha-tested
/// geometry (leaves, plants) and blended geometry (water, ice).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChunkMesh {
    pub opaque: MeshData,
    pub cutout: MeshData,
    pub translucent: MeshData,
}

impl ChunkMesh {
    /// Layer order used by [`ChunkMesh::into_layers`].
    pub const LAYERS: [RenderLayer; 3] = [RenderLayer::Opaque, RenderLayer::Cutout, RenderLayer::Translucent];

    pub fn new() -> Self {
        Self::default()
    }

    pub fn layer(&self, layer: RenderLayer) -> &MeshData {
        match layer {
            RenderLayer::Opaque => &self.opaque,
            RenderLayer::Cutout => &self.cutout,
            RenderLayer::Translucent => &self.translucent,
        }
    }

    pub fn layer_mut(&mut self, layer: RenderLayer) -> &mut MeshData {
        match layer {
            RenderLayer::Opaque => &mut self.opaque,
            RenderLayer::Cutout => &mut self.cutout,
            RenderLayer::Translucent => &mut self.translucent,
        }
    }

    /// Layers in [`ChunkMesh::LAYERS`] order.
    pub fn into_layers(self) -> [(RenderLayer, MeshData); 3] {
        [
            (RenderLayer::Opaque, self.opaque),
            (RenderLayer::Cutout, self.cutout),
            (RenderLayer::Translucent, self.translucent),
        ]
    }

    pub fn triangle_count(&self) -> usize {
        self.opaque.triangle_count() + self.cutout.triangle_count() + self.translucent.triangle_count()
    }

    pub fn is_empty(&self) -> bool {
        self.opaque.is_empty() && self.cutout.is_empty() && self.translucent.is_empty()
    }

    pub fn validate(&self) -> Result<(), String> {
        self.opaque.validate()?;
        self.cutout.validate()?;
        self.translucent.validate()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quad(mesh: &mut MeshData) {
        mesh.push_quad(
            [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]],
            [0.0, 0.0, 1.0],
            [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
        );
    }

    #[test]
    fn push_quad_and_append_rebase_indices() {
        let mut a = MeshData::new();
        quad(&mut a);
        assert_eq!(a.indices, vec![0, 1, 2, 0, 2, 3]);
        let mut b = MeshData::with_quad_capacity(1);
        quad(&mut b);
        a.append(&b);
        assert_eq!(a.vertex_count(), 8);
        assert_eq!(a.triangle_count(), 4);
        assert_eq!(&a.indices[6..], &[4, 5, 6, 4, 6, 7]);
        assert!(a.validate().is_ok());
        a.clear();
        assert!(a.is_empty());
    }

    #[test]
    fn validate_detects_corruption() {
        let mut m = MeshData::new();
        quad(&mut m);
        m.indices.push(99);
        assert!(m.validate().is_err());
        m.indices.truncate(6);
        m.uvs.pop();
        assert!(m.validate().is_err());
    }

    #[test]
    fn shaded_quads_flip_towards_the_darker_diagonal() {
        let corners = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]];
        let uvs = [[0.0; 2]; 4];
        let mut m = MeshData::new();
        m.push_quad_shaded(corners, [0.0, 0.0, 1.0], uvs, [1.0, 1.0, 1.0, 1.0]);
        assert_eq!(m.indices, vec![0, 1, 2, 0, 2, 3]);
        // Corner 3 occluded: split along 1–3 so both triangles share it.
        m.push_quad_shaded(corners, [0.0, 0.0, 1.0], uvs, [1.0, 1.0, 1.0, 0.5]);
        assert_eq!(&m.indices[6..], &[5, 6, 7, 5, 7, 4]);
        assert_eq!(m.colors[7], [0.5, 0.5, 0.5, 1.0]);
        assert!(m.validate().is_ok());
    }
}
