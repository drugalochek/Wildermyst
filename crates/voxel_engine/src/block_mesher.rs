//! Meshing of a single block cell.
//!
//! This is the building block for the upcoming chunk mesher: the chunk
//! mesher decides *which* faces are visible (neighbour occlusion, later
//! greedy merging of coplanar full faces); this module turns one cell and a
//! visibility mask into quads. Partial shapes (slabs) get UVs cropped to
//! the covered part of the tile, so textures keep their pixel scale.

use world_core::{BlockDefinition, BlockFace, CellBox, FaceMask};

use crate::atlas::{AtlasLayout, UvRect};
use crate::mesh::MeshData;

/// Faces of `def` that must be drawn when the neighbour across each face is
/// described by `neighbor(face)` (`None` = nothing there / not loaded → draw).
///
/// A face is hidden only if it lies on the cell boundary *and* the neighbour
/// fully covers the opposite side, or both blocks are of the same type that
/// culls against itself (water next to water, leaves next to leaves).
pub fn visible_faces<'a>(
    def: &BlockDefinition,
    mut neighbor: impl FnMut(BlockFace) -> Option<&'a BlockDefinition>,
) -> FaceMask {
    if def.is_empty() {
        return FaceMask::NONE;
    }
    BlockFace::ALL
        .into_iter()
        .filter(|&face| {
            let hidden = neighbor(face).is_some_and(|n| def.hidden_by(face, n));
            !hidden
        })
        .collect()
}

/// Appends the visible faces of `def`, placed with its cell minimum corner at `origin`.
pub fn mesh_block(
    def: &BlockDefinition,
    origin: [f32; 3],
    visible: FaceMask,
    atlas: &AtlasLayout,
    out: &mut MeshData,
) {
    mesh_block_shaded(def, origin, visible, atlas, out, |_, _| 1.0);
}

/// Like [`mesh_block`]; `shade(face, corner)` returns the brightness of the
/// face corner at cell-local position `corner` (ambient occlusion).
pub fn mesh_block_shaded(
    def: &BlockDefinition,
    origin: [f32; 3],
    visible: FaceMask,
    atlas: &AtlasLayout,
    out: &mut MeshData,
    shade: impl FnMut(BlockFace, [f32; 3]) -> f32,
) {
    let Some(cell) = def.shape.cell_box() else {
        return;
    };
    mesh_box_shaded(def, cell, origin, visible, atlas, out, shade);
}

/// Like [`mesh_block_shaded`] but with an explicit box inside the cell
/// (e.g. a liquid whose surface sits below the top of the cell).
pub fn mesh_box_shaded(
    def: &BlockDefinition,
    cell: CellBox,
    origin: [f32; 3],
    visible: FaceMask,
    atlas: &AtlasLayout,
    out: &mut MeshData,
    mut shade: impl FnMut(BlockFace, [f32; 3]) -> f32,
) {
    for face in visible.iter() {
        let (corners, uvs) = face_quad(face, cell, atlas.uv_rect(def.textures.get(face)));
        let shades = corners.map(|corner| shade(face, corner));
        let corners = corners.map(|[x, y, z]| [x + origin[0], y + origin[1], z + origin[2]]);
        out.push_quad_shaded(corners, face.normal_f32(), uvs, shades);
    }
}

/// Height of a liquid surface that has no more liquid above it.
pub const LIQUID_SURFACE: f32 = 0.875;

/// Meshes a liquid cell. Its top sits at [`LIQUID_SURFACE`] unless the same
/// liquid continues above (`covered`), and the surface is two-sided so it
/// can also be seen from under water.
pub fn mesh_liquid(
    def: &BlockDefinition,
    origin: [f32; 3],
    visible: FaceMask,
    covered: bool,
    atlas: &AtlasLayout,
    out: &mut MeshData,
) {
    let mut cell = CellBox::UNIT;
    let mut visible = visible;
    if !covered {
        cell.max[1] = LIQUID_SURFACE;
        // The lowered surface is always open to the cell above.
        visible.insert(BlockFace::PosY);
    }
    mesh_box_shaded(def, cell, origin, visible, atlas, out, |_, _| 1.0);
    if !covered {
        let (corners, uvs) =
            face_quad(BlockFace::PosY, cell, atlas.uv_rect(def.textures.get(BlockFace::PosY)));
        let [a, b, c, d] = corners.map(|[x, y, z]| [x + origin[0], y + origin[1], z + origin[2]]);
        let [ua, ub, uc, ud] = uvs;
        out.push_quad([d, c, b, a], [0.0, -1.0, 0.0], [ud, uc, ub, ua]);
    }
}

