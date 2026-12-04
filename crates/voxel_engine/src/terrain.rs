//! Seed-based terrain generation: climate, biomes, water, caves and flora.
//!
//! The generator is a pure function of `(seed, chunk position)`: any chunk
//! can be generated in any order, on any thread, and always comes out the
//! same. Features that cross chunk borders (trees) are decided per world
//! column, so every chunk writes exactly its own part of them.
//!
//! Pipeline per column:
//! 1. **Shape.** Domain-warped continent noise gives oceans, coasts and
//!    inland plateaus; hills and ridged mountain ranges are added on top,
//!    rivers carve valleys down to sea level and wet lowlands flatten into
//!    swamps. All shaping uses continuous weights, so biome borders never
//!    produce cliffs.
//! 2. **Climate.** Temperature (cooling with altitude), humidity and a rare
//!    "magic" field select one of the [`Biome`]s, including two fantasy
//!    biomes (enchanted groves, mushroom glades) and floating sky islands.
//! 3. **Blocks.** Biome-specific surface and filler layers over granite and
//!    deep slate, sea water (frozen in cold climates), 3D-noise caverns and
//!    tunnels, ore veins, grass/flowers and biome-specific trees.

use world_core::hash::{hash2, hash3, mix64, unit_f32};
use world_core::noise::Fbm;
use world_core::{BlockId, BlockPos, ChunkDimensions, ChunkPos, LocalBlockPos};

use crate::chunk::Chunk;

/// Lowest generated block (deep slate); nothing exists below it.
pub const WORLD_BOTTOM_Y: i32 = -48;
/// Water fills every open cell from the ground up to this height.
pub const SEA_LEVEL: i32 = 0;
/// Terrain heights are clamped to this range.
pub const MIN_SURFACE_Y: i32 = WORLD_BOTTOM_Y + 8;
pub const MAX_SURFACE_Y: i32 = 100;
/// Floating islands are centred around this height.
pub const ISLAND_Y: i32 = 80;
/// Highest block of a floating island.
pub const ISLAND_MAX_TOP: i32 = ISLAND_Y + 9;
/// Tallest tree above its surface block (trunk + crown).
pub const TREE_MAX_HEIGHT: i32 = 11;
/// Largest horizontal crown radius.
pub const TREE_RADIUS: i32 = 3;
/// Trees are jittered inside a grid of this many blocks.
const TREE_CELL: i32 = 6;
/// Height difference to a neighbour column above which the surface is rock.
const CLIFF_SLOPE: i32 = 3;
/// Cells at or below this height are never carved by caves.
const CAVE_FLOOR_Y: i32 = WORLD_BOTTOM_Y + 3;

macro_rules! terrain_palette {
    ($($field:ident),* $(,)?) => {
        /// Block ids used by the generator, one per role. The field names
        /// double as role names for [`TerrainPalette::from_fn`].
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub struct TerrainPalette {
            $(pub $field: BlockId,)*
        }

        impl TerrainPalette {
            /// Role names, in declaration order.
            pub const NAMES: &'static [&'static str] = &[$(stringify!($field)),*];

            /// Builds a palette by asking `id` for the block of every role.
            pub fn from_fn(mut id: impl FnMut(&'static str) -> BlockId) -> Self {
                TerrainPalette { $($field: id(stringify!($field)),)* }
            }

            /// Every block id, in [`TerrainPalette::NAMES`] order.
            pub fn ids(&self) -> Vec<BlockId> {
                vec![$(self.$field),*]
            }
        }
    };
}

terrain_palette! {
    // Ground.
    stone, deep_stone, soil, grass, sand, sandstone, gravel, snow, snowy_soil, ice, water,
    mystic_grass, mycelium, crystal,
    // Ores.
    coal_ore, iron_ore, gold_ore, crystal_ore,
    // Trees.
    oak_log, oak_leaves, birch_log, birch_leaves, spruce_log, spruce_leaves,
    mystic_log, mystic_leaves, mushroom_stem, mushroom_cap, cactus,
    // Plants.
    tall_grass, fern, red_flower, blue_flower, dead_bush, mushroom, glowcap,
}

/// Climate of a column, every component roughly in `[-1, 1]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Climate {
    /// Cold to hot; already includes cooling with altitude.
    pub temperature: f32,
    /// Dry to wet.
    pub humidity: f32,
    /// Strength of the fantasy field; above ~0.4 the land turns magical.
    pub magic: f32,
}

/// Biome of a column.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Biome {
    Ocean,
    FrozenOcean,
    Beach,
    Desert,
    Plains,
    Forest,
    BirchGrove,
    Swamp,
    Taiga,
    Tundra,
    Mountains,
    SnowyPeaks,
    /// Fantasy: violet-leaved trees, glowing caps and crystal outcrops.
    EnchantedGrove,
    /// Fantasy: giant mushrooms on mycelium.
    MushroomGlade,
    /// Fantasy: the top of a floating island.
    SkyIsland,
}

impl Biome {
    pub const ALL: [Biome; 15] = [
        Biome::Ocean,
        Biome::FrozenOcean,
        Biome::Beach,
        Biome::Desert,
        Biome::Plains,
        Biome::Forest,
        Biome::BirchGrove,
        Biome::Swamp,
        Biome::Taiga,
        Biome::Tundra,
        Biome::Mountains,
        Biome::SnowyPeaks,
        Biome::EnchantedGrove,
        Biome::MushroomGlade,
        Biome::SkyIsland,
    ];

    /// Human-readable name.
    pub const fn name(self) -> &'static str {
        match self {
            Biome::Ocean => "Ocean",
            Biome::FrozenOcean => "Frozen Ocean",
            Biome::Beach => "Beach",
            Biome::Desert => "Desert",
            Biome::Plains => "Plains",
            Biome::Forest => "Forest",
            Biome::BirchGrove => "Birch Grove",
            Biome::Swamp => "Swamp",
            Biome::Taiga => "Taiga",
            Biome::Tundra => "Tundra",
            Biome::Mountains => "Mountains",
            Biome::SnowyPeaks => "Snowy Peaks",
            Biome::EnchantedGrove => "Enchanted Grove",
            Biome::MushroomGlade => "Mushroom Glade",
            Biome::SkyIsland => "Sky Island",
        }
    }

    /// Share of tree grid cells that get a tree.
    const fn tree_density(self) -> f32 {
        match self {
            Biome::Forest => 0.62,
            Biome::BirchGrove => 0.55,
            Biome::Taiga => 0.6,
            Biome::EnchantedGrove => 0.45,
            Biome::MushroomGlade => 0.32,
            Biome::Swamp => 0.3,
            Biome::SkyIsland => 0.22,
            Biome::Desert => 0.1,
            Biome::Tundra => 0.06,
            Biome::Mountains => 0.06,
            Biome::Plains => 0.035,
            Biome::Ocean | Biome::FrozenOcean | Biome::Beach | Biome::SnowyPeaks => 0.0,
        }
    }

    /// Tree species for a uniform random `r` in `[0, 1)`.
    fn tree_kind(self, r: f32) -> TreeKind {
        match self {
            Biome::Forest if r < 0.3 => TreeKind::Birch,
            Biome::Forest | Biome::Plains => TreeKind::Oak,
            Biome::BirchGrove if r < 0.85 => TreeKind::Birch,
            Biome::BirchGrove => TreeKind::Oak,
            Biome::Swamp => TreeKind::SwampOak,
            Biome::Taiga | Biome::Tundra | Biome::Mountains => TreeKind::Spruce,
            Biome::Desert => TreeKind::Cactus,
            Biome::EnchantedGrove if r < 0.12 => TreeKind::GiantMushroom,
            Biome::EnchantedGrove => TreeKind::Mystic,
            Biome::MushroomGlade if r < 0.2 => TreeKind::Mystic,
            Biome::MushroomGlade => TreeKind::GiantMushroom,
            Biome::SkyIsland if r < 0.5 => TreeKind::Mystic,
            _ => TreeKind::Oak,
        }
    }
}

