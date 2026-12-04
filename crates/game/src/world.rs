//! Runtime voxel world: chunk storage, terrain streaming around the player,
//! dirty tracking and background meshing (one mesh entity per chunk and
//! render layer: opaque, cutout, translucent).
//!
//! - Every block edit goes through [`VoxelWorld::set_block`], which marks
//!   the edited chunk — and neighbouring chunks when the block sits on a
//!   chunk boundary — as dirty.
//! - Loading or unloading a chunk marks its 26 loaded neighbours dirty too:
//!   their boundary faces and ambient occlusion depend on it.
//! - Terrain columns are generated on the async compute pool
//!   ([`TerrainStreaming`]); dirty chunks are snapshotted
//!   ([`ChunkNeighborhood`]) and meshed there as well, nearest first. The
//!   main thread only copies data in and uploads finished meshes.
//! - Every edit is also remembered in [`WorldEdits`] for the whole session
//!   (and written to the save file by `crate::save`): regenerated chunks get
//!   their edits back before they are inserted, so nothing is lost when the
//!   player walks away and comes back.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::tasks::futures::check_ready;
use bevy::tasks::{AsyncComputeTaskPool, Task};
use voxel_engine::{
    Chunk, ChunkMap, ChunkMesh, ChunkNeighborhood, TerrainGenerator, WorldEdits, mesh_neighborhood,
};
use world_core::{BlockId, BlockPos, BlockRegistry, ChunkDimensions, ChunkPos, RenderLayer};

use crate::blocks::{BlockRenderAssets, Blocks, PrototypeBlocks};
use crate::player::FirstPersonController;
use crate::render_bridge::mesh_from_data;

/// Edge length of runtime chunks, in blocks.
pub const WORLD_CHUNK_EDGE: u32 = 16;
/// Seed of a new world (a loaded save brings its own, see [`WorldSeed`]).
pub const WORLD_SEED: u64 = 0x5711_DE2A_1105_EED5;
/// Columns kept loaded around the player, in chunks (radius).
pub const VIEW_RADIUS: i32 = if cfg!(target_os = "android") { 5 } else { 8 };
/// Columns are unloaded only this many chunks beyond the view radius, so
/// walking back and forth along a border does not regenerate them.
const UNLOAD_MARGIN: i32 = 2;
/// Background generation / meshing jobs in flight at once.
const MAX_GENERATION_TASKS: usize = 4;
const MAX_MESH_TASKS: usize = 12;

/// Mesh entities of one chunk, indexed like [`ChunkMesh::LAYERS`].
type ChunkEntities = [Option<Entity>; 3];

const fn layer_index(layer: RenderLayer) -> usize {
    match layer {
        RenderLayer::Opaque => 0,
        RenderLayer::Cutout => 1,
        RenderLayer::Translucent => 2,
    }
}

/// Chunk data of the loaded world plus the bookkeeping needed to keep the
/// rendered chunk meshes in sync with it.
#[derive(Resource)]
pub struct VoxelWorld {
    chunks: ChunkMap,
    dirty: BTreeSet<ChunkPos>,
    entities: HashMap<ChunkPos, ChunkEntities>,
    meshing: HashMap<ChunkPos, Task<ChunkMesh>>,
    edits: WorldEdits,
    /// Incremented by every block change (used to detect unsaved edits).
    revision: u64,
}

/// Seed the terrain of this world is generated from.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorldSeed(pub u64);

impl Default for WorldSeed {
    fn default() -> Self {
        WorldSeed(WORLD_SEED)
    }
}

impl VoxelWorld {
    pub fn new(dimensions: ChunkDimensions) -> Self {
        VoxelWorld {
            chunks: ChunkMap::new(dimensions),
            dirty: BTreeSet::new(),
            entities: HashMap::new(),
            meshing: HashMap::new(),
            edits: WorldEdits::new(dimensions),
            revision: 0,
        }
    }

    /// Every block changed by the player this session (and loaded saves).
    pub fn edits(&self) -> &WorldEdits {
        &self.edits
    }

    /// Replaces the remembered edits (after loading a save). Chunks loaded
    /// later get them applied; call before terrain streaming starts.
    pub fn set_edits(&mut self, edits: WorldEdits) {
        assert_eq!(edits.dimensions(), self.chunks.dimensions(), "edits use the world chunk size");
        self.edits = edits;
    }

    /// Changes with every edit; compare to detect unsaved changes.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Read access to the chunk data (sampling, raycasts, collision).
    pub fn chunks(&self) -> &ChunkMap {
        &self.chunks
    }

