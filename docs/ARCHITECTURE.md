# Initial architecture

## Workspace

- `crates/game` (`wildermyst`): Bevy application, window, scene setup, and player-facing systems.
- `crates/voxel_engine`: engine-independent voxel domain types. Chunk storage, block registry, and meshing belong here as they are implemented.

This intentionally starts with two crates. The remaining systems from the project specification are introduced when their interfaces become concrete, rather than creating empty crates in advance.

## Foundation milestone

The current prototype is intended to provide:

- A Bevy application window.
- A first-person camera.
- Keyboard movement (WASD) and camera rotation (arrow keys).
- A visible cubic test block.
- A minimal block-kind model with unit tests.

## Constraints

- The world remains block-based and cubic. Marching Cubes is not the terrain representation.
- Blocks are data, not individual ECS entities in the eventual chunk renderer.
- Chunk size starts at 32×32×32 but must remain configurable.
- Chunk meshing, streaming, and generation must be isolated from the game entry point.
- Seeded world generation must be deterministic.
- Do not claim a build or runtime check passed until it has actually run in a suitable Rust/graphics environment.

## Next milestone

After the foundation builds and runs, implement the first chunk data model and its tests, then add block registry and chunk mesh generation. Greedy Meshing follows once the basic face visibility rules are covered by tests.
