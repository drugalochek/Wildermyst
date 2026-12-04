//! Axis-aligned box movement against voxel shapes.
//!
//! The player (and later mobs and items) is an [`Aabb`]. A move is resolved
//! one axis at a time — Y first, then X, then Z — clipping the motion
//! against every solid cell shape in the swept region. Resolving per axis
//! gives the familiar "slide along walls" behaviour and reports which axes
//! were blocked (a blocked downward Y move means the body is on the ground).

use crate::{BlockPos, CellBox};

/// Gap kept between touching boxes so floating-point error never makes a
/// resting body overlap the surface it stands on.
pub const CONTACT_EPSILON: f32 = 1e-4;

/// World-space axis-aligned bounding box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    pub min: [f32; 3],
    pub max: [f32; 3],
}

impl Aabb {
    /// Box standing on `feet` (bottom centre) with the given width and height.
    pub fn from_feet(feet: [f32; 3], width: f32, height: f32) -> Self {
        let half = width * 0.5;
        Aabb {
            min: [feet[0] - half, feet[1], feet[2] - half],
            max: [feet[0] + half, feet[1] + height, feet[2] + half],
        }
    }

    /// Bottom-centre point.
    pub fn feet(&self) -> [f32; 3] {
        [(self.min[0] + self.max[0]) * 0.5, self.min[1], (self.min[2] + self.max[2]) * 0.5]
    }

    pub fn translated(&self, offset: [f32; 3]) -> Self {
        Aabb {
            min: [self.min[0] + offset[0], self.min[1] + offset[1], self.min[2] + offset[2]],
            max: [self.max[0] + offset[0], self.max[1] + offset[1], self.max[2] + offset[2]],
        }
    }

    /// Strict overlap (touching boxes do not intersect).
    pub fn intersects(&self, other: &Aabb) -> bool {
        (0..3).all(|axis| self.min[axis] < other.max[axis] && self.max[axis] > other.min[axis])
    }

    /// World box of a cell-local shape placed in `cell`.
    pub fn of_cell(cell: BlockPos, shape: CellBox) -> Self {
        let base = [cell.x as f32, cell.y as f32, cell.z as f32];
        Aabb {
            min: [base[0] + shape.min[0], base[1] + shape.min[1], base[2] + shape.min[2]],
            max: [base[0] + shape.max[0], base[1] + shape.max[1], base[2] + shape.max[2]],
        }
    }
}

/// Outcome of [`move_aabb`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MoveResult {
    /// Motion actually applied.
    pub offset: [f32; 3],
    /// Axes on which the requested motion was cut short.
    pub blocked: [bool; 3],
}

impl MoveResult {
    /// The body was moving down and landed on something.
    pub fn landed(&self, requested: [f32; 3]) -> bool {
        self.blocked[1] && requested[1] < 0.0
    }
}

/// Moves `aabb` by `delta`, stopping at solid cell shapes.
///
/// `shape_at` returns the collision box of a cell (cell-local), or `None`
/// for cells that can be walked through. Shapes the box already overlaps are
/// ignored, so a body stuck inside a freshly placed block can move out.
pub fn move_aabb(
    aabb: Aabb,
    delta: [f32; 3],
    mut shape_at: impl FnMut(BlockPos) -> Option<CellBox>,
) -> MoveResult {
    let mut current = aabb;
    let mut offset = [0.0f32; 3];
    let mut blocked = [false; 3];
    for axis in [1usize, 0, 2] {
        let requested = delta[axis];
        if requested == 0.0 || !requested.is_finite() {
            continue;
        }
        let allowed = clip_axis(&current, axis, requested, &mut shape_at);
        if allowed != requested {
            blocked[axis] = true;
        }
        offset[axis] = allowed;
        current.min[axis] += allowed;
        current.max[axis] += allowed;
    }
    MoveResult { offset, blocked }
}

