//! Seed-based terrain generation.
//!
//! The generator is a pure function of `(seed, chunk position)`: any chunk
//! can be generated in any order, on any thread, and always comes out the
//! same. Features that cross chunk borders (trees) are decided per world
//! column, so every chunk writes exactly its own part of them.
//!
//! Layers: rolling hills from multi-octave noise, a grass/loam surface over
//! granite, bare rock on steep slopes and scattered trees with forest
//! density driven by a separate low-frequency noise.

use world_core::hash::{hash2, unit_f32};
use world_core::noise::Fbm;
use world_core::{BlockId, BlockPos, ChunkDimensions, ChunkPos, LocalBlockPos};

use crate::chunk::Chunk;

/// Lowest generated block; nothing exists below it.
pub const WORLD_BOTTOM_Y: i32 = -24;
/// Terrain heights are clamped to this range.
pub const MIN_SURFACE_Y: i32 = WORLD_BOTTOM_Y + 4;
pub const MAX_SURFACE_Y: i32 = 56;
/// Tallest tree above its surface block (trunk + crown).
pub const TREE_MAX_HEIGHT: i32 = 8;
/// Horizontal crown radius.
pub const TREE_RADIUS: i32 = 2;
/// Trees are jittered inside a grid of this many blocks.
const TREE_CELL: i32 = 6;
/// Height difference to a neighbour column above which the surface is rock.
const CLIFF_SLOPE: i32 = 3;

/// Block ids used by the generator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TerrainPalette {
    pub stone: BlockId,
    pub soil: BlockId,
    pub grass: BlockId,
    pub log: BlockId,
    pub leaves: BlockId,
}

/// Deterministic terrain generator.
#[derive(Clone, Debug)]
pub struct TerrainGenerator {
    seed: u64,
    palette: TerrainPalette,
    continents: Fbm,
    hills: Fbm,
    detail: Fbm,
    forest: Fbm,
}

/// A planned tree: trunk base column and height.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Tree {
    x: i32,
    z: i32,
    /// First trunk block (one above the surface).
    base_y: i32,
    trunk: i32,
}

impl TerrainGenerator {
    pub fn new(seed: u64, palette: TerrainPalette) -> Self {
        let sub = |salt: u64| world_core::hash::mix64(seed ^ salt);
        TerrainGenerator {
            seed,
            palette,
            continents: Fbm::new(sub(0xC0), 1.0 / 320.0).with_octaves(3),
            hills: Fbm::new(sub(0x41), 1.0 / 72.0).with_octaves(4),
            detail: Fbm::new(sub(0xDE), 1.0 / 18.0).with_octaves(2),
            forest: Fbm::new(sub(0xF0), 1.0 / 140.0).with_octaves(2),
        }
    }

    pub const fn seed(&self) -> u64 {
        self.seed
    }

    pub const fn palette(&self) -> TerrainPalette {
        self.palette
    }

    /// Y of the topmost terrain block (without trees) of column `(x, z)`.
    pub fn height_at(&self, x: i32, z: i32) -> i32 {
        let (fx, fz) = (x as f32, z as f32);
        // Low plains to high hills: the continent value scales hill amplitude.
        let continent = self.continents.sample(fx, fz);
        let hilliness = 0.35 + 0.65 * ((continent + 1.0) * 0.5).powf(1.5);
        let hills = self.hills.sample(fx, fz);
        // Squaring the positive side gives broad valleys and sharper tops.
        let shaped = if hills > 0.0 { hills * (0.6 + hills) } else { hills * 0.7 };
        let height = 6.0 + 10.0 * continent + 26.0 * hilliness * shaped + 1.5 * self.detail.sample(fx, fz);
        (height.round() as i32).clamp(MIN_SURFACE_Y, MAX_SURFACE_Y)
    }

    /// Chunk Y levels of column `(cx, cz)` that can contain blocks.
    pub fn column_chunk_levels(
        &self,
        dimensions: ChunkDimensions,
        cx: i32,
        cz: i32,
    ) -> std::ops::RangeInclusive<i32> {
        let edge = dimensions.edge() as i32;
        let origin = dimensions.chunk_origin(ChunkPos::new(cx, 0, cz));
        let mut top = WORLD_BOTTOM_Y;
        for z in origin.z..origin.z + edge {
            for x in origin.x..origin.x + edge {
                top = top.max(self.height_at(x, z));
            }
        }
        // Crowns of trees rooted in neighbouring columns can reach in.
        let top = top + TREE_MAX_HEIGHT + 1;
        WORLD_BOTTOM_Y.div_euclid(edge)..=top.div_euclid(edge)
    }

