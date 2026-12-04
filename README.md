# Wildermyst

Fantasy voxel survival sandbox in Rust + Bevy. Detailed cubic voxel art,
procedural world, primitive crafting, gradually discovered magic.

Current state: **Stage 1 — Foundation** (see `docs/ROADMAP.md`).

## Requirements

- Rust **1.97.1+** (`rustup toolchain install 1.97.1`), Bevy 0.20.1 requires it.
- Linux: X11 (or XWayland) and Vulkan drivers. For `--features full` also
  `libasound2-dev libudev-dev` (Debian/Ubuntu) or `alsa-lib-devel systemd-devel` (Fedora).
- Windows / macOS: no extra packages.

## Run

```sh
cargo run --release            # lean feature set
cargo run --features dev       # faster rebuilds (dynamic linking) while developing
cargo run --features full      # Bevy 3D/UI/audio bundles + Wayland
cargo test --workspace         # unit tests
```

## Controls

| Input | Action |
|---|---|
| Left mouse button | capture mouse |
| Esc | release mouse |
| Mouse | look around |
| W A S D | move |
| Space / Left Shift | up / down (fly mode until collisions arrive) |
| Left Ctrl | move faster |

## Layout

```
crates/world_core     engine-agnostic world data model (no Bevy)
crates/voxel_engine   meshing, atlas, procedural textures (no Bevy)
crates/game           Bevy application (`wildermyst` binary)
docs/                 architecture and roadmap
```
