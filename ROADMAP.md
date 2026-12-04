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
- [ ] Dirty-chunk invalidation on neighbour chunk load/unload.
- [x] DDA block raycast, placement and removal.
- [x] Player collision, gravity, jumping and walking mode.
- [ ] Background generation and meshing with bounded worker scheduling.

## Stage 3: world generation and streaming

- [ ] Smooth deterministic multi-octave terrain noise and biomes.
- [ ] Caves, structures, vegetation and water systems.
- [ ] Camera-centred chunk streaming with memory and CPU budgets.
- [ ] LOD and distance-aware update scheduling.

## Stage 4: gameplay and platforms

- [ ] Shared PC controls with sensitivity and key rebinding.
- [x] Basic Android touch controls (virtual stick + look drag).
- [ ] Mobile graphics/memory profiles.
- [ ] Inventory, crafting, survival systems and persistence.
- [ ] Performance profiling and release builds for Windows and Android.
