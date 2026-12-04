//! Voxel raycasting: which block is the player looking at?
//!
//! Grid traversal follows Amanatides & Woo ("A Fast Voxel Traversal
//! Algorithm", 1987): the ray visits every cell it passes through, in order,
//! without skipping corners. Each visited cell is asked for its shape box
//! (in cell-local coordinates), so partial blocks such as slabs are hit only
//! where their geometry actually is.

use crate::{BlockFace, BlockPos, CellBox};

/// First block hit by a ray.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RaycastHit {
    /// Cell of the hit block.
    pub block: BlockPos,
    /// Face of the block's shape the ray entered through; `None` when the
    /// ray starts inside the shape.
    pub face: Option<BlockFace>,
    /// Distance from the ray origin to the hit point, in blocks.
    pub distance: f32,
}

impl RaycastHit {
    /// Cell where a block placed against the hit face belongs.
    pub fn place_position(&self) -> Option<BlockPos> {
        self.face.map(|face| self.block.neighbor(face))
    }
}

/// Casts a ray from `origin` along `direction` (any non-zero length) up to
/// `max_distance` blocks and returns the first shape it hits.
///
/// `shape_at` returns the cell-local box of the block in a cell, or `None`
/// for cells the ray passes through (air, unloaded chunks, non-targetable
/// blocks). Returns `None` for zero/non-finite directions or distances.
pub fn raycast(
    origin: [f32; 3],
    direction: [f32; 3],
    max_distance: f32,
    mut shape_at: impl FnMut(BlockPos) -> Option<CellBox>,
) -> Option<RaycastHit> {
    let length =
        (direction[0] * direction[0] + direction[1] * direction[1] + direction[2] * direction[2]).sqrt();
    if !(length > 0.0 && length.is_finite() && max_distance >= 0.0 && max_distance.is_finite()) {
        return None;
    }
    if !origin.iter().all(|c| c.is_finite()) {
        return None;
    }
    let dir = direction.map(|c| c / length);

    let mut cell = origin.map(|c| c.floor() as i32);
    let mut step = [0i32; 3];
    let mut t_max = [f32::INFINITY; 3];
    let mut t_delta = [f32::INFINITY; 3];
    for axis in 0..3 {
        if dir[axis] > 0.0 {
            step[axis] = 1;
            t_delta[axis] = 1.0 / dir[axis];
            t_max[axis] = (cell[axis] as f32 + 1.0 - origin[axis]) / dir[axis];
        } else if dir[axis] < 0.0 {
            step[axis] = -1;
            t_delta[axis] = -1.0 / dir[axis];
            t_max[axis] = (origin[axis] - cell[axis] as f32) / -dir[axis];
        }
    }

    loop {
        let position = BlockPos::new(cell[0], cell[1], cell[2]);
        if let Some(shape) = shape_at(position)
            && let Some((distance, face)) = ray_box(origin, dir, position, shape)
            && distance <= max_distance
        {
            return Some(RaycastHit { block: position, face, distance });
        }

        let axis = if t_max[0] <= t_max[1] && t_max[0] <= t_max[2] {
            0
        } else if t_max[1] <= t_max[2] {
            1
        } else {
            2
        };
        if t_max[axis] > max_distance {
            return None;
        }
        cell[axis] += step[axis];
        t_max[axis] += t_delta[axis];
    }
}

