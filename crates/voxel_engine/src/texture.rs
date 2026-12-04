//! Procedural, seamless block textures (prototype art).
//!
//! Wildermyst ships original art only. Until hand-made textures exist, the
//! prototype generates pixel tiles deterministically from a seed, so the
//! test blocks already have material-like detail (speckled granite, soil
//! with pebbles, grass with an irregular overhanging fringe) instead of
//! flat colours. Every tile tiles seamlessly (all noise wraps at the tile edge).

use world_core::TextureSlot;
use world_core::hash::{hash3, unit_f32};

use crate::atlas::AtlasLayout;

/// Material look of a generated tile.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TileStyle {
    Granite,
    Soil,
    GrassTop,
    /// Soil with a grass fringe hanging over the top edge.
    GrassSide,
    /// Vertical furrowed bark of a log side.
    LogBark,
    /// Cut log end: growth rings inside a bark rim.
    LogTop,
    /// Dense foliage with dark gaps between leaves.
    Leaves,
}

impl TileStyle {
    /// Every style, in declaration order.
    pub const ALL: [TileStyle; 7] = [
        TileStyle::Granite,
        TileStyle::Soil,
        TileStyle::GrassTop,
        TileStyle::GrassSide,
        TileStyle::LogBark,
        TileStyle::LogTop,
        TileStyle::Leaves,
    ];
}

impl TileStyle {
    const fn salt(self) -> i32 {
        match self {
            TileStyle::Granite => 11,
            TileStyle::Soil => 23,
            TileStyle::GrassTop => 37,
            TileStyle::GrassSide => 41,
            TileStyle::LogBark => 53,
            TileStyle::LogTop => 59,
            TileStyle::Leaves => 61,
        }
    }
}

/// RGBA8 image in row-major order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RgbaImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl RgbaImage {
    pub fn new(width: u32, height: u32) -> Self {
        RgbaImage { width, height, pixels: vec![0; (width * height * 4) as usize] }
    }

    pub fn get(&self, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * self.width + x) * 4) as usize;
        [self.pixels[i], self.pixels[i + 1], self.pixels[i + 2], self.pixels[i + 3]]
    }

    pub fn put(&mut self, x: u32, y: u32, rgba: [u8; 4]) {
        let i = ((y * self.width + x) * 4) as usize;
        self.pixels[i..i + 4].copy_from_slice(&rgba);
    }
}

type Rgb = [f32; 3];