/// Everything the generator knows about one world column.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Column {
    /// Y of the topmost ground block (water, plants and trees not included).
    pub height: i32,
    pub biome: Biome,
    pub climate: Climate,
    /// Floating island above the column: lowest and highest block.
    pub island: Option<(i32, i32)>,
    /// Cave entrances may break through the surface here.
    pub entrance: bool,
}

impl Column {
    /// Highest block of any kind except trees (ground, water or island).
    pub fn top(&self) -> i32 {
        let top = self.height.max(SEA_LEVEL);
        self.island.map_or(top, |(_, island_top)| top.max(island_top))
    }

    /// Biome of the island top if there is one, otherwise of the ground.
    pub fn surface_biome(&self) -> Biome {
        if self.island.is_some() { Biome::SkyIsland } else { self.biome }
    }
}

/// Deterministic terrain generator.
#[derive(Clone, Debug)]
pub struct TerrainGenerator {
    seed: u64,
    palette: TerrainPalette,
    warp_x: Fbm,
    warp_z: Fbm,
    continents: Fbm,
    hills: Fbm,
    detail: Fbm,
    mountains: Fbm,
    ridges: Fbm,
    rivers: Fbm,
    temperature: Fbm,
    humidity: Fbm,
    magic: Fbm,
    forest: Fbm,
    flowers: Fbm,
    strata: Fbm,
    caverns: Fbm,
    tunnels_a: Fbm,
    tunnels_b: Fbm,
    entrances: Fbm,
    islands: Fbm,
    island_shape: Fbm,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TreeKind {
    Oak,
    Birch,
    SwampOak,
    Spruce,
    Mystic,
    GiantMushroom,
    Cactus,
}

impl TreeKind {
    /// Shortest and tallest trunk.
    const fn trunk_range(self) -> (i32, i32) {
        match self {
            TreeKind::Oak => (4, 6),
            TreeKind::Birch => (5, 7),
            TreeKind::SwampOak => (4, 5),
            TreeKind::Spruce => (6, 9),
            TreeKind::Mystic => (6, 8),
            TreeKind::GiantMushroom => (4, 7),
            TreeKind::Cactus => (1, 3),
        }
    }
}

/// A planned tree: trunk base column, height and species.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Tree {
    x: i32,
    z: i32,
    /// First trunk block (one above the surface).
    base_y: i32,
    trunk: i32,
    kind: TreeKind,
}

