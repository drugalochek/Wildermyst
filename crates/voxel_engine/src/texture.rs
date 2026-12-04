//! Procedural, seamless block textures (prototype art).
//!
//! Wildermyst ships original art only. Until hand-made textures exist, the
//! prototype generates pixel tiles deterministically from a seed, so blocks
//! already have material-like detail (speckled granite, layered slate,
//! birch bark, ore veins, leaves with gaps, plant sprites) instead of flat
//! colours. Every tile tiles seamlessly (all noise wraps at the tile edge).
//!
//! Besides the colour atlas the generator produces a matching *glow* atlas:
//! the emissive colour of magical materials (crystals, glowcaps, mystic
//! leaves), black everywhere else.

use world_core::TextureSlot;
use world_core::hash::{hash3, unit_f32};

use crate::atlas::AtlasLayout;

/// Material look of a generated tile. The declaration order is the atlas
/// order: `style as u16` is its [`TextureSlot`].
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
    /// Dense foliage with dark gaps and a few see-through holes.
    Leaves,
    DeepSlate,
    Sand,
    Sandstone,
    Gravel,
    Snow,
    SnowySide,
    Ice,
    Water,
    MysticGrassTop,
    MysticGrassSide,
    MyceliumTop,
    MyceliumSide,
    Crystal,
    CoalOre,
    IronOre,
    GoldOre,
    CrystalOre,
    BirchBark,
    BirchTop,
    BirchLeaves,
    SpruceBark,
    SpruceTop,
    SpruceLeaves,
    MysticBark,
    MysticTop,
    MysticLeaves,
    MushroomStem,
    MushroomCap,
    CactusSide,
    CactusTop,
    TallGrass,
    Fern,
    RedFlower,
    BlueFlower,
    DeadBush,
    Mushroom,
    Glowcap,
}

/// How the alpha channel of a tile is used.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TileAlpha {
    /// Fully opaque.
    Opaque,
    /// Fully opaque or fully transparent texels (alpha-tested).
    Cutout,
    /// Partially transparent everywhere (blended).
    Translucent,
}

impl TileStyle {
    /// Every style, in declaration (= atlas) order.
    pub const ALL: [TileStyle; 44] = {
        use TileStyle::*;
        [
            Granite,
            Soil,
            GrassTop,
            GrassSide,
            LogBark,
            LogTop,
            Leaves,
            DeepSlate,
            Sand,
            Sandstone,
            Gravel,
            Snow,
            SnowySide,
            Ice,
            Water,
            MysticGrassTop,
            MysticGrassSide,
            MyceliumTop,
            MyceliumSide,
            Crystal,
            CoalOre,
            IronOre,
            GoldOre,
            CrystalOre,
            BirchBark,
            BirchTop,
            BirchLeaves,
            SpruceBark,
            SpruceTop,
            SpruceLeaves,
            MysticBark,
            MysticTop,
            MysticLeaves,
            MushroomStem,
            MushroomCap,
            CactusSide,
            CactusTop,
            TallGrass,
            Fern,
            RedFlower,
            BlueFlower,
            DeadBush,
            Mushroom,
            Glowcap,
        ]
    };

    /// Atlas slot of this style when the atlas is built from [`TileStyle::ALL`].
    pub const fn slot(self) -> TextureSlot {
        TextureSlot(self as u16)
    }

    const fn salt(self) -> i32 {
        11 + 6 * self as i32
    }