    /// Changes one block and marks every chunk whose mesh it affects.
    /// Returns the previous block.
    pub fn set_block(&mut self, position: BlockPos, block: BlockId) -> BlockId {
        let previous = self.chunks.set_block(position, block);
        if previous != block {
            self.edits.record(position, block);
            self.revision += 1;
            // Ambient occlusion reaches one block across edges and corners,
            // so every chunk touching the 3×3×3 cube around the block counts.
            let dimensions = self.chunks.dimensions();
            for dy in -1..=1 {
                for dz in -1..=1 {
                    for dx in -1..=1 {
                        let neighbour = BlockPos::new(position.x + dx, position.y + dy, position.z + dz);
                        let chunk = dimensions.chunk_of(neighbour);
                        if self.chunks.get(chunk).is_some() {
                            self.dirty.insert(chunk);
                        }
                    }
                }
            }
        }
        previous
    }

    /// Adds (or replaces) a whole chunk; it and its loaded neighbours are re-meshed.
    pub fn insert_chunk(&mut self, position: ChunkPos, chunk: Chunk) {
        self.chunks.insert(position, chunk).expect("generated chunks use the world chunk size");
        self.mark_with_neighbours(position);
    }

    /// Inserts the freshly generated chunks of column `(cx, cz)` after
    /// applying the player's edits to them. Edited chunks the generator
    /// left out (empty sky or caves) are created so builds there come back.
    pub fn insert_generated_column(&mut self, cx: i32, cz: i32, chunks: Vec<(ChunkPos, Chunk)>) {
        let dimensions = self.chunks.dimensions();
        let missing: Vec<ChunkPos> =
            self.edits.chunks_in_column(cx, cz).filter(|p| chunks.iter().all(|(q, _)| q != p)).collect();
        let empty = missing.into_iter().map(|p| (p, Chunk::new(dimensions)));
        for (position, mut chunk) in chunks.into_iter().chain(empty) {
            self.edits.apply(position, &mut chunk);
            if !chunk.is_empty() {
                self.insert_chunk(position, chunk);
            }
        }
    }

    /// Removes a chunk; its loaded neighbours are re-meshed. Returns whether
    /// it was loaded. The chunk's mesh entity is despawned by the mesher.
    pub fn remove_chunk(&mut self, position: ChunkPos) -> bool {
        let removed = self.chunks.remove(position).is_some();
        if removed {
            self.mark_with_neighbours(position);
        }
        removed
    }

    fn mark_with_neighbours(&mut self, position: ChunkPos) {
        for dy in -1..=1 {
            for dz in -1..=1 {
                for dx in -1..=1 {
                    let neighbour = ChunkPos::new(position.x + dx, position.y + dy, position.z + dz);
                    if neighbour == position || self.chunks.get(neighbour).is_some() {
                        self.dirty.insert(neighbour);
                    }
                }
            }
        }
    }

    /// Chunks waiting for a mesh rebuild, in deterministic order.
    pub fn dirty_chunks(&self) -> impl Iterator<Item = ChunkPos> + '_ {
        self.dirty.iter().copied()
    }

    /// Highest block with a collision box in column `(x, z)`, searching down
    /// from `from_y`. `None` if nothing solid is loaded there.
    pub fn top_solid_y(
        &self,
        registry: &BlockRegistry,
        x: i32,
        z: i32,
        from_y: i32,
        to_y: i32,
    ) -> Option<i32> {
        (to_y..=from_y)
            .rev()
            .find(|&y| self.chunks.collision_box_at(registry, BlockPos::new(x, y, z)).is_some())
    }

    #[cfg(test)]
    fn take_dirty(&mut self) -> BTreeSet<ChunkPos> {
        std::mem::take(&mut self.dirty)
    }
}

impl Default for VoxelWorld {
    fn default() -> Self {
        VoxelWorld::new(world_dimensions())
    }
}

pub fn world_dimensions() -> ChunkDimensions {
    ChunkDimensions::new(WORLD_CHUNK_EDGE).expect("world chunk edge is a supported power of two")
}

/// Block cell containing world position `p`.
pub fn block_containing(p: Vec3) -> BlockPos {
    BlockPos::new(p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32)
}

/// Column `(cx, cz)` of chunks containing world position `p`.
pub fn column_of(p: Vec3) -> IVec2 {
    let edge = WORLD_CHUNK_EDGE as f32;
    IVec2::new((p.x / edge).floor() as i32, (p.z / edge).floor() as i32)
}