/// Spreads a fractal noise sample (which clusters around 0) over `[-1, 1]`.
fn spread(v: f32) -> f32 {
    (v * 1.8).clamp(-1.0, 1.0)
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Piecewise-linear curve through `points` (sorted by x), clamped at the ends.
fn spline(x: f32, points: &[(f32, f32)]) -> f32 {
    let (first, last) = (points[0], points[points.len() - 1]);
    if x <= first.0 {
        return first.1;
    }
    for pair in points.windows(2) {
        let ((x0, y0), (x1, y1)) = (pair[0], pair[1]);
        if x <= x1 {
            return lerp(y0, y1, (x - x0) / (x1 - x0));
        }
    }
    last.1
}

/// Base elevation over continentalness: deep ocean, shelf, coast, lowland, upland.
const CONTINENT_PROFILE: [(f32, f32); 8] = [
    (-1.0, -34.0),
    (-0.5, -26.0),
    (-0.22, -9.0),
    (-0.08, -2.0),
    (0.02, 2.0),
    (0.2, 6.0),
    (0.5, 13.0),
    (1.0, 22.0),
];

impl TerrainGenerator {
    pub fn new(seed: u64, palette: TerrainPalette) -> Self {
        let sub = |salt: u64, frequency: f32, octaves: u32| {
            Fbm::new(mix64(seed ^ salt), frequency).with_octaves(octaves)
        };
        TerrainGenerator {
            seed,
            palette,
            warp_x: sub(0x3A, 1.0 / 190.0, 2),
            warp_z: sub(0x3B, 1.0 / 190.0, 2),
            continents: sub(0xC0, 1.0 / 900.0, 4),
            hills: sub(0x41, 1.0 / 80.0, 4),
            detail: sub(0xDE, 1.0 / 18.0, 2),
            mountains: sub(0x30, 1.0 / 620.0, 3),
            ridges: sub(0x31, 1.0 / 170.0, 3),
            rivers: sub(0x51, 1.0 / 520.0, 3),
            temperature: sub(0x7E, 1.0 / 1100.0, 3),
            humidity: sub(0x80, 1.0 / 950.0, 3),
            magic: sub(0x3A61, 1.0 / 800.0, 3),
            forest: sub(0xF0, 1.0 / 140.0, 2),
            flowers: sub(0xF1, 1.0 / 48.0, 2),
            strata: sub(0x57, 1.0 / 60.0, 2),
            caverns: sub(0xCA, 1.0 / 44.0, 2),
            tunnels_a: sub(0xCB, 1.0 / 70.0, 2),
            tunnels_b: sub(0xCC, 1.0 / 70.0, 2),
            entrances: sub(0xE7, 1.0 / 90.0, 2),
            islands: sub(0x15, 1.0 / 150.0, 3),
            island_shape: sub(0x16, 1.0 / 40.0, 2),
        }
    }

    pub const fn seed(&self) -> u64 {
        self.seed
    }

    pub const fn palette(&self) -> TerrainPalette {
        self.palette
    }

    /// Y of the topmost ground block of column `(x, z)`.
    pub fn height_at(&self, x: i32, z: i32) -> i32 {
        self.column(x, z).height
    }

    /// Biome of the ground of column `(x, z)`.
    pub fn biome_at(&self, x: i32, z: i32) -> Biome {
        self.column(x, z).biome
    }

    /// Shape, climate and biome of column `(x, z)`.
    pub fn column(&self, x: i32, z: i32) -> Column {
        let (fx, fz) = (x as f32, z as f32);
        // Domain warp: organic coastlines and bent mountain ranges.
        let wx = fx + 48.0 * self.warp_x.sample(fx, fz);
        let wz = fz + 48.0 * self.warp_z.sample(fx, fz);
        let continent = spread(self.continents.sample(wx, wz));
        let temperature = spread(self.temperature.sample(wx, wz));
        let humidity = spread(self.humidity.sample(wx, wz));
        let magic = spread(self.magic.sample(wx, wz));
        let sea = SEA_LEVEL as f32;

        // 1. Continents, hills and mountain ranges.
        let mut h = spline(continent, &CONTINENT_PROFILE);
        let inland = smoothstep(-0.05, 0.35, continent);
        let hills = self.hills.sample(wx, wz);
        let hills = if hills > 0.0 { hills * (0.6 + hills) } else { hills * 0.7 };
        h += (4.0 + 24.0 * inland) * hills * 1.4;
        let mountain = smoothstep(0.1, 0.45, spread(self.mountains.sample(wx, wz))) * inland;
        let ridge = (1.0 - self.ridges.sample(wx, wz).abs() * 2.4).max(0.0);
        h += mountain * (12.0 + 60.0 * ridge * ridge);

        // 2. Swamps: warm, wet lowlands flatten to just around sea level.
        let swampiness = smoothstep(0.25, 0.5, humidity)
            * smoothstep(-0.15, 0.15, temperature)
            * (1.0 - smoothstep(5.0, 16.0, h - sea))
            * smoothstep(-8.0, -3.0, h - sea)
            * (1.0 - mountain);
        let swamp_floor =
            sea + 0.3 + 1.6 * self.detail.sample(fx + 311.0, fz) + (h - sea).clamp(-3.0, 3.0) * 0.2;
        h = lerp(h, swamp_floor, swampiness);

        // 3. Rivers: a wide valley around the zero line of the river noise,
        //    with a channel below sea level (so it fills with water).
        let river = spread(self.rivers.sample(wx, wz)).abs();
        let land = smoothstep(sea - 2.0, sea + 4.0, h);
        let valley = (1.0 - smoothstep(0.0, 0.11, river)) * land * (1.0 - 0.6 * mountain);
        let valley_floor = sea + 1.5 + (h - sea - 1.5).max(0.0) * 0.25;
        h = lerp(h, valley_floor.min(h), valley);
        let channel = (1.0 - smoothstep(0.012, 0.035, river)) * land;
        h = lerp(h, (sea - 3.0).min(h), channel);

        h += 1.2 * self.detail.sample(fx, fz);
        let height = (h.round() as i32).clamp(MIN_SURFACE_Y, MAX_SURFACE_Y);

        // Climate at the surface: it gets colder higher up.
        let climate = Climate {
            temperature: (temperature - (height - SEA_LEVEL - 8).max(0) as f32 * 0.011).clamp(-1.0, 1.0),
            humidity,
            magic,
        };
        let coast = continent < 0.04 || river < 0.07;
        let biome = choose_biome(height, climate, mountain, swampiness, coast);
        let island = self.island_at(fx, fz, magic);
        let entrance = height > SEA_LEVEL + 3 && spread(self.entrances.sample(fx, fz)) > 0.72;
        Column { height, biome, climate, island, entrance }
    }

    /// Floating island over column `(x, z)`: an inverted cone with a gently
    /// rolling top. More common where magic is strong.
    fn island_at(&self, x: f32, z: f32, magic: f32) -> Option<(i32, i32)> {
        const THRESHOLD: f32 = 0.9;
        let mask = spread(self.islands.sample(x, z)) + 0.2 * magic.max(0.0);
        if mask <= THRESHOLD {
            return None;
        }
        let size = ((mask - THRESHOLD) / 0.25).min(1.0);
        let wobble = self.island_shape.sample(x, z);
        let centre = ISLAND_Y as f32 + 5.0 * self.island_shape.sample(z + 700.0, x - 300.0);
        let top = (centre + 1.0 + 3.0 * size + 1.2 * wobble).round() as i32;
        let bottom = (centre - 1.5 - 17.0 * size.powf(0.8) + 2.0 * wobble).round() as i32;
        let top = top.min(ISLAND_MAX_TOP);
        (top >= bottom).then_some((bottom, top))
    }

    /// Spawn column near `(x, z)`: dry, flat land without trees or an
    /// island overhead. Returns `(x, ground_y, z)`.
    pub fn find_spawn(&self, x: i32, z: i32) -> (i32, i32, i32) {
        const STEP: i32 = 4;
        let suitable = |x: i32, z: i32| {
            let column = self.column(x, z);
            let flat = [(1, 0), (-1, 0), (0, 1), (0, -1)]
                .into_iter()
                .all(|(dx, dz)| (self.height_at(x + dx, z + dz) - column.height).abs() <= 1);
            let water = matches!(column.biome, Biome::Ocean | Biome::FrozenOcean | Biome::Swamp);
            if column.height <= SEA_LEVEL + 1 || water || column.island.is_some() || column.entrance || !flat
            {
                return false;
            }
            let (gx, gz) = (x.div_euclid(TREE_CELL), z.div_euclid(TREE_CELL));
            (gz - 1..=gz + 1).all(|gz| {
                (gx - 1..=gx + 1).all(|gx| {
                    self.tree_in_cell(gx, gz).is_none_or(|t| {
                        (t.x - x).abs() > TREE_RADIUS + 1 || (t.z - z).abs() > TREE_RADIUS + 1
                    })
                })
            })
        };
        // Square spiral outwards.
        for ring in 0..600 {
            for i in -ring..=ring {
                for (dx, dz) in [(i, -ring), (i, ring), (-ring, i), (ring, i)] {
                    let (cx, cz) = (x + dx * STEP, z + dz * STEP);
                    if suitable(cx, cz) {
                        return (cx, self.height_at(cx, cz), cz);
                    }
                }
            }
        }
        (x, self.height_at(x, z), z)
    }

    /// Chunk Y levels of column `(cx, cz)` that can contain blocks.
    pub fn column_chunk_levels(
        &self,
        dimensions: ChunkDimensions,
        cx: i32,
        cz: i32,
    ) -> std::ops::RangeInclusive<i32> {
        ColumnGrid::new(self, dimensions, cx, cz).levels()
    }

    /// Generates every non-empty chunk of column `(cx, cz)`, bottom to top.
    pub fn generate_column(&self, dimensions: ChunkDimensions, cx: i32, cz: i32) -> Vec<(ChunkPos, Chunk)> {
        let grid = ColumnGrid::new(self, dimensions, cx, cz);
        let trees = self.trees_near(dimensions, cx, cz);
        grid.levels()
            .filter_map(|cy| {
                let position = ChunkPos::new(cx, cy, cz);
                let chunk = self.fill_chunk(dimensions, position, &grid, &trees);
                (!chunk.is_empty()).then_some((position, chunk))
            })
            .collect()
    }

    /// Generates one chunk (possibly empty).
    pub fn generate_chunk(&self, dimensions: ChunkDimensions, position: ChunkPos) -> Chunk {
        let grid = ColumnGrid::new(self, dimensions, position.x, position.z);
        let trees = self.trees_near(dimensions, position.x, position.z);
        self.fill_chunk(dimensions, position, &grid, &trees)
    }

    /// Surface block, filler block and filler depth of a column.
    fn surface(&self, column: &Column, cliff: bool, x: i32, z: i32) -> (BlockId, BlockId, i32) {
        let p = self.palette;
        let t = column.climate.temperature;
        let jitter = (hash2(self.seed, x, z) % 2) as i32;
        let underwater = column.height < SEA_LEVEL;
        match column.biome {
            Biome::Swamp if underwater => (p.soil, p.soil, 3),
            Biome::Ocean
            | Biome::FrozenOcean
            | Biome::Beach
            | Biome::Plains
            | Biome::Forest
            | Biome::BirchGrove
            | Biome::Taiga
                if underwater =>
            {
                if column.height > SEA_LEVEL - 9 {
                    (p.sand, p.sand, 3)
                } else {
                    (p.gravel, p.gravel, 2)
                }
            }
            _ if underwater => (p.gravel, p.gravel, 2),
            Biome::Desert if cliff => (p.sandstone, p.sandstone, 1),
            Biome::SnowyPeaks if !cliff => (p.snow, p.snow, 2 + jitter),
            _ if cliff => (p.stone, p.stone, 1),
            Biome::Ocean | Biome::FrozenOcean => (p.sand, p.sand, 3),
            Biome::Beach if t < -0.35 => (p.gravel, p.gravel, 3),
            Biome::Beach => (p.sand, p.sand, 3 + jitter),
            Biome::Desert => (p.sand, p.sand, 4 + jitter),
            Biome::Tundra => (p.snowy_soil, p.soil, 3),
            Biome::Taiga if t < -0.38 => (p.snowy_soil, p.soil, 3),
            Biome::SnowyPeaks => (p.stone, p.stone, 1),
            Biome::Mountains => {
                if t < -0.3 {
                    (p.snow, p.stone, 1)
                } else if self.strata.sample(x as f32, z as f32) > 0.18 {
                    (p.gravel, p.gravel, 2)
                } else if column.height < SEA_LEVEL + 48 {
                    (p.grass, p.soil, 2)
                } else {
                    (p.stone, p.stone, 1)
                }
            }
            Biome::EnchantedGrove | Biome::SkyIsland if column.climate.magic > 0.3 => {
                (p.mystic_grass, p.soil, 3)
            }
            Biome::MushroomGlade => (p.mycelium, p.soil, 3),
            _ => (p.grass, p.soil, 3 + jitter),
        }
    }

    /// Rock at `(x, y, z)` without caves: granite, deep slate, or an ore.
    fn rock(&self, x: i32, y: i32, z: i32, height: i32) -> BlockId {
        let p = self.palette;
        if y == WORLD_BOTTOM_Y {
            return p.deep_stone;
        }
        let cell = unit_f32(hash3(self.seed ^ 0x0E5, x.div_euclid(2), y.div_euclid(2), z.div_euclid(2)));
        if cell < 0.03 && unit_f32(hash3(self.seed ^ 0x0E6, x, y, z)) > 0.3 {
            let ore = match cell {
                c if c < 0.014 && y < height - 2 => Some(p.coal_ore),
                c if (0.014..0.022).contains(&c) && y < SEA_LEVEL + 24 => Some(p.iron_ore),
                c if (0.022..0.026).contains(&c) && y < -14 => Some(p.gold_ore),
                c if c >= 0.026 && y < -26 => Some(p.crystal_ore),
                _ => None,
            };
            if let Some(ore) = ore {
                return ore;
            }
        }
        let deep_line = -18.0 + 4.0 * self.strata.sample(x as f32, z as f32);
        if (y as f32) < deep_line { p.deep_stone } else { p.stone }
    }

    /// Whether ground cell `(x, y, z)` of a column with surface `height` is
    /// carved out by a cave: large flattened caverns plus long tunnels where
    /// two noise fields are both near zero.
    fn is_cave(&self, x: i32, y: i32, z: i32, column: &Column) -> bool {
        // Solid roof below the surface (thicker under water), except where a
        // cave entrance may break through.
        let roof = if column.height <= SEA_LEVEL + 2 {
            7
        } else if column.entrance {
            0
        } else {
            5
        };
        if y <= CAVE_FLOOR_Y || y > column.height - roof {
            return false;
        }
        let (fx, fy, fz) = (x as f32, y as f32, z as f32);
        let depth = (column.height - y) as f32;
        // Big caverns only well below the surface.
        let cavern_threshold = 0.3 + 0.25 * (1.0 - smoothstep(6.0, 30.0, depth));
        if self.caverns.sample3(fx, fy * 1.8, fz) > cavern_threshold {
            return true;
        }
        const TUNNEL: f32 = 0.055;
        if self.tunnels_a.sample3(fx, fy * 1.4, fz).abs() > TUNNEL {
            return false;
        }
        self.tunnels_b.sample3(fx, fy * 1.4, fz).abs() < TUNNEL
    }

    /// Plant growing on a surface block, if any.
    fn plant(&self, biome: Biome, surface: BlockId, x: i32, z: i32) -> Option<BlockId> {
        let p = self.palette;
        let ground = [p.grass, p.mystic_grass, p.mycelium, p.snowy_soil, p.sand];
        if !ground.contains(&surface) {
            return None;
        }
        let r = unit_f32(hash2(self.seed ^ 0x9A47, x, z));
        let meadow = self.flowers.sample(x as f32, z as f32) > 0.12;
        let flower = if hash2(self.seed ^ 0xF10, x.div_euclid(5), z.div_euclid(5)).is_multiple_of(3) {
            p.blue_flower
        } else {
            p.red_flower
        };
        let on_sand = surface == p.sand;
        let pick = |table: &[(f32, BlockId)]| {
            let mut acc = 0.0;
            table.iter().find_map(|&(chance, block)| {
                acc += chance;
                (r < acc).then_some(block)
            })
        };
        match biome {
            Biome::Desert | Biome::Beach if on_sand => pick(&[(0.012, p.dead_bush)]),
            _ if on_sand => None,
            Biome::Plains if meadow => pick(&[(0.14, flower), (0.3, p.tall_grass)]),
            Biome::Plains => pick(&[(0.38, p.tall_grass), (0.01, flower)]),
            Biome::Forest => {
                pick(&[(0.2, p.tall_grass), (0.06, p.fern), (0.02, flower), (0.008, p.mushroom)])
            }
            Biome::BirchGrove => {
                pick(&[(0.26, p.tall_grass), (if meadow { 0.08 } else { 0.02 }, flower), (0.03, p.fern)])
            }
            Biome::Swamp => pick(&[(0.32, p.tall_grass), (0.05, p.fern), (0.04, p.mushroom)]),
            Biome::Taiga => pick(&[(0.16, p.fern), (0.08, p.tall_grass), (0.012, p.mushroom)]),
            Biome::Tundra => pick(&[(0.03, p.tall_grass), (0.01, p.dead_bush)]),
            Biome::Mountains => pick(&[(0.1, p.tall_grass), (0.01, flower)]),
            Biome::EnchantedGrove => pick(&[(0.07, p.glowcap), (0.07, p.blue_flower), (0.22, p.tall_grass)]),
            Biome::MushroomGlade => pick(&[(0.09, p.mushroom), (0.05, p.glowcap)]),
            Biome::SkyIsland => pick(&[(0.06, p.glowcap), (0.05, flower), (0.25, p.tall_grass)]),
            Biome::Ocean | Biome::FrozenOcean | Biome::Beach | Biome::Desert | Biome::SnowyPeaks => None,
        }
    }

    fn fill_chunk(
        &self,
        dimensions: ChunkDimensions,
        position: ChunkPos,
        grid: &ColumnGrid,
        trees: &[Tree],
    ) -> Chunk {
        let edge = dimensions.edge() as i32;
        let origin = dimensions.chunk_origin(position);
        let mut chunk = Chunk::new(dimensions);
        let palette = self.palette;
        let local = |p: BlockPos| {
            let (x, y, z) = (p.x - origin.x, p.y - origin.y, p.z - origin.z);
            ((0..edge).contains(&x) && (0..edge).contains(&y) && (0..edge).contains(&z))
                .then(|| LocalBlockPos::new(x as u8, y as u8, z as u8))
        };
        let (y_lo, y_hi) = (origin.y.max(WORLD_BOTTOM_Y), origin.y + edge - 1);

        if y_lo <= y_hi && origin.y <= grid.max_top {
            for lz in 0..edge {
                for lx in 0..edge {
                    let column = grid.get(lx, lz);
                    let (wx, wz) = (origin.x + lx, origin.z + lz);
                    let set = |chunk: &mut Chunk, y: i32, block: BlockId| {
                        chunk.set(LocalBlockPos::new(lx as u8, (y - origin.y) as u8, lz as u8), block);
                    };
                    let cliff = grid.slope(lx, lz) >= CLIFF_SLOPE;
                    let (top, filler, depth) = self.surface(&column, cliff, wx, wz);
                    let sandstone = matches!(column.biome, Biome::Desert | Biome::Beach);
                    let height = column.height;

                    // Ground, caves and ores.
                    for y in y_lo..=y_hi.min(height) {
                        if self.is_cave(wx, y, wz, &column) {
                            continue;
                        }
                        let below = height - y;
                        let block = if below == 0 {
                            top
                        } else if below < depth {
                            filler
                        } else if sandstone && below < depth + 5 {
                            palette.sandstone
                        } else {
                            self.rock(wx, y, wz, height)
                        };
                        set(&mut chunk, y, block);
                    }

                    // Sea water, frozen over in cold climates.
                    let frozen = column.climate.temperature < -0.45;
                    for y in y_lo.max(height + 1)..=y_hi.min(SEA_LEVEL) {
                        let block = if frozen && y == SEA_LEVEL { palette.ice } else { palette.water };
                        set(&mut chunk, y, block);
                    }

                    // Plants on dry ground.
                    let plant_y = height + 1;
                    if plant_y > SEA_LEVEL
                        && (y_lo..=y_hi).contains(&plant_y)
                        && !self.is_cave(wx, height, wz, &column)
                        && let Some(plant) = self.plant(column.biome, top, wx, wz)
                    {
                        set(&mut chunk, plant_y, plant);
                    }

                    // Floating island.
                    if let Some((bottom, island_top)) = column.island {
                        let island = Column { height: island_top, biome: Biome::SkyIsland, ..column };
                        let (top, filler, depth) = self.surface(&island, false, wx, wz);
                        for y in y_lo.max(bottom)..=y_hi.min(island_top) {
                            let below = island_top - y;
                            let block = if below == 0 {
                                top
                            } else if below < depth {
                                filler
                            } else if column.climate.magic > 0.3
                                && unit_f32(hash3(self.seed ^ 0xC1, wx, y, wz)) < 0.04
                            {
                                palette.crystal
                            } else {
                                palette.stone
                            };
                            set(&mut chunk, y, block);
                        }
                        if (y_lo..=y_hi).contains(&(island_top + 1))
                            && let Some(plant) = self.plant(Biome::SkyIsland, top, wx, wz)
                        {
                            set(&mut chunk, island_top + 1, plant);
                        }
                    }

                    // Crystal outcrops in enchanted groves.
                    if column.biome == Biome::EnchantedGrove && height > SEA_LEVEL && !cliff {
                        let h = hash2(self.seed ^ 0xC2, wx, wz);
                        if unit_f32(h) < 0.006 {
                            let tall = 1 + (h >> 32) as i32 % 3;
                            for y in (height + 1)..=(height + tall) {
                                if (y_lo..=y_hi).contains(&y) {
                                    set(&mut chunk, y, palette.crystal);
                                }
                            }
                        }
                    }
                }
            }
        }

        // Trees: trunks first (they replace plants and leaves), then crowns
        // into air only, so overlapping trees give the same result in any order.
        for tree in trees {
            let log = tree.log(&palette);
            for dy in 0..tree.trunk {
                if let Some(l) = local(BlockPos::new(tree.x, tree.base_y + dy, tree.z)) {
                    chunk.set(l, log);
                }
            }
        }
        for tree in trees {
            let leaves = tree.leaves(&palette);
            for p in tree.crown(self.seed) {
                if let Some(l) = local(p)
                    && chunk.get(l) == Some(BlockId::AIR)
                {
                    chunk.set(l, leaves);
                }
            }
        }
        chunk
    }

    /// Trees whose blocks can reach into column `(cx, cz)`.
    fn trees_near(&self, dimensions: ChunkDimensions, cx: i32, cz: i32) -> Vec<Tree> {
        let edge = dimensions.edge() as i32;
        let origin = dimensions.chunk_origin(ChunkPos::new(cx, 0, cz));
        let (x0, x1) = (origin.x - TREE_RADIUS, origin.x + edge + TREE_RADIUS);
        let (z0, z1) = (origin.z - TREE_RADIUS, origin.z + edge + TREE_RADIUS);
        let mut trees = Vec::new();
        for gz in z0.div_euclid(TREE_CELL)..=z1.div_euclid(TREE_CELL) {
            for gx in x0.div_euclid(TREE_CELL)..=x1.div_euclid(TREE_CELL) {
                if let Some(tree) = self.tree_in_cell(gx, gz)
                    && (x0..x1).contains(&tree.x)
                    && (z0..z1).contains(&tree.z)
                {
                    trees.push(tree);
                }
            }
        }
        trees
    }

    /// At most one tree per grid cell, jittered away from cell borders so
    /// crowns of neighbouring trees rarely merge into a wall.
    fn tree_in_cell(&self, gx: i32, gz: i32) -> Option<Tree> {
        let h = hash2(self.seed ^ 0x7EE5, gx, gz);
        let x = gx * TREE_CELL + 1 + (h % (TREE_CELL as u64 - 2)) as i32;
        let z = gz * TREE_CELL + 1 + ((h >> 8) % (TREE_CELL as u64 - 2)) as i32;
        let column = self.column(x, z);
        let biome = column.surface_biome();
        // Ground trees grow on dry land only; island trees on the island top.
        let surface_of = |c: &Column| match column.island {
            Some(_) => c.island.map(|(_, top)| top),
            None => (c.height > SEA_LEVEL && !c.entrance).then_some(c.height),
        };
        let surface = surface_of(&column)?;
        // Denser and sparser patches inside every biome.
        let patches = (self.forest.sample(x as f32, z as f32) * 1.5 + 1.0).clamp(0.3, 1.6);
        if unit_f32(h.rotate_right(16)) >= biome.tree_density() * patches {
            return None;
        }
        // No trees on slopes: all four neighbours within one block.
        let flat = [(1, 0), (-1, 0), (0, 1), (0, -1)].into_iter().all(|(dx, dz)| {
            surface_of(&self.column(x + dx, z + dz)).is_some_and(|s| (s - surface).abs() <= 1)
        });
        if !flat {
            return None;
        }
        let kind = biome.tree_kind(unit_f32(h.rotate_left(24)));
        let (min, max) = kind.trunk_range();
        let trunk = min + ((h >> 40) % (max - min + 1) as u64) as i32;
        Some(Tree { x, z, base_y: surface + 1, trunk, kind })
    }
}

/// Discrete biome from the continuous column properties.
fn choose_biome(height: i32, climate: Climate, mountain: f32, swampiness: f32, coast: bool) -> Biome {
    let Climate { temperature: t, humidity, magic } = climate;
    if swampiness > 0.45 && height >= SEA_LEVEL - 3 {
        return Biome::Swamp;
    }
    if height < SEA_LEVEL {
        return if t < -0.45 { Biome::FrozenOcean } else { Biome::Ocean };
    }
    if coast && height <= SEA_LEVEL + 2 {
        return Biome::Beach;
    }
    if mountain > 0.35 && height > SEA_LEVEL + 34 {
        return if t < -0.2 { Biome::SnowyPeaks } else { Biome::Mountains };
    }
    if magic > 0.42 && t > -0.35 {
        return if humidity > 0.05 && t > 0.15 { Biome::MushroomGlade } else { Biome::EnchantedGrove };
    }
    match () {
        _ if t < -0.5 => Biome::Tundra,
        _ if t < -0.18 => Biome::Taiga,
        _ if t > 0.38 && humidity < -0.05 => Biome::Desert,
        _ if humidity > 0.08 && t < 0.12 => Biome::BirchGrove,
        _ if humidity > 0.08 => Biome::Forest,
        _ => Biome::Plains,
    }
}

impl Tree {
    fn log(&self, p: &TerrainPalette) -> BlockId {
        match self.kind {
            TreeKind::Oak | TreeKind::SwampOak => p.oak_log,
            TreeKind::Birch => p.birch_log,
            TreeKind::Spruce => p.spruce_log,
            TreeKind::Mystic => p.mystic_log,
            TreeKind::GiantMushroom => p.mushroom_stem,
            TreeKind::Cactus => p.cactus,
        }
    }

    fn leaves(&self, p: &TerrainPalette) -> BlockId {
        match self.kind {
            TreeKind::Oak | TreeKind::SwampOak => p.oak_leaves,
            TreeKind::Birch => p.birch_leaves,
            TreeKind::Spruce => p.spruce_leaves,
            TreeKind::Mystic => p.mystic_leaves,
            TreeKind::GiantMushroom => p.mushroom_cap,
            TreeKind::Cactus => p.cactus,
        }
    }

    /// Crown (leaf or cap) positions; never includes trunk cells.
    fn crown(self, seed: u64) -> Vec<BlockPos> {
        let top = self.base_y + self.trunk - 1;
        let Tree { x, z, .. } = self;
        let trim = |dx: i32, y: i32, dz: i32, chance: f32| {
            unit_f32(hash2(seed ^ 0x1EAF, x + dx + y * 31, z + dz)) < chance
        };
        let mut out = Vec::new();
        let mut push = |dx: i32, y: i32, dz: i32| {
            if !(dx == 0 && dz == 0 && y <= top) {
                out.push(BlockPos::new(x + dx, y, z + dz));
            }
        };
        match self.kind {
            TreeKind::Oak | TreeKind::SwampOak => {
                let wide: i32 = if self.kind == TreeKind::SwampOak { 3 } else { 2 };
                for dy in -2..=1 {
                    let radius = if dy <= -1 { wide } else { 1 };
                    for dz in -radius..=radius {
                        for dx in -radius..=radius {
                            let corner = dx.abs() == radius && dz.abs() == radius;
                            let y = top + dy;
                            if (dy == 1 && corner) || (corner && trim(dx, y, dz, 0.6)) {
                                continue;
                            }
                            if radius == 3 && dx.abs() + dz.abs() > 4 {
                                continue;
                            }
                            push(dx, y, dz);
                        }
                    }
                }
            }
            TreeKind::Birch => {
                for dy in -3..=1 {
                    let radius: i32 = if (-2..=-1).contains(&dy) { 2 } else { 1 };
                    for dz in -radius..=radius {
                        for dx in -radius..=radius {
                            let y = top + dy;
                            let corner = dx.abs() == radius && dz.abs() == radius;
                            let edge = dx.abs() == 2 || dz.abs() == 2;
                            if (corner && (radius == 2 || dy == 1 || trim(dx, y, dz, 0.5)))
                                || (edge && trim(dx, y, dz, 0.45))
                            {
                                continue;
                            }
                            push(dx, y, dz);
                        }
                    }
                }
            }
            TreeKind::Spruce => {
                // Stacked rings shrinking upwards, alternating wide and narrow.
                let lowest = self.base_y + 2;
                for y in lowest..=top + 1 {
                    let from_tip = top + 1 - y;
                    let radius = match from_tip {
                        0 => 0,
                        k if k % 2 == 1 => 1,
                        k => (k / 3 + 1).min(3) - i32::from(k > 6 && k % 4 == 0),
                    };
                    let r2 = radius * radius + radius / 2;
                    for dz in -radius..=radius {
                        for dx in -radius..=radius {
                            if dx * dx + dz * dz <= r2 && !(radius >= 2 && trim(dx, y, dz, 0.08)) {
                                push(dx, y, dz);
                            }
                        }
                    }
                }
            }
            TreeKind::Mystic => {
                // Large rounded crown with drooping strands.
                let centre = top + 1;
                for dy in -3..=2 {
                    for dz in -3..=3 {
                        for dx in -3..=3 {
                            let d = (dx * dx + dz * dz) as f32 / 9.5 + (dy * dy) as f32 / 5.0;
                            let y = centre + dy;
                            if d <= 1.0 && !(d > 0.7 && trim(dx, y, dz, 0.35)) {
                                push(dx, y, dz);
                            }
                        }
                    }
                }
                for (dx, dz) in [(3, 0), (-3, 0), (0, 3), (0, -3), (2, 2), (-2, -2)] {
                    if !trim(dx, centre, dz, 0.5) {
                        push(dx, centre - 3, dz);
                    }
                }
            }
            TreeKind::GiantMushroom => {
                // Flat cap with a rim hanging one block down.
                let y = top + 1;
                for dz in -3i32..=3 {
                    for dx in -3i32..=3 {
                        let d2 = dx * dx + dz * dz;
                        if d2 <= 10 {
                            push(dx, y, dz);
                        }
                        if d2 <= 4 {
                            push(dx, y + 1, dz);
                        }
                        if (8..=10).contains(&d2) {
                            push(dx, y - 1, dz);
                        }
                    }
                }
            }
            TreeKind::Cactus => {}
        }
        out
    }
}

/// Columns of one chunk column plus a one-block border (for slopes).
struct ColumnGrid {
    edge: i32,
    columns: Vec<Column>,
    /// Highest non-tree block of the inner columns.
    max_top: i32,
}

impl ColumnGrid {
    fn new(generator: &TerrainGenerator, dimensions: ChunkDimensions, cx: i32, cz: i32) -> Self {
        let edge = dimensions.edge() as i32;
        let origin = dimensions.chunk_origin(ChunkPos::new(cx, 0, cz));
        let size = edge + 2;
        let mut columns = Vec::with_capacity((size * size) as usize);
        for z in -1..=edge {
            for x in -1..=edge {
                columns.push(generator.column(origin.x + x, origin.z + z));
            }
        }
        let mut grid = ColumnGrid { edge, columns, max_top: WORLD_BOTTOM_Y };
        let mut max_top = WORLD_BOTTOM_Y;
        for z in 0..edge {
            for x in 0..edge {
                // Crystal outcrops reach up to three blocks above the ground.
                max_top = max_top.max(grid.get(x, z).top() + 3);
            }
        }
        grid.max_top = max_top;
        grid
    }

    /// Column at chunk-local `(x, z)`, `-1..=edge`.
    fn get(&self, x: i32, z: i32) -> Column {
        let size = self.edge + 2;
        self.columns[((z + 1) * size + (x + 1)) as usize]
    }

    /// Largest drop to a face-adjacent neighbour column.
    fn slope(&self, x: i32, z: i32) -> i32 {
        let h = self.get(x, z).height;
        [(1, 0), (-1, 0), (0, 1), (0, -1)]
            .into_iter()
            .map(|(dx, dz)| h - self.get(x + dx, z + dz).height)
            .max()
            .unwrap_or(0)
    }

    /// Chunk Y levels that can contain blocks (crowns of trees rooted in
    /// neighbouring columns can reach in, hence the tree allowance).
    fn levels(&self) -> std::ops::RangeInclusive<i32> {
        let edge = self.edge;
        let top = self.max_top + TREE_MAX_HEIGHT + 1;
        WORLD_BOTTOM_Y.div_euclid(edge)..=top.div_euclid(edge)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn palette() -> TerrainPalette {
        let mut next = 0;
        TerrainPalette::from_fn(|_| {
            next += 1;
            BlockId(next)
        })
    }

    fn dims() -> ChunkDimensions {
        ChunkDimensions::new(16).unwrap()
    }

    /// Block lookup over a set of generated columns.
    struct Blocks(Vec<(ChunkPos, Chunk)>);

    impl Blocks {
        fn get(&self, p: BlockPos) -> BlockId {
            let (chunk, local) = dims().split(p);
            self.0.iter().find(|(c, _)| *c == chunk).and_then(|(_, ch)| ch.get(local)).unwrap_or(BlockId::AIR)
        }
    }

    #[test]
    fn palette_roles_are_named_and_distinct() {
        let p = palette();
        assert_eq!(TerrainPalette::NAMES.len(), p.ids().len());
        assert_eq!(TerrainPalette::NAMES[0], "stone");
        assert_eq!(p.stone, BlockId(1));
        let unique: std::collections::BTreeSet<_> = p.ids().into_iter().collect();
        assert_eq!(unique.len(), p.ids().len());
    }

    #[test]
    fn generation_is_deterministic_and_seed_dependent() {
        let a = TerrainGenerator::new(1, palette());
        let b = TerrainGenerator::new(1, palette());
        let c = TerrainGenerator::new(2, palette());
        let column_a = a.generate_column(dims(), 3, -2);
        assert_eq!(column_a, b.generate_column(dims(), 3, -2));
        assert_ne!(column_a, c.generate_column(dims(), 3, -2));
    }

    #[test]
    fn heights_vary_smoothly_within_range() {
        let generator = TerrainGenerator::new(42, palette());
        let mut min = i32::MAX;
        let mut max = i32::MIN;
        for i in -400..400 {
            let h = generator.height_at(i * 13, i * 7);
            assert!((MIN_SURFACE_Y..=MAX_SURFACE_Y).contains(&h));
            min = min.min(h);
            max = max.max(h);
        }
        assert!(max - min >= 30, "terrain too flat: {min}..{max}");
        // Neighbouring columns differ by small steps almost everywhere.
        let steep = (-1000..1000)
            .filter(|&x| (generator.height_at(x, 7) - generator.height_at(x + 1, 7)).abs() > 2)
            .count();
        assert!(steep < 100, "{steep} steep steps");
    }

    #[test]
    fn world_has_oceans_land_and_many_biomes() {
        let generator = TerrainGenerator::new(42, palette());
        let mut counts = BTreeMap::new();
        let mut islands = 0;
        let n = 96;
        for gz in -n..n {
            for gx in -n..n {
                let column = generator.column(gx * 40, gz * 40);
                *counts.entry(column.biome).or_insert(0) += 1;
                islands += usize::from(column.island.is_some());
            }
        }
        let total = (4 * n * n) as f32;
        let share =
            |b: &[Biome]| b.iter().map(|b| counts.get(b).copied().unwrap_or(0)).sum::<i32>() as f32 / total;
        let water = share(&[Biome::Ocean, Biome::FrozenOcean]);
        assert!((0.1..0.6).contains(&water), "ocean share {water}: {counts:?}");
        assert!(counts.len() >= 12, "only {} biomes: {counts:?}", counts.len());
        let fantasy = share(&[Biome::EnchantedGrove, Biome::MushroomGlade]);
        assert!((0.005..0.2).contains(&fantasy), "fantasy share {fantasy}: {counts:?}");
        assert!(islands > 0 && (islands as f32) < total * 0.1, "{islands} of {total} island columns");
    }

    #[test]
    fn surface_layers_follow_the_biome() {
        let generator = TerrainGenerator::new(7, palette());
        let p = palette();
        let mut checked = 0;
        for (cx, cz) in [(0, 0), (40, -12), (-25, 31), (60, 60), (-70, -5)] {
            let blocks = Blocks(generator.generate_column(dims(), cx, cz));
            for z in 0..16 {
                for x in 0..16 {
                    let (wx, wz) = (cx * 16 + x, cz * 16 + z);
                    let column = generator.column(wx, wz);
                    let bottom = blocks.get(BlockPos::new(wx, WORLD_BOTTOM_Y, wz));
                    assert_eq!(bottom, p.deep_stone);
                    assert_eq!(blocks.get(BlockPos::new(wx, WORLD_BOTTOM_Y - 1, wz)), BlockId::AIR);
                    // Open cells between the ground and sea level hold water.
                    for y in column.height + 1..=SEA_LEVEL {
                        let b = blocks.get(BlockPos::new(wx, y, wz));
                        assert!(b == p.water || b == p.ice, "{b:?} at {wx},{y},{wz}");
                    }
                    if generator.is_cave(wx, column.height, wz, &column) {
                        continue;
                    }
                    let top = blocks.get(BlockPos::new(wx, column.height, wz));
                    let allowed = match column.biome {
                        Biome::Desert => vec![p.sand, p.sandstone],
                        Biome::SnowyPeaks => vec![p.snow, p.stone],
                        Biome::Tundra => vec![p.snowy_soil, p.stone],
                        Biome::Ocean | Biome::FrozenOcean => vec![p.sand, p.gravel],
                        Biome::MushroomGlade => vec![p.mycelium, p.stone],
                        _ => vec![
                            p.grass,
                            p.stone,
                            p.sand,
                            p.gravel,
                            p.snow,
                            p.snowy_soil,
                            p.soil,
                            p.mystic_grass,
                        ],
                    };
                    assert!(allowed.contains(&top), "{:?} surface is {top:?}", column.biome);
                    checked += 1;
                }
            }
        }
        assert!(checked > 1000);
    }

    #[test]
    fn caves_and_ores_hollow_out_the_underground() {
        let generator = TerrainGenerator::new(11, palette());
        let p = palette();
        let (mut air, mut rock, mut ores) = (0, 0, 0);
        for (cx, cz) in [(0, 0), (5, 9), (-8, 3)] {
            let blocks = Blocks(generator.generate_column(dims(), cx, cz));
            for z in 0..16 {
                for x in 0..16 {
                    let (wx, wz) = (cx * 16 + x, cz * 16 + z);
                    let h = generator.height_at(wx, wz);
                    for y in WORLD_BOTTOM_Y + 4..h - 8 {
                        let b = blocks.get(BlockPos::new(wx, y, wz));
                        if b == BlockId::AIR {
                            air += 1;
                        } else {
                            rock += 1;
                        }
                        ores += usize::from([p.coal_ore, p.iron_ore, p.gold_ore, p.crystal_ore].contains(&b));
                    }
                }
            }
        }
        let caves = air as f32 / (air + rock) as f32;
        assert!((0.02..0.3).contains(&caves), "cave share {caves}");
        assert!(ores > 20, "{ores} ores");
    }

    #[test]
    fn plants_stand_on_ground_in_open_air() {
        let generator = TerrainGenerator::new(3, palette());
        let p = palette();
        let plants = [p.tall_grass, p.fern, p.red_flower, p.blue_flower, p.dead_bush, p.mushroom, p.glowcap];
        let mut found = 0;
        for (cx, cz) in [(0, 0), (12, -30), (-41, 17), (33, 33)] {
            let blocks = Blocks(generator.generate_column(dims(), cx, cz));
            for z in 0..16 {
                for x in 0..16 {
                    let (wx, wz) = (cx * 16 + x, cz * 16 + z);
                    let column = generator.column(wx, wz);
                    let b = blocks.get(BlockPos::new(wx, column.height + 1, wz));
                    if plants.contains(&b) {
                        found += 1;
                        assert!(column.height >= SEA_LEVEL);
                        let below = blocks.get(BlockPos::new(wx, column.height, wz));
                        assert!(
                            [p.grass, p.mystic_grass, p.mycelium, p.snowy_soil, p.sand].contains(&below),
                            "plant on {below:?}"
                        );
                    }
                }
            }
        }
        assert!(found > 20, "{found} plants");
    }

    #[test]
    fn single_chunks_match_whole_columns() {
        let generator = TerrainGenerator::new(99, palette());
        for (position, chunk) in generator.generate_column(dims(), -1, 4) {
            assert_eq!(generator.generate_chunk(dims(), position), chunk);
        }
    }

    #[test]
    fn trees_cross_chunk_borders_consistently() {
        // Every crown block of every tree exists, whichever chunk it lands in
        // (each chunk generated independently).
        let generator = TerrainGenerator::new(5, palette());
        let mut kinds = std::collections::HashSet::new();
        let mut trees_found = 0;
        for gz in -60..60 {
            for gx in -60..60 {
                if (gx + gz) % 3 != 0 {
                    continue;
                }
                let Some(tree) = generator.tree_in_cell(gx, gz) else { continue };
                trees_found += 1;
                kinds.insert(format!("{:?}", tree.kind));
                if trees_found % 4 != 0 {
                    continue;
                }
                for p in tree.crown(generator.seed) {
                    let (chunk_pos, local) = dims().split(p);
                    let chunk = generator.generate_chunk(dims(), chunk_pos);
                    assert_ne!(chunk.get(local).unwrap(), BlockId::AIR, "missing crown block at {p:?}");
                }
                let trunk_top = BlockPos::new(tree.x, tree.base_y + tree.trunk - 1, tree.z);
                let (chunk_pos, local) = dims().split(trunk_top);
                assert_ne!(generator.generate_chunk(dims(), chunk_pos).get(local), Some(BlockId::AIR));
            }
        }
        assert!(trees_found > 50, "only {trees_found} trees");
        assert!(kinds.len() >= 3, "tree kinds {kinds:?}");
    }

    #[test]
    fn tree_shapes_fit_the_height_and_radius_limits() {
        let kinds = [
            TreeKind::Oak,
            TreeKind::Birch,
            TreeKind::SwampOak,
            TreeKind::Spruce,
            TreeKind::Mystic,
            TreeKind::GiantMushroom,
            TreeKind::Cactus,
        ];
        for kind in kinds {
            let (min, max) = kind.trunk_range();
            for trunk in min..=max {
                let tree = Tree { x: 0, z: 0, base_y: 1, trunk, kind };
                for p in tree.crown(9) {
                    assert!(p.x.abs() <= TREE_RADIUS && p.z.abs() <= TREE_RADIUS, "{kind:?} {p:?}");
                    assert!(p.y <= TREE_MAX_HEIGHT, "{kind:?} trunk {trunk}: {p:?}");
                    assert!(!(p.x == 0 && p.z == 0 && p.y < 1 + trunk), "crown inside trunk");
                }
            }
        }
    }

    #[test]
    fn column_levels_cover_all_blocks() {
        let generator = TerrainGenerator::new(3, palette());
        for (cx, cz) in [(2, 2), (-30, 8), (17, -44)] {
            let levels = generator.column_chunk_levels(dims(), cx, cz);
            let column = generator.generate_column(dims(), cx, cz);
            assert!(!column.is_empty());
            for (position, _) in &column {
                assert!(levels.contains(&position.y));
            }
            // Nothing above the predicted range.
            let above = ChunkPos::new(cx, levels.end() + 1, cz);
            assert!(generator.generate_chunk(dims(), above).is_empty());
        }
    }

    #[test]
    fn spawn_is_on_dry_flat_land() {
        let generator = TerrainGenerator::new(0x5711_DE2A_1105_EED5, palette());
        let (x, y, z) = generator.find_spawn(0, 0);
        let column = generator.column(x, z);
        assert_eq!(y, column.height);
        assert!(y > SEA_LEVEL + 1);
        assert!(column.island.is_none());
        assert!((x.abs() + z.abs()) < 4000, "spawn far away: {x},{z}");
    }
}