/// Inset of the crossed plant quads from the cell corners (diagonal ≈ 1 block).
const CROSS_INSET: f32 = 0.146_446_6;

/// Meshes a crossed-quad plant: two vertical diagonal quads, each visible
/// from both sides. `jitter` shifts it horizontally (breaks up the grid),
/// `shade` is the brightness at the foot and at the tip.
pub fn mesh_cross(
    def: &BlockDefinition,
    origin: [f32; 3],
    jitter: [f32; 2],
    atlas: &AtlasLayout,
    out: &mut MeshData,
    shade: [f32; 2],
) {
    let rect = atlas.uv_rect(def.textures.get(BlockFace::PosX));
    let (lo, hi) = (CROSS_INSET, 1.0 - CROSS_INSET);
    let [ox, oy, oz] = origin;
    let (ox, oz) = (ox + jitter[0], oz + jitter[1]);
    let at = |x: f32, y: f32, z: f32| [ox + x, oy + y, oz + z];
    let uvs = [rect.lerp(0.0, 1.0), rect.lerp(1.0, 1.0), rect.lerp(1.0, 0.0), rect.lerp(0.0, 0.0)];
    let shades = [shade[0], shade[0], shade[1], shade[1]];
    let s = std::f32::consts::FRAC_1_SQRT_2;
    // Counter-clockwise [a, b, c, d] faces (-dz, 0, dx) for a quad from `from` to `to`.
    for (from, to, normal) in [((lo, lo), (hi, hi), [-s, 0.0, s]), ((lo, hi), (hi, lo), [s, 0.0, s])] {
        let [a, b, c, d] =
            [at(from.0, 0.0, from.1), at(to.0, 0.0, to.1), at(to.0, 1.0, to.1), at(from.0, 1.0, from.1)];
        let [ua, ub, uc, ud] = uvs;
        let [sa, sb, sc, sd] = shades;
        out.push_quad_shaded([a, b, c, d], normal, uvs, shades);
        // Mirrored back side.
        out.push_quad_shaded([b, a, d, c], normal.map(|v| -v), [ub, ua, ud, uc], [sb, sa, sd, sc]);
    }
}

