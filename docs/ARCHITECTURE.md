# Wildermyst architecture

## Workspace responsibilities

- `crates/world_core`: the single source of truth for block ids and definitions,
  shapes, face rules, world/chunk/local coordinates, chunk dimensions, stable hashing
  and deterministic coherent noise.
- `crates/voxel_engine`: compact `BlockId` chunk storage, loaded-chunk lookup,
  neighbour-aware block meshing with ambient occlusion, mesh buffers, atlas UVs,
  procedural prototype textures, the seed-based terrain generator, the save
  file format (`save`) and the renderer-independent day/night model (`sky`).
- `crates/character`: engine-independent humanoid characters: Blockbench
  `.bbmodel` loader (bones, meshes, embedded texture, animations), keyframe
  sampling with cross-fading `Animator`, appearance data (race, skin, eyes).
  Rigid skinning: every vertex belongs to one bone, the game renders one
  mesh per bone and animates bone transforms only.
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
- The block mesher supports full blocks, half-height slabs, crossed-quad
  plants and liquids (lowered two-sided surface), per-face texture slots, UV
  cropping and neighbour-aware face visibility (`cull_same` hides faces
  between two leaves or two water blocks).
- Every chunk is meshed into three render layers (`ChunkMesh`): opaque,
  cutout (alpha-tested leaves and plants) and translucent (blended water and
  ice). The game draws each layer with its own material; one colour atlas
  and one glow (emissive) atlas serve all blocks.
- Chunk meshing samples loaded neighbouring chunks, so shared boundary faces
  are removed. Missing chunks are treated as unknown/empty and their boundary
  faces are emitted until neighbours load.
- The game keeps the world in a `VoxelWorld` resource with up to three mesh
  entities per chunk (one per non-empty render layer). Block edits mark every loaded chunk touching the 3×3×3 cube
  around the block dirty; loading or unloading a chunk marks its 26 loaded
  neighbours dirty (boundary faces and AO depend on them).
- `TerrainGenerator` is a pure function of seed and chunk position: column
  generation runs on the async compute pool, at most a few jobs at once,
  nearest columns first. Trees are planned per world column, so chunks
  generated independently agree on trees crossing their borders.
- Terrain = shape (domain-warped continent noise, hills, ridged mountain
  ranges, river valleys) + climate (temperature cooling with altitude,
  humidity, a fantasy "magic" field) → biome → column (surface/filler
  blocks, water, floating island) → 3D cave noise and ore veins. Biomes:
  ocean, frozen ocean, beach, plains, forest, birch grove, swamp, taiga,
  tundra, desert, mountains, snowy peaks and the fantasy enchanted grove and
  mushroom glade; floating sky islands hover above the land.
- Meshing takes a `ChunkNeighborhood` snapshot (chunk plus one-block border
  from its 26 neighbours) and runs on the async compute pool, nearest dirty
  chunks first; the main thread only uploads finished meshes.
- Per-vertex ambient occlusion is stored as vertex colour; quads are split
  along the darker diagonal to avoid AO anisotropy.
- `world_core` provides the shared spatial queries: DDA voxel raycasting
  (shape-aware, so slabs are targeted by their real box) and per-axis AABB
  movement against block collision boxes (walking player, later mobs).
- Saves store only player edits (`WorldEdits`, per chunk) plus seed, time
  of day and player state. Blocks are written as `BlockKey`s through a
  palette, so runtime `BlockId`s may change between versions; the format
  has a magic, a version byte and strict bounds checks. `VoxelWorld`
  records every edit and re-applies it to regenerated chunks
  (`insert_generated_column`), so unloading never loses changes. The game's
  `save` module loads before terrain streaming starts and writes through a
  temporary file + rename.
- `sky::sky_at(time)` maps the time of day to sun/moon direction, light
  colour and illuminance, ambient light, sky and fog colours; the game's
  `environment` module only copies that into Bevy lights, clear colour and
  fog every frame.

## Platform constraints

Desktop and Android use the same world and gameplay code. Platform adapters
must not fork simulation rules. Android remains a real build target, but APK
packaging alone does not mean touch controls, mobile graphics tuning or memory
budgets are complete.

## Next milestones

1. Greedy merging of compatible full-block faces (AO-aware) with repeat-safe UVs.
2. Biomes, caves, water and cutout plants (grass, flowers).
3. LOD and memory budgets; crosshair/HUD and hotbar display.
4. Android touch polish: jump button, block picker, graphics profile.
5. Replace prototype atlas with texture arrays or another repeat-safe material pipeline.
