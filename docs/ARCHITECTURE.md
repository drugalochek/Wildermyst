# Wildermyst architecture

## Workspace

- `crates/game` (`wildermyst`): Bevy application, presentation, player controls, and platform-specific startup.
- `crates/voxel_engine`: engine-independent voxel data, deterministic terrain generation, chunk storage, and (next) mesh generation.

The gameplay and world simulation must remain shared between desktop and Android. Platform-specific input and presentation are adapters around the same game systems; do not fork world rules by platform.

## Foundation milestone

- Rust workspace and Bevy application.
- First-person test camera and keyboard prototype.
- Engine-independent block palette and unit tests.

## Voxel data milestone

- Chunks use configurable dimensions, defaulting to 32×32×32.
- Blocks are stored densely in a single array, not as individual ECS entities.
- Air is explicit and non-solid.
- Chunk coordinates are distinct from voxel/world coordinates.
- Terrain generation uses a world seed and integer coordinate hashing. Equal seeds and coordinates produce equal chunks across supported platforms.
- Current terrain is a simple deterministic height map. Noise-based biomes, caves, structures, and streaming are later milestones.

## Constraints

- Terrain remains cubic and block-based; Marching Cubes is not a replacement.
- Chunk meshing, streaming, LOD, and generation stay outside the game entry point.
- Chunk size remains configurable.
- Avoid floating-point operations in deterministic world-generation decisions.
- Do not claim a build or runtime check passed until it has actually run in a suitable Rust/graphics environment.

## Next milestones

1. Exposed-face chunk meshing with tests.
2. Greedy Meshing and mesh upload integration in Bevy.
3. Chunk streaming and bounded worker scheduling.
4. Desktop and Android input adapters, graphics profiles, and packaging.