/// Slab-method intersection of a normalized ray with a cell-local box placed
/// in `cell`. Returns the entry distance and entry face.
fn ray_box(
    origin: [f32; 3],
    dir: [f32; 3],
    cell: BlockPos,
    shape: CellBox,
) -> Option<(f32, Option<BlockFace>)> {
    let base = [cell.x as f32, cell.y as f32, cell.z as f32];
    let mut t_near = f32::NEG_INFINITY;
    let mut t_far = f32::INFINITY;
    let mut near_axis = None;
    for axis in 0..3 {
        let min = base[axis] + shape.min[axis];
        let max = base[axis] + shape.max[axis];
        if dir[axis] == 0.0 {
            if origin[axis] < min || origin[axis] > max {
                return None;
            }
            continue;
        }
        let a = (min - origin[axis]) / dir[axis];
        let b = (max - origin[axis]) / dir[axis];
        let (enter, exit) = if a <= b { (a, b) } else { (b, a) };
        if enter > t_near {
            t_near = enter;
            near_axis = Some(axis);
        }
        t_far = t_far.min(exit);
    }
    if t_far < t_near.max(0.0) {
        return None;
    }
    if t_near < 0.0 {
        // Origin is inside the box.
        return Some((0.0, None));
    }
    let face = near_axis.map(|axis| {
        let entering_from_negative_side = dir[axis] > 0.0;
        match (axis, entering_from_negative_side) {
            (0, true) => BlockFace::NegX,
            (0, false) => BlockFace::PosX,
            (1, true) => BlockFace::NegY,
            (1, false) => BlockFace::PosY,
            (_, true) => BlockFace::NegZ,
            (_, false) => BlockFace::PosZ,
        }
    });
    Some((t_near, face))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BlockShape, VerticalHalf};

    fn solid_at(blocks: &[BlockPos]) -> impl FnMut(BlockPos) -> Option<CellBox> + '_ {
        move |p| blocks.contains(&p).then_some(CellBox::UNIT)
    }

    #[test]
    fn hits_block_in_front_through_near_face() {
        let blocks = [BlockPos::new(0, 0, -3)];
        let hit = raycast([0.5, 0.5, 0.5], [0.0, 0.0, -1.0], 10.0, solid_at(&blocks)).unwrap();
        assert_eq!(hit.block, BlockPos::new(0, 0, -3));
        assert_eq!(hit.face, Some(BlockFace::PosZ));
        assert!((hit.distance - 2.5).abs() < 1e-5, "{}", hit.distance);
        assert_eq!(hit.place_position(), Some(BlockPos::new(0, 0, -2)));
    }

    #[test]
    fn respects_max_distance_and_bad_input() {
        let blocks = [BlockPos::new(0, 0, -3)];
        assert!(raycast([0.5, 0.5, 0.5], [0.0, 0.0, -1.0], 2.0, solid_at(&blocks)).is_none());
        assert!(raycast([0.5, 0.5, 0.5], [0.0, 0.0, 0.0], 5.0, solid_at(&blocks)).is_none());
        assert!(raycast([0.5, 0.5, 0.5], [0.0, 0.0, -1.0], f32::INFINITY, solid_at(&blocks)).is_none());
        assert!(raycast([f32::NAN, 0.5, 0.5], [0.0, 0.0, -1.0], 5.0, solid_at(&blocks)).is_none());
    }

    #[test]
    fn negative_coordinates_and_diagonals_do_not_skip_cells() {
        // Looking down diagonally at a floor (top at y = 0) at negative x/z:
        // the ray reaches y = 0 at x = -1.05, z = -1.35.
        let floor: Vec<BlockPos> =
            (-8..0).flat_map(|x| (-8..0).map(move |z| BlockPos::new(x, -1, z))).collect();
        let hit = raycast([-0.3, 1.5, -0.6], [-1.0, -2.0, -1.0], 10.0, solid_at(&floor)).unwrap();
        assert_eq!(hit.block, BlockPos::new(-2, -1, -2));
        assert_eq!(hit.face, Some(BlockFace::PosY));
        assert_eq!(hit.place_position().unwrap().y, 0);
        // Exactly through an edge: the ray must still stop at the first solid cell.
        let wall = [BlockPos::new(1, 0, 0), BlockPos::new(0, 0, 1), BlockPos::new(1, 0, 1)];
        let hit = raycast([0.5, 0.5, 0.5], [1.0, 0.0, 1.0], 10.0, solid_at(&wall)).unwrap();
        assert_ne!(hit.block, BlockPos::new(1, 0, 1));
    }

    #[test]
    fn slabs_are_hit_only_where_their_shape_is() {
        let slab = BlockShape::Slab(VerticalHalf::Bottom).cell_box();
        let shape_at = |p: BlockPos| if p == BlockPos::new(0, 0, -2) { slab } else { None };
        // Passing over the slab's empty upper half misses it.
        assert!(raycast([0.5, 0.75, 0.5], [0.0, 0.0, -1.0], 10.0, shape_at).is_none());
        // Looking down onto it hits its top at y = 0.5.
        let hit = raycast([0.5, 3.0, -1.5], [0.0, -1.0, 0.0], 10.0, shape_at).unwrap();
        assert_eq!(hit.face, Some(BlockFace::PosY));
        assert!((hit.distance - 2.5).abs() < 1e-5);
    }

    #[test]
    fn origin_inside_a_block_hits_it_without_face() {
        let blocks = [BlockPos::new(0, 0, 0)];
        let hit = raycast([0.5, 0.5, 0.5], [1.0, 0.0, 0.0], 5.0, solid_at(&blocks)).unwrap();
        assert_eq!(hit.face, None);
        assert_eq!(hit.distance, 0.0);
        assert_eq!(hit.place_position(), None);
    }
}
