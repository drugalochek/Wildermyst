# Wildermyst roadmap

## Stage 1: foundation

- [x] Rust workspace with `world_core`, `voxel_engine` and Bevy game crate.
- [x] Single block registry with stable keys, runtime ids, full blocks and slabs.
- [x] Shared world, chunk and local coordinate types; validated chunk dimensions.
- [x] Shape-aware block mesher, per-face textures, atlas UVs and prototype textures.
- [x] Shared desktop/Android application entry point.
- [x] Windows executable and Android ARM64 APK build pipelines.
- [ ] Verify desktop executable launch and Android runtime input/rendering on devices.

## Stage 2: chunk foundation

- [x] Dense chunk storage using `world_core::BlockId` and `ChunkDimensions`.
- [x] Chunk map with consistent dimensions and signed world-coordinate lookup.
- [x] Chunk meshing with neighbour sampling across loaded chunk boundaries.
- [ ] Greedy merging of compatible full-block faces with repeat-safe UVs.
- [x] Dirty-chunk invalidation after block edits (incl. boundary neighbours).
- [x] Dirty-chunk invalidation on neighbour chunk load/unload (26 neighbours, for AO).
- [x] DDA block raycast, placement and removal.
- [x] Player collision, gravity, jumping and walking mode.
- [x] Background generation and meshing with bounded worker scheduling (nearest first).
- [x] Per-vertex ambient occlusion with anisotropy-safe quad splitting.

## Stage 3: world generation and streaming

- [x] Smooth deterministic multi-octave terrain noise (hills, plains, rocky slopes).
- [x] Climate-driven biomes (oceans, beaches, plains, forests, swamps, taiga,
  tundra, desert, mountains, snowy peaks, enchanted grove, mushroom glade).
- [x] Trees that cross chunk borders deterministically.
- [x] Caves (3D noise tunnels and caverns), ore veins, deep stone layer.
- [x] Grass, ferns, flowers, mushrooms and glowcaps; birch, spruce, mystwood,
  giant mushrooms and cacti.
- [x] Sea-level oceans, river valleys, swamps, ice; swimming.
- [x] Floating sky islands.
- [ ] Structures (ruins, villages) and flowing water.
- [x] Camera-centred chunk column streaming with job limits and unload hysteresis.
- [x] Persistence of edited chunks across unload (edit log re-applied to
  regenerated chunks).
- [ ] LOD and distance-aware update scheduling.

## Visual stage (shader-pack look)

- [x] Distance fog matched to the sky, warm sun tint.
- [x] Cutout plants and leaves, translucent water and ice, glowing blocks.
- [ ] Higher-resolution hand-crafted textures with normal maps.
- [x] Day/night cycle: moving sun and moon light, sky, fog and ambient colours.
- [ ] Bloom, sky gradient/atmosphere, stars, water reflections, SSAO (desktop profile).
- [ ] Mobile graphics profile that keeps the cheap subset.

## Stage 4: gameplay and platforms

- [ ] Shared PC controls with sensitivity and key rebinding.
- [x] Basic Android touch controls (virtual stick + look drag).
- [ ] Mobile graphics/memory profiles.
- [x] World saves: versioned binary format with a block-key palette,
  autosave, save on exit / Android suspend, safe atomic writes.
- [x] Humanoid player model from Blockbench with skeletal animations
  (idle, walk, run, crouch, jump, tool swing) and third-person view.
- [x] Appearance data: races (proportions), skin tone, eye colour.
- [ ] Character creation screen; appearance in saves; race-specific meshes.
- [ ] Remaining clips in gameplay: melee attack, hit reaction, death.
- [ ] View toggle and crouch on touch screens.
- [ ] Crosshair / HUD, hotbar display.
- [ ] Inventory, crafting, survival systems; inventory in saves.
- [ ] Performance profiling and release builds for Windows and Android.
