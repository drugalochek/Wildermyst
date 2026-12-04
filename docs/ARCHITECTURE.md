# Wildermyst architecture

## Workspace responsibilities

- `crates/world_core`: the single source of truth for block ids and definitions,
  shapes, face rules, world/chunk/local coordinates, chunk dimensions and stable hashing.
- `crates/voxel_engine`: compact `BlockId` chunk storage, loaded-chunk lookup,
  neighbour-aware block meshing, mesh buffers, atlas UVs and procedural prototype textures.
- `crates/game`: Bevy application, input/presentation plugins and the adapter that
  uploads engine-independent mesh and image data to Bevy assets.

The voxel engine must not define a second block identity, coordinate system or
chunk-dimension type. The world model remains independent of Bevy and shared by
desktop and Android.

## Current foundation

- Rust workspace, Bevy 0.20.1 and shared desktop/Android application entry point.
- `BlockRegistry` owns definitions; chunks store only compact `BlockId` values.
- `ChunkDimensions` is a validated power-of-two cube (8–64, default 32³).
- World-to-chunk conversion uses signed coordinates and works across zero.
- Chunk storage uses the canonical X-fastest, then Z, then Y indexing from
  `world_core`.
- The block mesher supports full blocks and half-height slabs, per-face texture
  slots, UV cropping and neighbour-aware face visibility.
- Chunk meshing samples loaded neighbouring chunks, so shared boundary faces
  are removed. Missing chunks are treated as unknown/empty and their boundary
  faces are emitted until neighbours load.
- The game keeps the world in a `VoxelWorld` resource with one mesh entity
  per chunk. Block edits mark the edited chunk and, on chunk boundaries, the
  neighbouring chunks dirty; dirty chunks are re-meshed once per frame.
- `world_core` provides the shared spatial queries: DDA voxel raycasting
  (shape-aware, so slabs are targeted by their real box) and per-axis AABB
  movement against block collision boxes (walking player, later mobs).

## Platform constraints

Desktop and Android use the same world and gameplay code. Platform adapters
must not fork simulation rules. Android remains a real build target, but APK
packaging alone does not mean touch controls, mobile graphics tuning or memory
budgets are complete.

## Next milestones

1. Greedy merging of compatible full-block faces while preserving material and UV correctness.
2. Dirty-chunk invalidation when a neighbouring chunk loads or unloads.
3. Deterministic smooth terrain noise and biome-aware world generation.
4. Background chunk generation/meshing with bounded worker scheduling.
5. Chunk streaming, LOD and memory budgets.
6. Android touch polish: jump button, walking mode, block picker.
7. Replace prototype atlas with texture arrays or another repeat-safe material pipeline.
