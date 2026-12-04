# Wildermyst

A single-player fantasy voxel-survival sandbox built with Rust and Bevy.

Wildermyst focuses on a detailed, fully cubic world, deterministic procedural
generation, environmental systems, exploration, crafting, and gradually
discoverable magic. The terrain is voxel-based; smooth terrain techniques are
not a replacement for the block world.

## Current status

**Foundation prototype in progress.** The first milestone establishes the Rust
workspace, Bevy application, a first-person test camera, basic keyboard
movement, and the first voxel block.

## Requirements

- Rust stable (see `rust-toolchain.toml`)
- A working graphics driver and the platform dependencies required by Bevy

## Run

```sh
cargo run -p wildermyst
```

## Test and check

```sh
cargo fmt --all -- --check
cargo test --workspace
cargo check --workspace
```

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for the initial architecture
and milestone boundaries.
