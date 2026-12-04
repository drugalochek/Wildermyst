//! Renderer-independent mesh buffers.
//!
//! Meshers write into [`MeshData`]; the game layer converts it into a Bevy
//! `Mesh` once. Keeping this type engine-agnostic lets meshing run in
//! background tasks and be unit-tested without a GPU.

/// Indexed triangle-list geometry with per-vertex position, normal and UV.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MeshData {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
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
        self.indices.clear();
    }

    /// Appends a planar quad. `corners` must be counter-clockwise when seen
    /// from the side the `normal` points to (Bevy's front-face convention),
    /// ordered bottom-left, bottom-right, top-right, top-left.
    pub fn push_quad(&mut self, corners: [[f32; 3]; 4], normal: [f32; 3], uvs: [[f32; 2]; 4]) {
        let base = u32::try_from(self.positions.len()).expect("mesh exceeds u32 vertex indices");
        self.positions.extend_from_slice(&corners);
        self.normals.extend_from_slice(&[normal; 4]);
        self.uvs.extend_from_slice(&uvs);
        self.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    /// Appends another mesh (indices are rebased).
    pub fn append(&mut self, other: &MeshData) {
        let base = u32::try_from(self.positions.len()).expect("mesh exceeds u32 vertex indices");
        self.positions.extend_from_slice(&other.positions);
        self.normals.extend_from_slice(&other.normals);
        self.uvs.extend_from_slice(&other.uvs);
        self.indices.extend(other.indices.iter().map(|i| i + base));
    }

    /// Checks internal consistency (equal attribute lengths, indices in range).
    pub fn validate(&self) -> Result<(), String> {
        let n = self.positions.len();
        if self.normals.len() != n || self.uvs.len() != n {
            return Err(format!(
                "attribute length mismatch: positions {n}, normals {}, uvs {}",
                self.normals.len(),
                self.uvs.len()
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
}