    pub const fn alpha(self) -> TileAlpha {
        use TileStyle::*;
        match self {
            Leaves | BirchLeaves | SpruceLeaves | MysticLeaves | TallGrass | Fern | RedFlower
            | BlueFlower | DeadBush | Mushroom | Glowcap => TileAlpha::Cutout,
            Water | Ice => TileAlpha::Translucent,
            _ => TileAlpha::Opaque,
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

fn to_rgba8(c: Rgb, alpha: f32) -> [u8; 4] {
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    [q(c[0]), q(c[1]), q(c[2]), q(alpha)]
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

/// One generated texel: colour, coverage and glow strength.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Texel {
    color: Rgb,
    alpha: f32,
    glow: f32,
}

impl Texel {
    const CLEAR: Texel = Texel { color: [0.0; 3], alpha: 0.0, glow: 0.0 };

    const fn solid(color: Rgb) -> Self {
        Texel { color, alpha: 1.0, glow: 0.0 }
    }

    const fn glowing(color: Rgb, glow: f32) -> Self {
        Texel { color, alpha: 1.0, glow }
    }
}

/// Noise sources of one tile (seed, size and the style's salt).
#[derive(Clone, Copy)]
struct Tile {
    seed: u64,
    size: u32,
    salt: i32,
}

impl Tile {
    fn of(style: TileStyle, seed: u64, size: u32) -> Self {
        Tile { seed, size, salt: style.salt() }
    }

    /// The same tile position with the noise of another style.
    fn as_style(self, style: TileStyle) -> Self {
        Tile { salt: style.salt(), ..self }
    }

    fn white(self, k: i32, x: u32, y: u32) -> f32 {
        white(self.seed, self.salt + 101 * k, x, y)
    }

    /// Value noise with a lattice of `cell` texels at 16 px (scaled with the tile).
    fn noise(self, k: i32, x: u32, y: u32, cell: u32) -> f32 {
        let cell = (cell * self.size / 16).max(1);
        value_noise(self.seed, self.salt + 101 * k, x, y, cell, self.size)
    }

    /// Texel position in 16-px design units: `u` → right, `r` → up from the bottom.
    fn design(self, x: u32, y: u32) -> (f32, f32) {
        let s = 16.0 / self.size as f32;
        ((x as f32 + 0.5) * s, (self.size as f32 - y as f32 - 0.5) * s)
    }

    /// Column `x` in 16-px design units.
    fn column16(self, x: u32) -> u32 {
        x * 16 / self.size
    }
}

/// Two-colour noisy material with per-texel brightness jitter.
fn speckled(t: Tile, x: u32, y: u32, dark: u32, light: u32, cell: u32, jitter: f32) -> Rgb {
    let base = mix(rgb(dark), rgb(light), t.noise(0, x, y, cell));
    shade(base, 1.0 - jitter * 0.5 + jitter * t.white(1, x, y))
}

fn soil(t: Tile, x: u32, y: u32) -> Rgb {
    let base = mix(rgb(0x5b3d26), rgb(0x7a5434), t.noise(0, x, y, 4));
    let n = t.white(0, x, y);
    if n > 0.94 {
        // Small pebbles.
        mix(rgb(0x8d8478), rgb(0xa49b8c), t.white(1, x, y))
    } else if n < 0.08 {
        // Dark organic bits / roots.
        shade(base, 0.62)
    } else {
        shade(base, 0.88 + 0.2 * t.white(2, x, y))
    }
}

/// Grass-like top: noisy blend with sunlit tips and dark gaps.
fn turf(t: Tile, x: u32, y: u32, dark: u32, light: u32, tip: u32) -> Rgb {
    let base = mix(rgb(dark), rgb(light), t.noise(0, x, y, 4));
    let n = t.white(0, x, y);
    if n > 0.9 {
        mix(base, rgb(tip), 0.6)
    } else if n < 0.12 {
        shade(base, 0.7)
    } else {
        shade(base, 0.9 + 0.18 * t.white(3, x, y))
    }
}

fn grass(t: Tile, x: u32, y: u32) -> Rgb {
    turf(t.as_style(TileStyle::GrassTop), x, y, 0x3d8a2a, 0x62ad3c, 0xa8e064)
}

fn mystic_grass(t: Tile, x: u32, y: u32) -> Texel {
    let t = t.as_style(TileStyle::MysticGrassTop);
    let c = turf(t, x, y, 0x2f7f86, 0x4fa7a8, 0x9ff0e0);
    // Rare violet spores that glow faintly.
    if t.white(5, x, y) > 0.95 { Texel::glowing(rgb(0xc9a2ff), 0.8) } else { Texel::solid(c) }
}

fn mycelium(t: Tile, x: u32, y: u32) -> Rgb {
    turf(t.as_style(TileStyle::MyceliumTop), x, y, 0x5f4f66, 0x806d88, 0xd0c0d8)
}

fn snow(t: Tile, x: u32, y: u32) -> Rgb {
    let t = t.as_style(TileStyle::Snow);
    if t.white(0, x, y) < 0.06 { rgb(0xc8d6ea) } else { speckled(t, x, y, 0xe4ecf4, 0xfbfdff, 4, 0.05) }
}

/// Soil side with `top` hanging over the upper edge by `depth` texels.
fn fringe_side(t: Tile, x: u32, y: u32, depth: u32, top: Texel) -> Texel {
    let soil = soil(t.as_style(TileStyle::Soil), x, y);
    if y < depth {
        // Darker towards the strand tip, like grass in its own shadow.
        Texel { color: shade(top.color, 1.0 - 0.25 * (y as f32 / depth as f32)), ..top }
    } else if y == depth {
        Texel::solid(shade(soil, 0.7)) // contact shadow under the fringe
    } else {
        Texel::solid(soil)
    }
}

fn granite(t: Tile, x: u32, y: u32) -> Rgb {
    let t = t.as_style(TileStyle::Granite);
    let base = mix(rgb(0x7d7b78), rgb(0x9a9894), t.noise(0, x, y, 8));
    match t.white(0, x, y) {
        n if n > 0.93 => rgb(0x2e2c2b), // biotite (dark mica)
        n if n > 0.86 => mix(rgb(0xb59a8a), rgb(0xc9ab98), t.white(1, x, y)), // feldspar
        n if n < 0.07 => rgb(0xd8d6d0), // quartz
        _ => shade(base, 0.92 + 0.14 * t.white(2, x, y)),
    }
}

/// Granite with clustered ore grains.
fn ore(t: Tile, x: u32, y: u32, dark: u32, light: u32, glow: f32) -> Texel {
    if t.noise(0, x, y, 4) > 0.64 && t.white(1, x, y) > 0.25 {
        let c = mix(rgb(dark), rgb(light), t.white(2, x, y));
        Texel::glowing(c, glow)
    } else {
        Texel::solid(granite(t, x, y))
    }
}

fn deep_slate(t: Tile, x: u32, y: u32) -> Rgb {
    let base = speckled(t, x, y, 0x393c43, 0x53575f, 4, 0.2);
    // Thin, slightly wavy cleavage layers.
    let offset = (t.noise(3, x, y, 8) * 3.0) as u32;
    if (y + offset).is_multiple_of(4) { shade(base, 0.78) } else { base }
}

fn gravel(t: Tile, x: u32, y: u32) -> Rgb {
    const STONES: [u32; 5] = [0x6f6a66, 0x8b8580, 0x9e9890, 0x7a746e, 0xaaa39a];
    let v = t.noise(0, x, y, 3) * 5.0;
    if v.fract() < 0.14 {
        rgb(0x4e4a47) // gaps between pebbles
    } else {
        shade(rgb(STONES[(v as usize).min(4)]), 0.92 + 0.14 * t.white(1, x, y))
    }
}

/// Bark with vertical furrows.
fn bark(t: Tile, x: u32, y: u32, dark: u32, light: u32, furrow_shade: f32) -> (Rgb, f32) {
    let furrow = unit_f32(hash3(t.seed, x as i32, 0, t.salt)) * 0.7 + 0.3 * t.noise(0, x, y, 8);
    let base = mix(rgb(dark), rgb(light), t.noise(1, x, y, 4));
    let c =
        if furrow < 0.28 { shade(base, furrow_shade) } else { shade(base, 0.85 + 0.25 * t.white(2, x, y)) };
    (c, furrow)
}

fn oak_bark(t: Tile, x: u32, y: u32) -> Rgb {
    bark(t.as_style(TileStyle::LogBark), x, y, 0x4a3322, 0x76563a, 0.55).0
}

fn spruce_bark(t: Tile, x: u32, y: u32) -> Rgb {
    bark(t.as_style(TileStyle::SpruceBark), x, y, 0x2e1f16, 0x4d3524, 0.6).0
}

fn mystic_bark(t: Tile, x: u32, y: u32) -> Texel {
    let (c, furrow) = bark(t.as_style(TileStyle::MysticBark), x, y, 0x3b3550, 0x5c5478, 0.55);
    // Glowing sap in the deepest furrows.
    if furrow < 0.1 { Texel::glowing(rgb(0x9a7cff), 0.9) } else { Texel::solid(c) }
}

fn birch_bark(t: Tile, x: u32, y: u32) -> Rgb {
    let t = t.as_style(TileStyle::BirchBark);
    let base = shade(mix(rgb(0xd5d0c6), rgb(0xefebe3), t.noise(0, x, y, 4)), 0.94 + 0.1 * t.white(1, x, y));
    // Dark horizontal lenticels: a few dashes per row.
    let row = hash3(t.seed, 0, y as i32, t.salt);
    if unit_f32(row) < 0.32 {
        let start = (row >> 20) as u32 % t.size;
        let len = 2 + (row >> 40) as u32 % 4;
        if (x + t.size - start) % t.size < len {
            return mix(rgb(0x2e2a28), rgb(0x4a4440), t.white(2, x, y));
        }
    }
    base
}

/// Cut log end with growth rings inside a `rim` of bark.
fn log_top(t: Tile, x: u32, y: u32, ring_dark: u32, ring_light: u32, rim: Rgb) -> Rgb {
    let c = (t.size as f32 - 1.0) * 0.5;
    let (dx, dy) = (x as f32 - c, y as f32 - c);
    let d = (dx * dx + dy * dy).sqrt() / c.max(1.0);
    if d > 0.86 {
        return rim;
    }
    let wobble = 0.25 * t.noise(0, x, y, 4);
    let ring = ((d * 4.5 + wobble) * std::f32::consts::TAU).cos() * 0.5 + 0.5;
    shade(mix(rgb(ring_dark), rgb(ring_light), ring), 0.92 + 0.12 * t.white(1, x, y))
}

/// Foliage: noisy colour, dark gaps and a few see-through holes.
fn foliage(t: Tile, x: u32, y: u32, dark: u32, light: u32, tip: u32) -> Texel {
    let base = mix(rgb(dark), rgb(light), t.noise(0, x, y, 4));
    match t.white(0, x, y) {
        n if n < 0.08 => Texel::CLEAR,
        n if n < 0.18 => Texel::solid(shade(base, 0.35)), // gaps deep inside the crown
        n if n > 0.88 => Texel::solid(mix(base, rgb(tip), 0.55)), // sunlit leaf edges
        _ => Texel::solid(shade(base, 0.85 + 0.25 * t.white(1, x, y))),
    }
}

/// Distance from point `p` to the segment `a`–`b`.
fn segment_distance(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (abx, aby) = (b.0 - a.0, b.1 - a.1);
    let (apx, apy) = (p.0 - a.0, p.1 - a.1);
    let len2 = abx * abx + aby * aby;
    let k = if len2 > 0.0 { ((apx * abx + apy * aby) / len2).clamp(0.0, 1.0) } else { 0.0 };
    let (dx, dy) = (apx - abx * k, apy - aby * k);
    (dx * dx + dy * dy).sqrt()
}

fn distance(a: (f32, f32), b: (f32, f32)) -> f32 {
    ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt()
}

fn tall_grass(t: Tile, x: u32, y: u32) -> Texel {
    let (u, r) = t.design(x, y);
    for i in 0..8 {
        let h = hash3(t.seed, i, 0, t.salt);
        let base_x = 1.5 + unit_f32(h) * 13.0;
        let height = 6.0 + unit_f32(h.rotate_left(13)) * 9.0;
        let lean = (unit_f32(h.rotate_left(29)) - 0.5) * 0.5;
        if r < height && (u - (base_x + lean * r)).abs() < 0.55 {
            let c = mix(rgb(0x2f6e22), rgb(0x8ccf5a), r / height);
            return Texel::solid(shade(c, 0.9 + 0.2 * t.white(1, x, y)));
        }
    }
    Texel::CLEAR
}

fn fern(t: Tile, x: u32, y: u32) -> Texel {
    let (u, r) = t.design(x, y);
    let colour =
        || Texel::solid(shade(mix(rgb(0x2a6a2c), rgb(0x5aa84a), r / 14.0), 0.9 + 0.2 * t.white(1, x, y)));
    let stem = 8.0 + 0.04 * r * r / 4.0;
    if r < 14.0 && (u - stem).abs() < 0.6 {
        return colour();
    }
    for k in (2..14).step_by(2) {
        let k = k as f32;
        let reach = (14.0 - k) * 0.5 + 1.0;
        let off = (u - stem).abs();
        if off < reach && (r - (k + 0.3 * off)).abs() < 0.55 {
            return colour();
        }
    }
    Texel::CLEAR
}

fn flower(t: Tile, x: u32, y: u32, petal: u32, centre: u32) -> Texel {
    let (u, r) = t.design(x, y);
    let head = (8.0, 11.5);
    let d = distance((u, r), head);
    if d < 1.0 {
        return Texel::solid(rgb(centre));
    }
    if d < 2.8 {
        return Texel::solid(shade(rgb(petal), 1.0 - 0.18 * d / 2.8));
    }
    if r < 10.0 && (u - 8.0).abs() < 0.6 {
        return Texel::solid(rgb(0x3f8a30));
    }
    let leaf = segment_distance((u, r), (8.0, 3.0), (5.0, 5.5)).min(segment_distance(
        (u, r),
        (8.0, 5.0),
        (11.0, 7.5),
    ));
    if leaf < 0.75 { Texel::solid(rgb(0x4f9a3a)) } else { Texel::CLEAR }
}

fn dead_bush(t: Tile, x: u32, y: u32) -> Texel {
    const BRANCHES: [((f32, f32), (f32, f32)); 7] = [
        ((8.0, 0.0), (8.0, 6.0)),
        ((8.0, 4.0), (4.0, 9.0)),
        ((8.0, 6.0), (12.0, 11.0)),
        ((4.0, 9.0), (2.0, 12.0)),
        ((4.0, 9.0), (5.0, 13.0)),
        ((12.0, 11.0), (13.0, 14.0)),
        ((8.0, 6.0), (7.0, 12.0)),
    ];
    let p = t.design(x, y);
    if BRANCHES.iter().any(|&(a, b)| segment_distance(p, a, b) < 0.55) {
        Texel::solid(shade(rgb(0x7a5a32), 0.85 + 0.3 * t.white(1, x, y)))
    } else {
        Texel::CLEAR
    }
}

fn small_mushroom(t: Tile, x: u32, y: u32) -> Texel {
    let (u, r) = t.design(x, y);
    let cap = ((u - 8.0) / 4.5).powi(2) + ((r - 4.5) / 3.2).powi(2);
    if r >= 4.0 && cap < 1.0 {
        let spot = t.white(1, x, y) > 0.8;
        return Texel::solid(if spot {
            rgb(0xf6eee4)
        } else {
            shade(rgb(0xc8322a), 0.9 + 0.2 * t.white(2, x, y))
        });
    }
    if r < 4.5 && (u - 8.0).abs() < 1.1 { Texel::solid(rgb(0xe6dcc6)) } else { Texel::CLEAR }
}

fn glowcap(t: Tile, x: u32, y: u32) -> Texel {
    let p = t.design(x, y);
    for (stem_x, height) in [(4.5, 7.0), (9.0, 11.0), (12.5, 5.0)] {
        let d = distance(p, (stem_x, height + 0.5));
        if d < 1.9 {
            let core = mix(rgb(0xe8ffff), rgb(0x4fc8f0), d / 1.9);
            return Texel::glowing(shade(core, 0.9 + 0.15 * t.white(3, x, y)), 1.0);
        }
        if p.1 < height && (p.0 - stem_x).abs() < 0.5 {
            return Texel::solid(shade(rgb(0x9ab0c8), 0.8 + 0.25 * p.1 / height));
        }
    }
    Texel::CLEAR
}

fn crystal(t: Tile, x: u32, y: u32) -> Texel {
    let v = t.noise(0, x, y, 8);
    let c = mix(rgb(0x5a3fc0), rgb(0x8fd0ff), v);
    let c = if (x + y).is_multiple_of(7) {
        mix(c, rgb(0xf0fbff), 0.6) // facet highlight
    } else if (x as i32 - y as i32).rem_euclid(9) == 0 {
        shade(c, 0.6) // facet edge
    } else {
        shade(c, 0.92 + 0.12 * t.white(1, x, y))
    };
    Texel::glowing(c, 0.45)
}

fn cactus_side(t: Tile, x: u32, y: u32) -> Rgb {
    let rib = t.column16(x) % 4;
    if rib == 0 {
        return rgb(0x2c5a26);
    }
    if rib == 2 && t.white(1, x, y) > 0.88 {
        return rgb(0xe8e0b0); // spines
    }
    shade(mix(rgb(0x3d7a34), rgb(0x4f9442), t.noise(0, x, y, 4)), 0.92 + 0.14 * t.white(2, x, y))
}

fn cactus_top(t: Tile, x: u32, y: u32) -> Rgb {
    let c = (t.size as f32 - 1.0) * 0.5;
    let d = ((x as f32 - c).powi(2) + (y as f32 - c).powi(2)).sqrt() / c.max(1.0);
    let grain = 0.86 + t.white(2, x, y) * 0.24;
    if d > 0.85 {
        shade(rgb(0x2c5a26), grain)
    } else if t.white(1, x, y) > 0.93 {
        shade(rgb(0xe8e0b0), grain)
    } else {
        shade(mix(rgb(0x5a9c4a), rgb(0x78b860), 1.0 - d), grain)
    }
}

fn texel(style: TileStyle, t: Tile, x: u32, y: u32, fringe: &[u32]) -> Texel {
    use TileStyle::*;
    let solid = Texel::solid;
    match style {
        Granite => solid(granite(t, x, y)),
        Soil => solid(soil(t, x, y)),
        GrassTop => solid(grass(t, x, y)),
        GrassSide => fringe_side(t, x, y, fringe[x as usize], solid(grass(t, x, y))),
        LogBark => solid(oak_bark(t, x, y)),
        LogTop => solid(log_top(t, x, y, 0x9c7446, 0xc49a62, oak_bark(t, x, y))),
        Leaves => foliage(t, x, y, 0x2b6a22, 0x4a9232, 0x8fd055),
        DeepSlate => solid(deep_slate(t, x, y)),
        Sand => {
            if t.white(0, x, y) > 0.93 {
                solid(rgb(0xb39c6a))
            } else {
                solid(speckled(t, x, y, 0xd6c28a, 0xe9d9a8, 4, 0.12))
            }
        }
        Sandstone => {
            let base = mix(rgb(0xd2b67a), rgb(0xe4cd94), t.noise(0, x, y, 8));
            let band = if (y * 16 / t.size).is_multiple_of(5) { 0.84 } else { 1.0 };
            solid(shade(base, band * (0.94 + 0.12 * t.white(1, x, y))))
        }
        Gravel => solid(gravel(t, x, y)),
        Snow => solid(snow(t, x, y)),
        SnowySide => fringe_side(t, x, y, fringe[x as usize], solid(snow(t, x, y))),
        Ice => {
            let v = t.noise(0, x, y, 8);
            let crack = (t.noise(1, x, y, 8) - 0.5).abs() < 0.035;
            let c = if crack { rgb(0xeaf6ff) } else { mix(rgb(0x9cc8f0), rgb(0xc4e2ff), v) };
            Texel { color: c, alpha: 0.8, glow: 0.0 }
        }
        Water => {
            let c = if t.white(0, x, y) > 0.93 {
                rgb(0x8fc0f0)
            } else {
                shade(mix(rgb(0x2a5fa8), rgb(0x3f7fcf), t.noise(0, x, y, 4)), 0.95 + 0.1 * t.white(1, x, y))
            };
            Texel { color: c, alpha: 0.7, glow: 0.0 }
        }
        MysticGrassTop => mystic_grass(t, x, y),
        MysticGrassSide => fringe_side(t, x, y, fringe[x as usize], mystic_grass(t, x, y)),
        MyceliumTop => solid(mycelium(t, x, y)),
        MyceliumSide => fringe_side(t, x, y, fringe[x as usize], solid(mycelium(t, x, y))),
        Crystal => crystal(t, x, y),
        CoalOre => ore(t, x, y, 0x1e1c1b, 0x3a3634, 0.0),
        IronOre => ore(t, x, y, 0xa87858, 0xe0b896, 0.0),
        GoldOre => ore(t, x, y, 0xd8a820, 0xfff07a, 0.0),
        CrystalOre => ore(t, x, y, 0x6fc8ff, 0xd0b0ff, 1.0),
        BirchBark => solid(birch_bark(t, x, y)),
        BirchTop => solid(log_top(t, x, y, 0xc8b48a, 0xe2d2aa, birch_bark(t, x, y))),
        BirchLeaves => foliage(t, x, y, 0x4f8a2e, 0x78b044, 0xc4e070),
        SpruceBark => solid(spruce_bark(t, x, y)),
        SpruceTop => solid(log_top(t, x, y, 0x8a6440, 0xb08a5c, spruce_bark(t, x, y))),
        SpruceLeaves => foliage(t, x, y, 0x1c4632, 0x2c6246, 0x5f9a70),
        MysticBark => mystic_bark(t, x, y),
        MysticTop => {
            let rim = mystic_bark(t, x, y);
            let wood = log_top(t, x, y, 0x6a5a9a, 0x9a88c8, rim.color);
            if wood == rim.color { rim } else { solid(wood) }
        }
        MysticLeaves => {
            let leaf = foliage(t, x, y, 0x6a3598, 0xa060d0, 0xf0b8ff);
            if leaf.alpha > 0.0 && t.white(4, x, y) > 0.94 {
                Texel::glowing(rgb(0xffc8f8), 1.0)
            } else {
                leaf
            }
        }
        MushroomStem => {
            let streak = unit_f32(hash3(t.seed, x as i32, 0, t.salt)) < 0.25;
            let base = mix(rgb(0xd6c8ac), rgb(0xece2cc), t.noise(0, x, y, 4));
            solid(shade(base, if streak { 0.86 } else { 0.95 + 0.08 * t.white(1, x, y) }))
        }
        MushroomCap => {
            if t.noise(1, x, y, 4) > 0.7 {
                solid(rgb(0xf2eadc))
            } else {
                solid(speckled(t, x, y, 0xa82a22, 0xd04434, 4, 0.12))
            }
        }
        CactusSide => solid(cactus_side(t, x, y)),
        CactusTop => solid(cactus_top(t, x, y)),
        TallGrass => tall_grass(t, x, y),
        Fern => fern(t, x, y),
        RedFlower => flower(t, x, y, 0xd8302a, 0xf4d040),
        BlueFlower => flower(t, x, y, 0x4a6ae0, 0xf8f0ff),
        DeadBush => dead_bush(t, x, y),
        Mushroom => small_mushroom(t, x, y),
        Glowcap => glowcap(t, x, y),
    }
}

/// Texels of one `size × size` tile, row-major.
fn tile_texels(style: TileStyle, seed: u64, size: u32) -> Vec<Texel> {
    let t = Tile::of(style, seed, size);
    // Fringe depth per column for the side tiles: 2..=size/4+1 px, with
    // occasional longer strands — breaks the straight block edge.
    let fringe: Vec<u32> = (0..size)
        .map(|x| {
            let h = hash3(seed, x as i32, 0, t.salt);
            let base = 2 + (h % (size as u64 / 4).max(1)) as u32;
            if unit_f32(h.rotate_left(17)) > 0.8 { base + size / 6 } else { base }
        })
        .collect();
    (0..size)
        .flat_map(|y| (0..size).map(move |x| (x, y)))
        .map(|(x, y)| texel(style, t, x, y, &fringe))
        .collect()
}

/// Generates one `size × size` colour tile of `style` (alpha = coverage).
pub fn generate_tile(style: TileStyle, seed: u64, size: u32) -> RgbaImage {
    to_image(size, tile_texels(style, seed, size).iter().map(|t| to_rgba8(t.color, t.alpha)))
}

/// Generates the emissive (glow) tile of `style`: black where nothing glows.
pub fn generate_glow_tile(style: TileStyle, seed: u64, size: u32) -> RgbaImage {
    to_image(
        size,
        tile_texels(style, seed, size).iter().map(|t| to_rgba8(shade(t.color, t.glow * t.alpha), 1.0)),
    )
}

fn to_image(size: u32, texels: impl Iterator<Item = [u8; 4]>) -> RgbaImage {
    let mut img = RgbaImage::new(size, size);
    for (i, rgba) in texels.enumerate() {
        img.put(i as u32 % size, i as u32 / size, rgba);
    }
    img
}

/// A generated atlas: colour and glow images plus the layout to compute UVs.
#[derive(Clone, Debug)]
pub struct GeneratedAtlas {
    pub layout: AtlasLayout,
    pub image: RgbaImage,
    /// Emissive colour per texel (same layout as `image`).
    pub glow: RgbaImage,
}

/// Generates an atlas where `styles[i]` lands in [`TextureSlot`] `i`.
pub fn generate_atlas(styles: &[TileStyle], seed: u64, tile_size: u32) -> GeneratedAtlas {
    let layout = AtlasLayout::for_tile_count(styles.len() as u32, tile_size);
    let mut image = RgbaImage::new(layout.width_px(), layout.height_px());
    let mut glow = RgbaImage::new(layout.width_px(), layout.height_px());
    for (i, &style) in styles.iter().enumerate() {
        let (ox, oy) = layout.tile_origin_px(TextureSlot(i as u16));
        for (target, tile) in [
            (&mut image, generate_tile(style, seed, tile_size)),
            (&mut glow, generate_glow_tile(style, seed, tile_size)),
        ] {
            for y in 0..tile_size {
                for x in 0..tile_size {
                    target.put(ox + x, oy + y, tile.get(x, y));
                }
            }
        }
    }
    GeneratedAtlas { layout, image, glow }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixels(t: &RgbaImage) -> impl Iterator<Item = [u8; 4]> + '_ {
        (0..t.height).flat_map(move |y| (0..t.width).map(move |x| t.get(x, y)))
    }

    #[test]
    fn styles_are_listed_in_slot_order() {
        for (i, style) in TileStyle::ALL.into_iter().enumerate() {
            assert_eq!(style.slot(), TextureSlot(i as u16), "{style:?}");
        }
    }

    #[test]
    fn tiles_are_deterministic_and_seed_dependent() {
        let a = generate_tile(TileStyle::Granite, 1, 16);
        assert_eq!(a, generate_tile(TileStyle::Granite, 1, 16));
        assert_ne!(a, generate_tile(TileStyle::Granite, 2, 16));
        assert_ne!(a, generate_tile(TileStyle::Soil, 1, 16));
    }

    #[test]
    fn tiles_are_detailed_and_alpha_matches_their_kind() {
        for style in TileStyle::ALL {
            let t = generate_tile(style, 7, 16);
            let colours: std::collections::HashSet<_> = pixels(&t).filter(|p| p[3] > 0).collect();
            let alphas: std::collections::HashSet<_> = pixels(&t).map(|p| p[3]).collect();
            let min_colours = if style.alpha() == TileAlpha::Cutout { 4 } else { 20 };
            assert!(colours.len() >= min_colours, "{style:?} has only {} colours", colours.len());
            match style.alpha() {
                TileAlpha::Opaque => assert_eq!(alphas, [255].into(), "{style:?}"),
                TileAlpha::Cutout => {
                    assert!(alphas.contains(&0) && alphas.contains(&255), "{style:?}");
                    assert!(alphas.iter().all(|&a| a == 0 || a == 255), "{style:?}");
                }
                TileAlpha::Translucent => {
                    assert!(alphas.iter().all(|&a| (100..255).contains(&a)), "{style:?}")
                }
            }
        }
    }

    #[test]
    fn only_magical_materials_glow() {
        let glows =
            |style| pixels(&generate_glow_tile(style, 7, 16)).any(|p| p[0] > 0 || p[1] > 0 || p[2] > 0);
        for style in [TileStyle::Crystal, TileStyle::CrystalOre, TileStyle::Glowcap, TileStyle::MysticLeaves]
        {
            assert!(glows(style), "{style:?} should glow");
        }
        for style in [
            TileStyle::Granite,
            TileStyle::Water,
            TileStyle::Leaves,
            TileStyle::TallGrass,
            TileStyle::IronOre,
        ] {
            assert!(!glows(style), "{style:?} should not glow");
        }
    }

    #[test]
    fn plant_sprites_stand_on_the_bottom_edge() {
        for style in [
            TileStyle::TallGrass,
            TileStyle::Fern,
            TileStyle::RedFlower,
            TileStyle::DeadBush,
            TileStyle::Mushroom,
        ] {
            let t = generate_tile(style, 3, 16);
            assert!((0..16).any(|x| t.get(x, 15)[3] == 255), "{style:?} floats");
            assert!(
                (0..16).all(|x| t.get(x, 0)[3] == 0 || style == TileStyle::TallGrass),
                "{style:?} touches the top"
            );
        }
    }

    #[test]
    fn grass_side_is_green_on_top_and_brown_below() {
        let t = generate_tile(TileStyle::GrassSide, 3, 16);
        let greenish = |p: [u8; 4]| p[1] > p[0] && p[1] > p[2];
        assert!((0..16).all(|x| greenish(t.get(x, 0))), "top row is grass");
        assert!((0..16).all(|x| !greenish(t.get(x, 15))), "bottom row is soil");
        let snowy = generate_tile(TileStyle::SnowySide, 3, 16);
        assert!((0..16).all(|x| snowy.get(x, 0)[2] > 200), "top row is snow");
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
        assert_eq!((atlas.glow.width, atlas.glow.height), (32, 32));
        let soil = generate_tile(TileStyle::Soil, 9, 16);
        assert_eq!(atlas.image.get(16 + 3, 5), soil.get(3, 5));
        let full = generate_atlas(&TileStyle::ALL, 9, 16);
        assert!(full.layout.capacity() as usize >= TileStyle::ALL.len());
    }
}