/// Which terrain columns are loaded or being generated.
#[derive(Resource)]
pub struct TerrainStreaming {
    generator: Arc<TerrainGenerator>,
    pub radius: i32,
    loaded: BTreeSet<IVec2Key>,
    pending: HashMap<IVec2Key, Task<Vec<(ChunkPos, Chunk)>>>,
}

/// `IVec2` with a total order (for deterministic iteration).
type IVec2Key = (i32, i32);

impl TerrainStreaming {
    pub fn new(generator: TerrainGenerator, radius: i32) -> Self {
        TerrainStreaming {
            generator: Arc::new(generator),
            radius,
            loaded: BTreeSet::new(),
            pending: HashMap::new(),
        }
    }

    pub fn generator(&self) -> &TerrainGenerator {
        &self.generator
    }

    /// Whether the terrain of the column containing `p` is in the world.
    pub fn is_loaded_at(&self, p: Vec3) -> bool {
        let column = column_of(p);
        self.loaded.contains(&(column.x, column.y))
    }

    pub fn loaded_columns(&self) -> usize {
        self.loaded.len()
    }

    /// Columns that should be loaded around `center`, nearest first.
    pub fn wanted_columns(center: IVec2, radius: i32) -> Vec<IVec2Key> {
        let mut wanted = Vec::new();
        for dz in -radius..=radius {
            for dx in -radius..=radius {
                // Round view area: a square would load ~27 % more columns.
                if dx * dx + dz * dz <= radius * radius + radius {
                    wanted.push((dx * dx + dz * dz, (center.x + dx, center.y + dz)));
                }
            }
        }
        wanted.sort_unstable();
        wanted.into_iter().map(|(_, column)| column).collect()
    }
}

pub struct VoxelWorldPlugin;

impl Plugin for VoxelWorldPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<VoxelWorld>()
            .init_resource::<WorldSeed>()
            .add_systems(PreStartup, init_terrain_streaming)
            .add_systems(
                Update,
                (stream_terrain, remesh_dirty_chunks).chain().after(crate::interaction::apply_block_actions),
            );
    }
}

pub(crate) fn init_terrain_streaming(
    mut commands: Commands,
    ids: Res<PrototypeBlocks>,
    seed: Res<WorldSeed>,
) {
    let generator = TerrainGenerator::new(seed.0, ids.terrain_palette());
    commands.insert_resource(TerrainStreaming::new(generator, VIEW_RADIUS));
}

/// Collects finished columns, unloads far ones and starts new generation
/// jobs around the player.
fn stream_terrain(
    mut world: ResMut<VoxelWorld>,
    mut streaming: ResMut<TerrainStreaming>,
    player: Query<&Transform, With<FirstPersonController>>,
) {
    let Ok(transform) = player.single() else {
        return;
    };
    let center = column_of(transform.translation);
    let streaming = &mut *streaming;

    // 1. Finished jobs.
    let mut finished = Vec::new();
    for (&column, task) in &mut streaming.pending {
        if let Some(chunks) = check_ready(task) {
            finished.push((column, chunks));
        }
    }
    for (column, chunks) in finished {
        streaming.pending.remove(&column);
        streaming.loaded.insert(column);
        world.insert_generated_column(column.0, column.1, chunks);
    }

    // 2. Unload columns far outside the view (their edits stay in
    //    `WorldEdits` and come back with the column).
    let keep = streaming.radius + UNLOAD_MARGIN;
    let far = |(x, z): IVec2Key| (x - center.x).abs().max((z - center.y).abs()) > keep;
    let unload: Vec<IVec2Key> = streaming.loaded.iter().copied().filter(|&c| far(c)).collect();
    if !unload.is_empty() {
        let positions: Vec<ChunkPos> =
            world.chunks().positions().filter(|p| unload.contains(&(p.x, p.z))).collect();
        for position in positions {
            world.remove_chunk(position);
        }
        for column in unload {
            streaming.loaded.remove(&column);
        }
    }
    // Dropping a task cancels it.
    streaming.pending.retain(|&column, _| !far(column));

    // 3. New jobs, nearest first.
    let pool = AsyncComputeTaskPool::get();
    let dimensions = world.chunks().dimensions();
    for column in TerrainStreaming::wanted_columns(center, streaming.radius) {
        if streaming.pending.len() >= MAX_GENERATION_TASKS {
            break;
        }
        if streaming.loaded.contains(&column) || streaming.pending.contains_key(&column) {
            continue;
        }
        let generator = Arc::clone(&streaming.generator);
        let task = pool.spawn(async move { generator.generate_column(dimensions, column.0, column.1) });
        streaming.pending.insert(column, task);
    }
}

