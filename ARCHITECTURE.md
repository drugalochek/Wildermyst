# Wildermyst — Architecture

Status: Stage 1 (Foundation). Engine: **Bevy 0.20.1**, Rust **1.97.1**, edition 2024.

## Principles

- The world is strictly cubic: every block shape is an axis-aligned part of a unit cell
  (full block, slab; stairs and decorative slopes follow as new `BlockShape` variants).
- Blocks are data (`BlockId` in arrays), never ECS entities. Same for grass blades later.
- Engine-agnostic core: world data and voxel algorithms do not depend on Bevy, so they
  run in background tasks and are covered by plain unit tests.
- Determinism: all pseudo-randomness goes through `world_core::hash` (SplitMix64-based,
  platform-independent), a prerequisite for "same seed → same world".
- Crates are split only when an interface is stable (start with few large crates).

## Crates

| Crate | Depends on | Responsibility |
|---|---|---|
| `world_core` | — | `BlockId`/`BlockKey`, `BlockShape`, `RenderLayer`, `BlockDefinition`, `BlockRegistry`, `BlockFace`/`FaceMask`, `BlockPos`/`ChunkPos`/`LocalBlockPos`, `ChunkDimensions` (configurable, default 32³), deterministic hashing |
| `voxel_engine` | `world_core` | `MeshData`, block mesher with neighbour-aware face culling and slab UV cropping, `AtlasLayout`, procedural prototype textures |
| `wildermyst` (`crates/game`) | Bevy + both | Bevy plugins: `BlocksPlugin`, `PlayerPlugin`, `ShowcasePlugin`; `render_bridge` converts `MeshData`/`RgbaImage` to Bevy `Mesh`/`Image` |

Planned crates (created when needed): `world_generation`, `geography`, `hydrology`,
`geology`, `vegetation`, `ecosystem`, `fantasy`, `gameplay`, `persistence`.

## Key decisions

- **Runtime ids vs. stable keys.** `BlockId(u16)` is assigned by registration order and is
  not stable across versions; saves will store a per-chunk palette of `BlockKey`s.
- **Chunk indexing.** X fastest, then Z, then Y (horizontal layers contiguous).
  Power-of-two edge (8–64) → world↔chunk conversion via shift/mask, correct for negatives.
- **Face culling rule.** A face is hidden only if it lies on the cell boundary *and* the
  neighbour is `Opaque` and fully covers the opposite side (a slab never hides a full side).
- **Textures.** Prototype uses one atlas + nearest sampling + one shared `StandardMaterial`
  (batched draw calls). To be replaced by a texture array (no bleeding, proper mipmaps).
- **Bevy features.** Lean explicit feature list in the workspace; `--features full` enables
  Bevy's 3D/UI/audio bundles and Wayland.
- **Coordinates.** Bevy convention: right-handed, +Y up, camera looks along −Z.

## Stage-1 temporary parts

- `showcase.rs` — small hard-coded block map meshed into one mesh. Replaced by the Chunk System.
- `PlayerPlugin` — free-flying camera (no collisions until stage 2).
- Hard-coded prototype block list — moves to `data/blocks/` definitions.
