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
cargo run -p wildermyst --bin wildermyst-desktop --release
cargo test --workspace
cargo fmt --all -- --check
cargo clippy --workspace --all-targets
```

## Desktop and Android builds

The **Desktop and Android builds** GitHub Actions workflow builds:

- Windows x86-64: `Wildermyst.exe`.
- Android ARM64: installable debug `.apk`.

Both are uploaded as workflow artifacts on pushes to `main`. Pushing a
version tag such as `v0.1.0` also attaches both files to a GitHub Release.
The Android project uses the Gradle template matching Bevy 0.20.1.

## Prototype controls

- Left mouse button: capture mouse.
- Escape: release mouse.
- Mouse: look around.
- WASD: move.
- Space / Left Shift: fly up / down.
- Left Ctrl: sprint.

On phones and tablets (Android):

- Left half of the screen: virtual stick. Put a finger down anywhere on the
  left half and drag to move; forward follows the camera direction, so look
  up or down while moving forward to fly up or down.
- Right half of the screen: drag to look around.

The Android build runs full screen with MSAA and shadow maps disabled, which
avoids known crashes on some mobile GPUs.

The current controller is intentionally free-flying; voxel collision, chunk
streaming and editing are later engine stages.
