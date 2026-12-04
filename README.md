# Wildermyst

A single-player fantasy voxel-survival sandbox built with Rust and Bevy.

The project targets desktop and Android from one shared gameplay and voxel-engine codebase. Platform-specific controls and graphics profiles will be adapters, not separate game implementations.

## Current status

**Voxel foundation in progress.** The workspace contains a Bevy prototype and an engine-independent voxel crate with block storage and deterministic height-map chunk generation.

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

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for architecture and milestone boundaries.
