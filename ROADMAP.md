# Wildermyst — Roadmap

## Stage 1. Foundation — in progress

- [x] Rust workspace (`world_core`, `voxel_engine`, `game`), Bevy 0.20.1 dependency setup
- [x] Block model: ids, keys, shapes (full, slab), render layers, face textures, registry
- [x] Coordinates and configurable chunk dimensions (default 32³)
- [x] Block mesher with face culling, procedural prototype textures and atlas
- [x] Bevy app: window, first-person camera, mouse look, WASD fly controls, test blocks, sun
- [ ] Verified build and launch of the `wildermyst` binary on a desktop machine (see README)

## Stage 2. Voxel Engine — next

1. `Chunk` storage (palette + packed indices, uniform-chunk fast path) and `ChunkMap`.
2. Chunk mesher: per-chunk face culling with neighbour-chunk borders.
3. Greedy meshing for full opaque faces (benchmark vs. naive culling).
4. Dirty-chunk remeshing: an edit remeshes only its chunk and touched neighbours.
5. Block raycast (DDA): break / place blocks, slabs.
6. AABB collision + walking controller (gravity, jump), fly mode toggle.
7. Background meshing with `AsyncComputeTaskPool`.

Later stages follow the master specification (Surface Detail → World Generation →
Hydrology → Vegetation & Ecosystem → Gameplay → Fantasy → Advanced Gameplay → Alpha).