/// Cell-local corners (CCW from outside: bottom-left, bottom-right,
/// top-right, top-left) and UVs of one face of `cell`.
fn face_quad(face: BlockFace, cell: CellBox, rect: UvRect) -> ([[f32; 3]; 4], [[f32; 2]; 4]) {
    let [x0, y0, z0] = cell.min;
    let [x1, y1, z1] = cell.max;
    let corners = match face {
        BlockFace::PosZ => [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]],
        BlockFace::NegZ => [[x1, y0, z0], [x0, y0, z0], [x0, y1, z0], [x1, y1, z0]],
        BlockFace::PosX => [[x1, y0, z1], [x1, y0, z0], [x1, y1, z0], [x1, y1, z1]],
        BlockFace::NegX => [[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]],
        BlockFace::PosY => [[x0, y1, z1], [x1, y1, z1], [x1, y1, z0], [x0, y1, z0]],
        BlockFace::NegY => [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]],
    };
    // Tile coordinates (s → right, t → down) derived from the cell-local
    // position, so a slab shows exactly the matching half of the texture.
    let uvs = corners.map(|[x, y, z]| {
        let (s, t) = match face {
            BlockFace::PosZ => (x, 1.0 - y),
            BlockFace::NegZ => (1.0 - x, 1.0 - y),
            BlockFace::PosX => (1.0 - z, 1.0 - y),
            BlockFace::NegX => (z, 1.0 - y),
            BlockFace::PosY => (x, z),
            BlockFace::NegY => (x, 1.0 - z),
        };
        rect.lerp(s, t)
    });
    (corners, uvs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use world_core::{BlockFaceTextures, BlockKey, BlockShape, TextureSlot, VerticalHalf};

    fn block(shape: BlockShape) -> BlockDefinition {
        BlockDefinition::solid(
            BlockKey::new("wildermyst:test").unwrap(),
            "Test",
            shape,
            BlockFaceTextures::top_side_bottom(TextureSlot(0), TextureSlot(1), TextureSlot(2)),
        )
    }

    fn atlas() -> AtlasLayout {
        AtlasLayout { columns: 2, rows: 2, tile_size: 16 }
    }

    fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
        [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
    }

    fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
        [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
    }

    #[test]
    fn full_block_has_24_vertices_and_ccw_outward_triangles() {
        let mut mesh = MeshData::new();
        mesh_block(&block(BlockShape::Full), [10.0, 0.0, -3.0], FaceMask::ALL, &atlas(), &mut mesh);
        assert!(mesh.validate().is_ok());
        assert_eq!(mesh.vertex_count(), 24);
        assert_eq!(mesh.triangle_count(), 12);
        for tri in mesh.indices.chunks(3) {
            let [a, b, c] = [tri[0], tri[1], tri[2]].map(|i| mesh.positions[i as usize]);
            let n = cross(sub(b, a), sub(c, a));
            let expected = mesh.normals[tri[0] as usize];
            let dot = n[0] * expected[0] + n[1] * expected[1] + n[2] * expected[2];
            assert!(dot > 0.0, "triangle {tri:?} is not CCW w.r.t. its normal");
        }
        for p in &mesh.positions {
            assert!(
                (10.0..=11.0).contains(&p[0]) && (0.0..=1.0).contains(&p[1]) && (-3.0..=-2.0).contains(&p[2])
            );
        }
    }

    #[test]
    fn faces_use_their_texture_tiles() {
        let mut top = MeshData::new();
        let mask = |f| [f].into_iter().collect::<FaceMask>();
        mesh_block(&block(BlockShape::Full), [0.0; 3], mask(BlockFace::PosY), &atlas(), &mut top);
        assert!(top.uvs.iter().all(|uv| uv[0] <= 0.5 && uv[1] <= 0.5), "top uses tile 0");
        let mut side = MeshData::new();
        mesh_block(&block(BlockShape::Full), [0.0; 3], mask(BlockFace::PosX), &atlas(), &mut side);
        assert!(side.uvs.iter().all(|uv| uv[0] >= 0.5 && uv[1] <= 0.5), "side uses tile 1");
        // Upright side texture: top edge of the face maps to the top of the tile.
        let top_left = side.positions.iter().zip(&side.uvs).find(|(p, _)| p[1] == 1.0).unwrap().1;
        assert_eq!(top_left[1], 0.0);
    }

    #[test]
    fn slab_side_uv_is_cropped_to_lower_half() {
        let mut mesh = MeshData::new();
        let slab = block(BlockShape::Slab(VerticalHalf::Bottom));
        mesh_block(&slab, [0.0; 3], [BlockFace::NegZ].into_iter().collect(), &atlas(), &mut mesh);
        let vs: Vec<f32> = mesh.uvs.iter().map(|uv| uv[1]).collect();
        // Tile 1 spans v ∈ [0, 0.5]; the lower half of the tile is v ∈ [0.25, 0.5].
        assert!(vs.iter().all(|&v| (0.25..=0.5).contains(&v)), "{vs:?}");
        assert!(mesh.positions.iter().all(|p| p[1] <= 0.5));
    }

    #[test]
    fn visibility_respects_neighbour_shapes() {
        let full = block(BlockShape::Full);
        let slab = block(BlockShape::Slab(VerticalHalf::Bottom));
        // Full block surrounded by full blocks: nothing visible.
        assert!(visible_faces(&full, |_| Some(&full)).is_empty());
        // Nothing around: everything visible.
        assert_eq!(visible_faces(&full, |_| None), FaceMask::ALL);
        // Full block with a bottom slab on top: the slab's underside covers our top face.
        let below_slab =
            visible_faces(&full, |f| if f == BlockFace::PosY { Some(&slab) } else { Some(&full) });
        assert!(below_slab.is_empty());
        // Full block with a bottom slab beside it: the slab does not cover the whole side.
        let beside = visible_faces(&full, |f| if f == BlockFace::PosX { Some(&slab) } else { Some(&full) });
        assert_eq!(beside.iter().collect::<Vec<_>>(), vec![BlockFace::PosX]);
        // A bottom slab's top face is inside the cell and can never be hidden.
        let slab_mask = visible_faces(&slab, |_| Some(&full));
        assert_eq!(slab_mask.iter().collect::<Vec<_>>(), vec![BlockFace::PosY]);
    }
}