fn rgb(hex: u32) -> Rgb {
    [((hex >> 16) & 0xff) as f32 / 255.0, ((hex >> 8) & 0xff) as f32 / 255.0, (hex & 0xff) as f32 / 255.0]
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

fn shade(c: Rgb, k: f32) -> Rgb {
    [c[0] * k, c[1] * k, c[2] * k]
}

fn to_rgba8(c: Rgb) -> [u8; 4] {
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    [q(c[0]), q(c[1]), q(c[2]), 255]
}

/// Per-pixel white noise in `[0, 1)`.
fn white(seed: u64, salt: i32, x: u32, y: u32) -> f32 {
    unit_f32(hash3(seed, x as i32, y as i32, salt))
}

/// Smooth value noise with lattice spacing `cell` px that wraps every `size` px.
fn value_noise(seed: u64, salt: i32, x: u32, y: u32, cell: u32, size: u32) -> f32 {
    let cells = (size / cell).max(1);
    let (gx, gy) = (x / cell, y / cell);
    let (fx, fy) = ((x % cell) as f32 / cell as f32, (y % cell) as f32 / cell as f32);
    let lattice = |i: u32, j: u32| unit_f32(hash3(seed, (i % cells) as i32, (j % cells) as i32, salt + 1000));
    let smooth = |t: f32| t * t * (3.0 - 2.0 * t);
    let (sx, sy) = (smooth(fx), smooth(fy));
    let top = lattice(gx, gy) + (lattice(gx + 1, gy) - lattice(gx, gy)) * sx;
    let bottom = lattice(gx, gy + 1) + (lattice(gx + 1, gy + 1) - lattice(gx, gy + 1)) * sx;
    top + (bottom - top) * sy
}

fn soil_pixel(seed: u64, x: u32, y: u32, size: u32) -> Rgb {
    let salt = TileStyle::Soil.salt();
    let base = mix(rgb(0x5b3d26), rgb(0x7a5434), value_noise(seed, salt, x, y, 4, size));
    let n = white(seed, salt, x, y);
    if n > 0.94 {
        // Small pebbles.
        mix(rgb(0x8d8478), rgb(0xa49b8c), white(seed, salt + 1, x, y))
    } else if n < 0.08 {
        // Dark organic bits / roots.
        shade(base, 0.62)
    } else {
        shade(base, 0.88 + 0.2 * white(seed, salt + 2, x, y))
    }
}

fn grass_pixel(seed: u64, x: u32, y: u32, size: u32) -> Rgb {
    let salt = TileStyle::GrassTop.salt();
    let base = mix(rgb(0x3d8a2a), rgb(0x62ad3c), value_noise(seed, salt, x, y, 4, size));
    let n = white(seed, salt, x, y);
    if n > 0.9 {
        // Sunlit blade tips.
        mix(base, rgb(0xa8e064), 0.6)
    } else if n < 0.12 {
        shade(base, 0.7)
    } else {
        shade(base, 0.9 + 0.18 * white(seed, salt + 3, x, y))
    }
}

fn granite_pixel(seed: u64, x: u32, y: u32, size: u32) -> Rgb {
    let salt = TileStyle::Granite.salt();
    let base = mix(rgb(0x7d7b78), rgb(0x9a9894), value_noise(seed, salt, x, y, 8, size));
    let n = white(seed, salt, x, y);
    match n {
        n if n > 0.93 => rgb(0x2e2c2b), // biotite (dark mica)
        n if n > 0.86 => mix(rgb(0xb59a8a), rgb(0xc9ab98), white(seed, salt + 1, x, y)), // feldspar
        n if n < 0.07 => rgb(0xd8d6d0), // quartz
        _ => shade(base, 0.92 + 0.14 * white(seed, salt + 2, x, y)),
    }
}

fn bark_pixel(seed: u64, x: u32, y: u32, size: u32) -> Rgb {
    let salt = TileStyle::LogBark.salt();
    // Furrows run vertically: per-column darkness, slowly varying along y.
    let furrow =
        unit_f32(hash3(seed, x as i32, 0, salt)) * 0.7 + 0.3 * value_noise(seed, salt, x, y, 8, size);
    let base = mix(rgb(0x4a3322), rgb(0x76563a), value_noise(seed, salt + 1, x, y, 4, size));
    if furrow < 0.28 { shade(base, 0.55) } else { shade(base, 0.85 + 0.25 * white(seed, salt + 2, x, y)) }
}

fn log_top_pixel(seed: u64, x: u32, y: u32, size: u32) -> Rgb {
    let salt = TileStyle::LogTop.salt();
    let c = (size as f32 - 1.0) * 0.5;
    let (dx, dy) = (x as f32 - c, y as f32 - c);
    let d = (dx * dx + dy * dy).sqrt() / c.max(1.0);
    if d > 0.86 {
        return bark_pixel(seed, x, y, size);
    }
    let wobble = 0.25 * value_noise(seed, salt, x, y, 4, size);
    let ring = ((d * 4.5 + wobble) * std::f32::consts::TAU).cos() * 0.5 + 0.5;
    let wood = mix(rgb(0x9c7446), rgb(0xc49a62), ring);
    shade(wood, 0.92 + 0.12 * white(seed, salt + 1, x, y))
}

fn leaves_pixel(seed: u64, x: u32, y: u32, size: u32) -> Rgb {
    let salt = TileStyle::Leaves.salt();
    let base = mix(rgb(0x2b6a22), rgb(0x4a9232), value_noise(seed, salt, x, y, 4, size));
    let n = white(seed, salt, x, y);
    match n {
        n if n < 0.16 => rgb(0x14321a),                  // gaps deep inside the crown
        n if n > 0.88 => mix(base, rgb(0x8fd055), 0.55), // sunlit leaf edges
        _ => shade(base, 0.85 + 0.25 * white(seed, salt + 1, x, y)),
    }
}

/// Generates one `size × size` tile of `style`.
pub fn generate_tile(style: TileStyle, seed: u64, size: u32) -> RgbaImage {
    let mut img = RgbaImage::new(size, size);
    // Grass fringe depth per column for the side tile: 2..=size/3 px, with
    // occasional longer strands — breaks the straight block edge.
    let fringe: Vec<u32> = (0..size)
        .map(|x| {
            let h = hash3(seed, x as i32, 0, TileStyle::GrassSide.salt());
            let base = 2 + (h % (size as u64 / 4).max(1)) as u32;
            if unit_f32(h.rotate_left(17)) > 0.8 { base + size / 6 } else { base }
        })
        .collect();
    for y in 0..size {
        for x in 0..size {
            let c = match style {
                TileStyle::Granite => granite_pixel(seed, x, y, size),
                TileStyle::Soil => soil_pixel(seed, x, y, size),
                TileStyle::GrassTop => grass_pixel(seed, x, y, size),
                TileStyle::LogBark => bark_pixel(seed, x, y, size),
                TileStyle::LogTop => log_top_pixel(seed, x, y, size),
                TileStyle::Leaves => leaves_pixel(seed, x, y, size),
                TileStyle::GrassSide => {
                    let depth = fringe[x as usize];
                    if y < depth {
                        // Darker towards the strand tip, like grass in its own shadow.
                        shade(grass_pixel(seed, x, y, size), 1.0 - 0.25 * (y as f32 / depth as f32))
                    } else if y == depth {
                        shade(soil_pixel(seed, x, y, size), 0.7) // contact shadow under the fringe
                    } else {
                        soil_pixel(seed, x, y, size)
                    }
                }
            };
            img.put(x, y, to_rgba8(c));
        }
    }
    img
}

/// A generated atlas: image plus the layout to compute UVs.
#[derive(Clone, Debug)]
pub struct GeneratedAtlas {
    pub layout: AtlasLayout,
    pub image: RgbaImage,
}

/// Generates an atlas where `styles[i]` lands in [`TextureSlot`] `i`.
pub fn generate_atlas(styles: &[TileStyle], seed: u64, tile_size: u32) -> GeneratedAtlas {
    let layout = AtlasLayout::for_tile_count(styles.len() as u32, tile_size);
    let mut image = RgbaImage::new(layout.width_px(), layout.height_px());
    for (i, &style) in styles.iter().enumerate() {
        let tile = generate_tile(style, seed, tile_size);
        let (ox, oy) = layout.tile_origin_px(TextureSlot(i as u16));
        for y in 0..tile_size {
            for x in 0..tile_size {
                image.put(ox + x, oy + y, tile.get(x, y));
            }
        }
    }
    GeneratedAtlas { layout, image }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_are_deterministic_and_seed_dependent() {
        let a = generate_tile(TileStyle::Granite, 1, 16);
        assert_eq!(a, generate_tile(TileStyle::Granite, 1, 16));
        assert_ne!(a, generate_tile(TileStyle::Granite, 2, 16));
        assert_ne!(a, generate_tile(TileStyle::Soil, 1, 16));
    }

    #[test]
    fn tiles_are_opaque_and_detailed() {
        for style in TileStyle::ALL {
            let t = generate_tile(style, 7, 16);
            let mut colours = std::collections::HashSet::new();
            for y in 0..16 {
                for x in 0..16 {
                    let p = t.get(x, y);
                    assert_eq!(p[3], 255);
                    colours.insert(p);
                }
            }
            assert!(colours.len() > 24, "{style:?} has only {} colours", colours.len());
        }
    }

    #[test]
    fn grass_side_is_green_on_top_and_brown_below() {
        let t = generate_tile(TileStyle::GrassSide, 3, 16);
        let greenish = |p: [u8; 4]| p[1] > p[0] && p[1] > p[2];
        assert!((0..16).all(|x| greenish(t.get(x, 0))), "top row is grass");
        assert!((0..16).all(|x| !greenish(t.get(x, 15))), "bottom row is soil");
    }

    #[test]
    fn value_noise_wraps_seamlessly() {
        for y in 0..16 {
            let left = value_noise(5, 0, 0, y, 4, 16);
            // One lattice period past the right edge equals the left edge.
            let wrapped = value_noise(5, 0, 16, y, 4, 16);
            assert!((left - wrapped).abs() < 1e-6);
        }
    }

    #[test]
    fn atlas_places_tiles_in_slots() {
        let styles = [TileStyle::Granite, TileStyle::Soil, TileStyle::GrassTop];
        let atlas = generate_atlas(&styles, 9, 16);
        assert_eq!((atlas.image.width, atlas.image.height), (32, 32));
        let soil = generate_tile(TileStyle::Soil, 9, 16);
        assert_eq!(atlas.image.get(16 + 3, 5), soil.get(3, 5));
    }
}