/// Uploads finished meshes and starts background meshing of the dirty
/// chunks nearest to the player.
fn remesh_dirty_chunks(
    mut commands: Commands,
    mut world: ResMut<VoxelWorld>,
    blocks: Res<Blocks>,
    render: Option<Res<BlockRenderAssets>>,
    mut meshes: ResMut<Assets<Mesh>>,
    player: Query<&Transform, With<FirstPersonController>>,
) {
    let Some(render) = render else {
        return;
    };
    let world = &mut *world;
    let dimensions = world.chunks.dimensions();

    // 1. Finished meshes.
    let mut finished = Vec::new();
    for (&position, task) in &mut world.meshing {
        if let Some(data) = check_ready(task) {
            finished.push((position, data));
        }
    }
    for (position, mesh) in finished {
        world.meshing.remove(&position);
        if mesh.is_empty() || world.chunks.get(position).is_none() {
            despawn_chunk(&mut commands, &mut world.entities, position);
            continue;
        }
        let origin = dimensions.chunk_origin(position);
        let transform = Transform::from_xyz(origin.x as f32, origin.y as f32, origin.z as f32);
        let slots = world.entities.entry(position).or_default();
        for (layer, data) in mesh.into_layers() {
            let slot = &mut slots[layer_index(layer)];
            if data.is_empty() {
                if let Some(entity) = slot.take() {
                    commands.entity(entity).despawn();
                }
                continue;
            }
            let handle = Mesh3d(meshes.add(mesh_from_data(data)));
            match *slot {
                Some(entity) => {
                    commands.entity(entity).insert(handle);
                }
                None => {
                    let mut entity = commands.spawn((
                        Name::new(format!("Chunk {} {} {} {layer:?}", position.x, position.y, position.z)),
                        handle,
                        MeshMaterial3d(render.material(layer)),
                        transform,
                    ));
                    if layer == RenderLayer::Translucent {
                        // Water and ice let the light through.
                        entity.insert(NotShadowCaster);
                    }
                    *slot = Some(entity.id());
                }
            }
        }
    }

    // 2. New jobs. A chunk already being meshed stays dirty and is picked
    //    up again once its current job has finished.
    let free = MAX_MESH_TASKS.saturating_sub(world.meshing.len());
    if free == 0 || world.dirty.is_empty() {
        return;
    }
    let center =
        player.single().map(|t| dimensions.chunk_of(block_containing(t.translation))).unwrap_or_default();
    let distance = |p: &ChunkPos| {
        let (dx, dy, dz) = (p.x - center.x, p.y - center.y, p.z - center.z);
        dx * dx + dy * dy + dz * dz
    };
    let mut candidates: Vec<ChunkPos> =
        world.dirty.iter().copied().filter(|p| !world.meshing.contains_key(p)).collect();
    candidates.sort_by_key(distance);
    let pool = AsyncComputeTaskPool::get();
    for position in candidates.into_iter().take(free) {
        world.dirty.remove(&position);
        if world.chunks.get(position).is_none() {
            // Unloaded (or never existed): drop its meshes right away.
            despawn_chunk(&mut commands, &mut world.entities, position);
            continue;
        }
        let snapshot = ChunkNeighborhood::capture(&world.chunks, position);
        let registry = Arc::clone(&blocks.0);
        let atlas = render.atlas;
        let task = pool.spawn(async move { mesh_neighborhood(&snapshot, &registry, &atlas) });
        world.meshing.insert(position, task);
    }
}

