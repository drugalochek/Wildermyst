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
- The Bevy showcase exercises chunk storage and the chunk mesher.

## Player camera foundation

- One player root owns movement and yaw; the child camera owns pitch.
- Press `V` to switch between first-person eye position and third-person orbit.
- Both views share mouse look, movement direction, sprint and sensitivity.
- Third-person camera distance is stored in `PlayerView` and defaults to 4.25 blocks.
- The current player controller is still a free-flying prototype. Player collision,
  camera obstruction, touch UI, character scene loading and animation playback
  are separate follow-up work; this camera switch does not imply those systems exist.

## Platform constraints

Desktop and Android use the same world and gameplay code. Platform adapters
must not fork simulation rules. Android remains a real build target, but APK
packaging alone does not mean touch controls, mobile graphics tuning or memory
budgets are complete.

## Next milestones

1. Greedy merging of compatible full-block faces while preserving material and UV correctness.
2. Dirty-chunk invalidation when a block or neighbouring chunk changes.
3. Deterministic smooth terrain noise and biome-aware world generation.
4. Background chunk generation/meshing with bounded worker scheduling.
5. Chunk streaming, LOD and memory budgets.
6. Player collision, block interaction and Android touch controls.
7. Import the player GLB, bind its animation clips to movement/action states, and hide the head mesh in FPS.
8. Replace prototype atlas with texture arrays or another repeat-safe material pipeline.
