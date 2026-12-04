//! Layout of the block texture atlas: maps a [`TextureSlot`] to a UV rectangle.
//!
//! The atlas is a grid of square tiles. It is a prototype solution; the
//! layout API is kept narrow so it can later be swapped for a texture array
//! (no bleeding, per-layer mipmaps) without touching the meshers.

use world_core::TextureSlot;

/// UV rectangle of one tile; `v` grows downwards (image convention).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UvRect {
    pub u0: f32,
    pub v0: f32,
    pub u1: f32,
    pub v1: f32,
}

impl UvRect {
    /// Point inside the tile for normalized tile coordinates `s, t ∈ [0, 1]`
    /// (`s` → right, `t` → down).
    #[inline]
    pub fn lerp(self, s: f32, t: f32) -> [f32; 2] {
        [self.u0 + (self.u1 - self.u0) * s, self.v0 + (self.v1 - self.v0) * t]
    }
}

/// Grid of `columns × rows` tiles of `tile_size` pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AtlasLayout {
    pub columns: u32,
    pub rows: u32,
    pub tile_size: u32,
}

impl AtlasLayout {
    /// Smallest square-ish grid that holds `tiles` tiles.
    pub fn for_tile_count(tiles: u32, tile_size: u32) -> Self {
        assert!(tile_size > 0, "tile size must be positive");
        let tiles = tiles.max(1);
        let columns = (tiles as f64).sqrt().ceil() as u32;
        let rows = tiles.div_ceil(columns);
        AtlasLayout { columns, rows, tile_size }
    }

    pub fn capacity(self) -> u32 {
        self.columns * self.rows
    }

    pub fn width_px(self) -> u32 {
        self.columns * self.tile_size
    }

    pub fn height_px(self) -> u32 {
        self.rows * self.tile_size
    }

    /// Pixel offset of the top-left corner of `slot`.
    pub fn tile_origin_px(self, slot: TextureSlot) -> (u32, u32) {
        let i = u32::from(slot.0);
        ((i % self.columns) * self.tile_size, (i / self.columns) * self.tile_size)
    }

    /// UV rectangle of `slot`. Slots outside the atlas map to slot 0.
    pub fn uv_rect(self, slot: TextureSlot) -> UvRect {
        let slot = if u32::from(slot.0) < self.capacity() { slot } else { TextureSlot(0) };
        let (x, y) = self.tile_origin_px(slot);
        let (w, h) = (self.width_px() as f32, self.height_px() as f32);
        UvRect {
            u0: x as f32 / w,
            v0: y as f32 / h,
            u1: (x + self.tile_size) as f32 / w,
            v1: (y + self.tile_size) as f32 / h,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_sizing() {
        let a = AtlasLayout::for_tile_count(5, 16);
        assert_eq!((a.columns, a.rows), (3, 2));
        assert_eq!((a.width_px(), a.height_px()), (48, 32));
        assert_eq!(AtlasLayout::for_tile_count(4, 16).capacity(), 4);
        assert_eq!(AtlasLayout::for_tile_count(0, 16).capacity(), 1);
    }

    #[test]
    fn uv_rects_tile_the_atlas() {
        let a = AtlasLayout { columns: 4, rows: 2, tile_size: 16 };
        let r = a.uv_rect(TextureSlot(5));
        assert_eq!(r, UvRect { u0: 0.25, v0: 0.5, u1: 0.5, v1: 1.0 });
        assert_eq!(r.lerp(0.5, 0.5), [0.375, 0.75]);
        assert_eq!(a.uv_rect(TextureSlot(100)), a.uv_rect(TextureSlot(0)));
    }
}