fn clip_axis(
    body: &Aabb,
    axis: usize,
    requested: f32,
    shape_at: &mut impl FnMut(BlockPos) -> Option<CellBox>,
) -> f32 {
    let mut swept = *body;
    if requested > 0.0 {
        swept.max[axis] += requested;
    } else {
        swept.min[axis] += requested;
    }
    // Cells overlapping the swept region (one cell of margin for shapes that
    // touch the region boundary is unnecessary: touching does not block).
    let lo = swept.min.map(|v| v.floor() as i32);
    let hi = swept.max.map(|v| v.ceil() as i32);

    let mut allowed = requested;
    for x in lo[0]..hi[0] {
        for y in lo[1]..hi[1] {
            for z in lo[2]..hi[2] {
                let cell = BlockPos::new(x, y, z);
                let Some(shape) = shape_at(cell) else {
                    continue;
                };
                let solid = Aabb::of_cell(cell, shape);
                // Must overlap on the two other axes to be in the way.
                let in_way = (0..3).filter(|&other| other != axis).all(|other| {
                    body.max[other] > solid.min[other] + CONTACT_EPSILON
                        && body.min[other] < solid.max[other] - CONTACT_EPSILON
                });
                if !in_way {
                    continue;
                }
                if requested > 0.0 {
                    if solid.min[axis] >= body.max[axis] - CONTACT_EPSILON {
                        let gap = (solid.min[axis] - body.max[axis] - CONTACT_EPSILON).max(0.0);
                        allowed = allowed.min(gap);
                    }
                } else if solid.max[axis] <= body.min[axis] + CONTACT_EPSILON {
                    let gap = (solid.max[axis] - body.min[axis] + CONTACT_EPSILON).min(0.0);
                    allowed = allowed.max(gap);
                }
            }
        }
    }
    allowed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BlockShape, VerticalHalf};

    const WIDTH: f32 = 0.6;
    const HEIGHT: f32 = 1.8;

    /// Infinite floor: every cell with y < 0 is solid.
    fn floor(p: BlockPos) -> Option<CellBox> {
        (p.y < 0).then_some(CellBox::UNIT)
    }

    #[test]
    fn falling_body_lands_on_floor() {
        let body = Aabb::from_feet([0.5, 3.0, 0.5], WIDTH, HEIGHT);
        let delta = [0.0, -10.0, 0.0];
        let result = move_aabb(body, delta, floor);
        assert!(result.landed(delta));
        let feet = body.translated(result.offset).feet();
        assert!(feet[1] >= 0.0 && feet[1] < 0.001, "feet at {}", feet[1]);
    }

    #[test]
    fn resting_body_walks_freely_and_slides_along_walls() {
        let wall = |p: BlockPos| if p.y < 0 || p.x == 2 { Some(CellBox::UNIT) } else { None };
        let body = Aabb::from_feet([0.5, CONTACT_EPSILON, 0.5], WIDTH, HEIGHT);
        // Walking along the floor is not blocked by the floor itself.
        let along = move_aabb(body, [0.0, 0.0, -3.0], wall);
        assert_eq!(along.blocked, [false; 3]);
        assert_eq!(along.offset[2], -3.0);
        // Diagonal into the wall: X is clipped, Z keeps going.
        let diagonal = move_aabb(body, [5.0, 0.0, 1.0], wall);
        assert!(diagonal.blocked[0] && !diagonal.blocked[2]);
        let moved = body.translated(diagonal.offset);
        assert!(moved.max[0] <= 2.0 && moved.max[0] > 1.99, "{}", moved.max[0]);
        assert_eq!(diagonal.offset[2], 1.0);
    }

    #[test]
    fn head_hits_ceiling() {
        let ceiling = |p: BlockPos| (p.y == 3).then_some(CellBox::UNIT);
        let body = Aabb::from_feet([0.5, 0.0, 0.5], WIDTH, HEIGHT);
        let result = move_aabb(body, [0.0, 2.0, 0.0], ceiling);
        assert!(result.blocked[1]);
        assert!(!result.landed([0.0, 2.0, 0.0]));
        assert!(body.translated(result.offset).max[1] <= 3.0);
    }

    #[test]
    fn slabs_collide_at_half_height() {
        let slab = BlockShape::Slab(VerticalHalf::Bottom).cell_box();
        let shape_at = |p: BlockPos| (p == BlockPos::new(0, 0, 0)).then_some(slab).flatten();
        let body = Aabb::from_feet([0.5, 2.0, 0.5], WIDTH, HEIGHT);
        let result = move_aabb(body, [0.0, -5.0, 0.0], shape_at);
        let feet = body.translated(result.offset).feet();
        assert!((feet[1] - 0.5).abs() < 0.001, "feet at {}", feet[1]);
    }

    #[test]
    fn body_inside_a_block_can_escape() {
        let inside = |p: BlockPos| (p == BlockPos::new(0, 0, 0)).then_some(CellBox::UNIT);
        let body = Aabb::from_feet([0.5, 0.2, 0.5], WIDTH, HEIGHT);
        let result = move_aabb(body, [0.0, 2.0, 0.0], inside);
        assert_eq!(result.blocked, [false; 3]);
    }

    #[test]
    fn fast_fall_does_not_tunnel_through_thin_floor() {
        let thin = |p: BlockPos| (p.y == -50).then_some(CellBox::UNIT);
        let body = Aabb::from_feet([0.5, 0.0, 0.5], WIDTH, HEIGHT);
        let result = move_aabb(body, [0.0, -200.0, 0.0], thin);
        assert!(result.blocked[1]);
        assert!((body.translated(result.offset).min[1] + 49.0).abs() < 0.001);
    }
}