/// Despawns every mesh entity of `position`.
fn despawn_chunk(
    commands: &mut Commands,
    entities: &mut HashMap<ChunkPos, ChunkEntities>,
    position: ChunkPos,
) {
    for entity in entities.remove(&position).into_iter().flatten().flatten() {
        commands.entity(entity).despawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_mark_own_and_boundary_neighbour_chunks_dirty() {
        let mut world = VoxelWorld::default();
        let edge = WORLD_CHUNK_EDGE as i32;
        world.set_block(BlockPos::new(0, 0, 0), BlockId(1));
        world.set_block(BlockPos::new(-1, 0, 0), BlockId(1));
        world.take_dirty();

        // Unchanged writes do not cause rebuilds.
        assert_eq!(world.set_block(BlockPos::new(0, 0, 0), BlockId(1)), BlockId(1));
        assert_eq!(world.dirty_chunks().count(), 0);

        // Removing a boundary block re-meshes both chunks sharing the seam.
        assert_eq!(world.set_block(BlockPos::new(0, 0, 0), BlockId::AIR), BlockId(1));
        assert_eq!(
            world.dirty_chunks().collect::<Vec<_>>(),
            vec![ChunkPos::new(-1, 0, 0), ChunkPos::new(0, 0, 0)]
        );
        world.take_dirty();

        // An interior edit touches only its own chunk.
        world.set_block(BlockPos::new(edge / 2, 1, edge / 2), BlockId(1));
        assert_eq!(world.dirty_chunks().collect::<Vec<_>>(), vec![ChunkPos::new(0, 0, 0)]);
    }

    #[test]
    fn loading_and_unloading_invalidates_loaded_neighbours() {
        let mut world = VoxelWorld::default();
        let dims = world_dimensions();
        let solid = || {
            let mut chunk = Chunk::new(dims);
            chunk.set(world_core::LocalBlockPos::new(0, 0, 0), BlockId(1));
            chunk
        };
        world.insert_chunk(ChunkPos::new(0, 0, 0), solid());
        world.insert_chunk(ChunkPos::new(5, 0, 0), solid());
        world.take_dirty();

        world.insert_chunk(ChunkPos::new(1, 1, 0), solid());
        // Itself plus the diagonal neighbour (0,0,0); (5,0,0) is far away.
        assert_eq!(
            world.dirty_chunks().collect::<Vec<_>>(),
            vec![ChunkPos::new(0, 0, 0), ChunkPos::new(1, 1, 0)]
        );
        world.take_dirty();

        assert!(world.remove_chunk(ChunkPos::new(1, 1, 0)));
        assert!(!world.remove_chunk(ChunkPos::new(1, 1, 0)));
        // The removed chunk stays listed so its mesh entity gets dropped.
        assert_eq!(
            world.dirty_chunks().collect::<Vec<_>>(),
            vec![ChunkPos::new(0, 0, 0), ChunkPos::new(1, 1, 0)]
        );
    }

    #[test]
    fn edits_survive_unloading_and_regeneration() {
        let mut world = VoxelWorld::default();
        let dims = world_dimensions();
        let ground = || {
            let mut chunk = Chunk::new(dims);
            for x in 0..WORLD_CHUNK_EDGE as u8 {
                for z in 0..WORLD_CHUNK_EDGE as u8 {
                    chunk.set(world_core::LocalBlockPos::new(x, 0, z), BlockId(1));
                }
            }
            chunk
        };
        world.insert_generated_column(0, 0, vec![(ChunkPos::new(0, 0, 0), ground())]);
        let revision = world.revision();
        world.set_block(BlockPos::new(0, 0, 0), BlockId::AIR); // dig
        world.set_block(BlockPos::new(3, 40, 3), BlockId(2)); // build into empty sky
        assert_eq!(world.set_block(BlockPos::new(3, 40, 3), BlockId(2)), BlockId(2)); // no-op
        assert_eq!(world.revision(), revision + 2);
        assert_eq!(world.edits().len(), 2);

        world.remove_chunk(ChunkPos::new(0, 0, 0));
        world.remove_chunk(ChunkPos::new(0, 2, 0));
        assert!(world.chunks().is_empty());

        // Regenerating the column restores both edits.
        world.insert_generated_column(0, 0, vec![(ChunkPos::new(0, 0, 0), ground())]);
        assert_eq!(world.chunks().block_at(BlockPos::new(0, 0, 0)), Some(BlockId::AIR));
        assert_eq!(world.chunks().block_at(BlockPos::new(1, 0, 0)), Some(BlockId(1)));
        assert_eq!(world.chunks().block_at(BlockPos::new(3, 40, 3)), Some(BlockId(2)));
        // Other columns are not affected.
        world.insert_generated_column(1, 0, vec![(ChunkPos::new(1, 0, 0), ground())]);
        assert_eq!(world.chunks().block_at(BlockPos::new(16, 0, 0)), Some(BlockId(1)));
    }

    #[test]
    fn wanted_columns_are_round_and_nearest_first() {
        let columns = TerrainStreaming::wanted_columns(IVec2::new(10, -3), 4);
        assert_eq!(columns[0], (10, -3));
        assert!(columns.contains(&(14, -3)));
        assert!(!columns.contains(&(14, 1)), "corners of the square are skipped");
        let d = |(x, z): IVec2Key| (x - 10).pow(2) + (z + 3).pow(2);
        assert!(columns.windows(2).all(|w| d(w[0]) <= d(w[1])));
    }

    #[test]
    fn columns_follow_floor_division() {
        assert_eq!(column_of(Vec3::new(0.5, 0.0, 15.9)), IVec2::new(0, 0));
        assert_eq!(column_of(Vec3::new(-0.1, 99.0, 16.0)), IVec2::new(-1, 1));
    }
}