    /// Generates every non-empty chunk of column `(cx, cz)`, bottom to top.
    pub fn generate_column(&self, dimensions: ChunkDimensions, cx: i32, cz: i32) -> Vec<(ChunkPos, Chunk)> {
        let heights = HeightGrid::new(self, dimensions, cx, cz);
        let trees = self.trees_near(dimensions, cx, cz);
        self.column_chunk_levels(dimensions, cx, cz)
            .filter_map(|cy| {
                let position = ChunkPos::new(cx, cy, cz);
                let chunk = self.fill_chunk(dimensions, position, &heights, &trees);
                (!chunk.is_empty()).then_some((position, chunk))
            })
            .collect()
    }

    /// Generates one chunk (possibly empty).
    pub fn generate_chunk(&self, dimensions: ChunkDimensions, position: ChunkPos) -> Chunk {
        let heights = HeightGrid::new(self, dimensions, position.x, position.z);
        let trees = self.trees_near(dimensions, position.x, position.z);
        self.fill_chunk(dimensions, position, &heights, &trees)
    }

    fn fill_chunk(
        &self,
        dimensions: ChunkDimensions,
        position: ChunkPos,
        heights: &HeightGrid,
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

        // Terrain columns.
        if origin.y <= heights.max && origin.y + edge > WORLD_BOTTOM_Y {
            for lz in 0..edge {
                for lx in 0..edge {
                    let height = heights.get(lx, lz);
                    let cliff = heights.slope(lx, lz) >= CLIFF_SLOPE;
                    let (wx, wz) = (origin.x + lx, origin.z + lz);
                    let soil_depth = 2 + (hash2(self.seed, wx, wz) % 3) as i32;
                    let y_min = origin.y.max(WORLD_BOTTOM_Y);
                    let y_max = (origin.y + edge - 1).min(height);
                    for y in y_min..=y_max {
                        let block = if cliff {
                            palette.stone
                        } else if y == height {
                            palette.grass
                        } else if y > height - soil_depth {
                            palette.soil
                        } else {
                            palette.stone
                        };
                        chunk.set(LocalBlockPos::new(lx as u8, (y - origin.y) as u8, lz as u8), block);
                    }
                }
            }
        }

        // Trees: trunks first (they replace leaves), then crowns into air only,
        // so overlapping trees give the same result in any order.
        for tree in trees {
            for dy in 0..tree.trunk {
                if let Some(l) = local(BlockPos::new(tree.x, tree.base_y + dy, tree.z)) {
                    chunk.set(l, palette.log);
                }
            }
        }
        for tree in trees {
            for p in tree.crown(self.seed) {
                if let Some(l) = local(p)
                    && chunk.get(l) == Some(BlockId::AIR)
                {
                    chunk.set(l, palette.leaves);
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
        // Forest density 2 %..70 % of cells.
        let density =
            0.02 + 0.68 * ((self.forest.sample(x as f32, z as f32) + 0.15).clamp(0.0, 1.0)).powf(1.3);
        if unit_f32(h.rotate_right(16)) >= density {
            return None;
        }
        let height = self.height_at(x, z);
        // No trees on cliffs: all four neighbours must be within one block.
        let flat = [(1, 0), (-1, 0), (0, 1), (0, -1)]
            .into_iter()
            .all(|(dx, dz)| (self.height_at(x + dx, z + dz) - height).abs() <= 1);
        if !flat {
            return None;
        }
        let trunk = 4 + ((h >> 40) % 3) as i32;
        Some(Tree { x, z, base_y: height + 1, trunk })
    }
}

impl Tree {
    /// Leaf positions: two wide layers around the trunk top, a narrow layer
    /// and a small cap. Outer corners are randomly trimmed.
    fn crown(self, seed: u64) -> impl Iterator<Item = BlockPos> {
        let top = self.base_y + self.trunk - 1;
        let Tree { x, z, .. } = self;
        (-2..=1).flat_map(move |dy: i32| {
            let radius = if dy <= -1 { TREE_RADIUS } else { 1 };
            (-radius..=radius).flat_map(move |dz| {
                (-radius..=radius).filter_map(move |dx| {
                    let corner = dx.abs() == radius && dz.abs() == radius;
                    let y = top + dy;
                    if dy == 1 && corner {
                        return None; // plus-shaped cap
                    }
                    if corner && unit_f32(hash2(seed ^ 0x1EAF, x + dx + y * 31, z + dz)) < 0.6 {
                        return None;
                    }
                    if dx == 0 && dz == 0 && dy < 1 {
                        return None; // trunk
                    }
                    Some(BlockPos::new(x + dx, y, z + dz))
                })
            })
        })
    }
}

/// Heights of one chunk column plus a one-block border (for slopes).
struct HeightGrid {
    edge: i32,
    heights: Vec<i32>,
    max: i32,
}

impl HeightGrid {
    fn new(generator: &TerrainGenerator, dimensions: ChunkDimensions, cx: i32, cz: i32) -> Self {
        let edge = dimensions.edge() as i32;
        let origin = dimensions.chunk_origin(ChunkPos::new(cx, 0, cz));
        let size = edge + 2;
        let mut heights = Vec::with_capacity((size * size) as usize);
        for z in -1..=edge {
            for x in -1..=edge {
                heights.push(generator.height_at(origin.x + x, origin.z + z));
            }
        }
        let max = heights.iter().copied().max().unwrap_or(WORLD_BOTTOM_Y);
        HeightGrid { edge, heights, max }
    }

    /// Height at chunk-local column `(x, z)`, `-1..=edge`.
    fn get(&self, x: i32, z: i32) -> i32 {
        let size = self.edge + 2;
        self.heights[((z + 1) * size + (x + 1)) as usize]
    }

    /// Largest drop to a face-adjacent neighbour column.
    fn slope(&self, x: i32, z: i32) -> i32 {
        let h = self.get(x, z);
        [(1, 0), (-1, 0), (0, 1), (0, -1)]
            .into_iter()
            .map(|(dx, dz)| h - self.get(x + dx, z + dz))
            .max()
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn palette() -> TerrainPalette {
        TerrainPalette {
            stone: BlockId(1),
            soil: BlockId(2),
            grass: BlockId(3),
            log: BlockId(4),
            leaves: BlockId(5),
        }
    }

    fn dims() -> ChunkDimensions {
        ChunkDimensions::new(16).unwrap()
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
        for x in -300..300 {
            let h = generator.height_at(x * 3, x * 2);
            assert!((MIN_SURFACE_Y..=MAX_SURFACE_Y).contains(&h));
            min = min.min(h);
            max = max.max(h);
        }
        assert!(max - min >= 12, "terrain too flat: {min}..{max}");
        // Neighbouring columns differ by small steps almost everywhere.
        let steep = (-500..500)
            .filter(|&x| (generator.height_at(x, 7) - generator.height_at(x + 1, 7)).abs() > 2)
            .count();
        assert!(steep < 50, "{steep} steep steps");
    }

    #[test]
    fn surface_is_grass_over_soil_over_stone() {
        let generator = TerrainGenerator::new(7, palette());
        let column = generator.generate_column(dims(), 0, 0);
        let block_at = |p: BlockPos| {
            let (chunk, local) = dims().split(p);
            column.iter().find(|(c, _)| *c == chunk).and_then(|(_, ch)| ch.get(local)).unwrap_or(BlockId::AIR)
        };
        let mut grass_columns = 0;
        for z in 0..16 {
            for x in 0..16 {
                let h = generator.height_at(x, z);
                let top = block_at(BlockPos::new(x, h, z));
                assert!(top == palette().grass || top == palette().stone, "surface at {x},{z} is {top:?}");
                assert_eq!(block_at(BlockPos::new(x, WORLD_BOTTOM_Y, z)), palette().stone);
                assert_eq!(block_at(BlockPos::new(x, WORLD_BOTTOM_Y - 1, z)), BlockId::AIR);
                if top == palette().grass {
                    grass_columns += 1;
                    assert_eq!(block_at(BlockPos::new(x, h - 1, z)), palette().soil);
                }
            }
        }
        assert!(grass_columns > 128, "mostly grassy: {grass_columns}");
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
        // Find a tree whose crown overhangs a chunk border and check both
        // chunks agree on the leaves (each generated independently).
        let generator = TerrainGenerator::new(5, palette());
        let mut trees_found = 0;
        for gz in -20..20 {
            for gx in -20..20 {
                let Some(tree) = generator.tree_in_cell(gx, gz) else { continue };
                trees_found += 1;
                for p in tree.crown(generator.seed) {
                    let (chunk_pos, local) = dims().split(p);
                    let chunk = generator.generate_chunk(dims(), chunk_pos);
                    let block = chunk.get(local).unwrap();
                    assert_ne!(block, BlockId::AIR, "missing crown block at {p:?}");
                }
                let trunk_top = BlockPos::new(tree.x, tree.base_y + tree.trunk - 1, tree.z);
                let (chunk_pos, local) = dims().split(trunk_top);
                assert_eq!(generator.generate_chunk(dims(), chunk_pos).get(local), Some(palette().log));
            }
        }
        assert!(trees_found > 50, "only {trees_found} trees");
    }

    #[test]
    fn column_levels_cover_all_blocks() {
        let generator = TerrainGenerator::new(3, palette());
        let levels = generator.column_chunk_levels(dims(), 2, 2);
        let column = generator.generate_column(dims(), 2, 2);
        assert!(!column.is_empty());
        for (position, _) in &column {
            assert!(levels.contains(&position.y));
        }
        // Nothing above the predicted range.
        let above = ChunkPos::new(2, levels.end() + 1, 2);
        assert!(generator.generate_chunk(dims(), above).is_empty());
    }
}
