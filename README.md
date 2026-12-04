# Wildermyst

Fantasy voxel-survival sandbox in Rust + Bevy. The project is split into an
engine-independent world model, voxel meshing/texture pipeline, and Bevy game.

## Workspace

- `crates/world_core`: block definitions, registry, faces, coordinates and deterministic hashing.
- `crates/voxel_engine`: mesh buffers, shape-aware face culling, atlas UVs and procedural pixel textures.
- `crates/game`: Bevy rendering bridge, block showcase and first-person controls.

## Requirements

- Rust 1.97.1 or newer.
- Linux: X11/XWayland and Vulkan drivers. CI installs the required X11, Wayland,
  ALSA and udev development packages.

## Run and test

```sh
cargo run -p wildermyst --release
cargo test --workspace
cargo fmt --all -- --check
cargo clippy --workspace --all-targets
```

## Prototype controls

- Left mouse button: capture mouse.
- Escape: release mouse.
- Mouse: look around.
- WASD: move.
- Space / Left Shift: fly up / down.
- Left Ctrl: sprint.

The current controller is intentionally free-flying; voxel collision, chunk
streaming, editing and mobile touch controls are later engine stages.
