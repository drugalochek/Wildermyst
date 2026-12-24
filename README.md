# Wildermyst

Fantasy voxel-survival sandbox in Rust + Bevy. The project is split into an
engine-independent world model, voxel meshing/texture pipeline, and Bevy game.

## Workspace

- `crates/world_core`: block definitions, registry, faces, coordinates and deterministic hashing.
- `crates/voxel_engine`: mesh buffers, shape-aware face culling, atlas UVs and procedural pixel textures.
- `crates/character`: Blockbench character models, animations and appearance.
- `crates/game`: Bevy rendering bridge, per-chunk world rendering, block
  interaction, first-person and touch controls, test scene.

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

Desktop:

- Left mouse button: capture mouse (Escape releases it).
- Mouse: look around.
- WASD: move; Left Ctrl: sprint.
- Space: jump (walking) / swim up (in water) / fly up (flying); Left Shift:
  fly down.
- F: switch between walking (gravity and collision) and flying (no collision).
- Left click: break the outlined block; right click: place a block.
- 1–9, 0: choose the block to place (granite, loam, grassy loam, granite
  slab, oak log, oak leaves, sand, sandstone, glow crystal, poppy).
- V: switch between first-person and third-person view (shows the animated
  character: idle, walk, run, crouch, jump, tool swing).
- Left Shift while walking: crouch (slower).
- F5: save now (the game also saves every minute and on exit).
- T (hold): speed time up 60× to see sunsets and nights.

Phones and tablets (Android):

- Left half of the screen: virtual stick. Put a finger down anywhere on the
  left half and drag to move. Android starts in flying mode: forward follows
  the camera direction, so look up or down while moving forward to fly.
- Right half of the screen: drag to look around, tap to place a block, hold a
  still finger to break the outlined block.

The Android build runs full screen with MSAA and shadow maps disabled, which
avoids known crashes on some mobile GPUs. Falling below the world respawns
the player.

## Characters

The player body is a humanoid Blockbench model, `assets/models/player.bbmodel`
(12 boxes, a 13-bone skeleton and 10 animations). It is loaded by the
`character` crate (mesh and cube elements, embedded PNG texture, rotation
keyframes with linear / smooth / step interpolation) and embedded into the
game, so desktop and Android use the same file. To change the body or the
animations, edit the file in Blockbench ("Generic model" format) and keep the
bone and animation names (`Head`, `Arm_R_Forearm`, `Idle`, `Walk`, ...).

Appearance groundwork: races (human, elf, dwarf) change body proportions,
the skin tone tints the head and forearms, the eye colour replaces the
near-black eye pixels of the texture. A character creation screen is not
there yet; the default is a human with medium skin and brown eyes.

## World

The world is generated from a fixed seed. Continent, mountain and river noise
shape the land; temperature, humidity and a "magic" field pick the biome: oceans and frozen seas,
sandy beaches, plains with flowers, oak and birch forests, swamps, spruce
taiga, tundra, deserts with cacti, rocky mountains and snowy peaks, plus the
fantasy enchanted grove (glowing mystwood) and mushroom glade (giant
mushrooms, glowcaps). Rivers cut through the land, caves and ore veins (coal,
iron, gold, glowing crystal) run underground, and floating sky islands hover
above the hills. Water and ice are translucent; you can swim. Terrain
columns are generated and meshed in the background around the player (view
radius 8 chunks on desktop, 5 on Android) and faded into the sky with
distance fog. Block faces get per-vertex ambient occlusion.

A full day lasts 20 minutes: the sun rises in the east and sets in the west,
the sky, fog and ambient light change colour with it, and at night a dim
blue moonlight remains (glowing blocks stand out).

## Saves

The world is saved automatically every minute, with F5, when the window is
closed and when the Android app goes to the background. Only what the player
changed is stored (the terrain is regenerated from the seed), together with
the time of day and the player's position, view and walking/flying mode.
Edits survive walking away: unloaded chunks get them back when they are
generated again.

| Platform | Save file |
| --- | --- |
| Windows | `%APPDATA%\Wildermyst\world.wmsave` |
| Linux | `$XDG_DATA_HOME/wildermyst/world.wmsave` (`~/.local/share/...`) |
| macOS | `~/Library/Application Support/Wildermyst/world.wmsave` |
| Android | app-internal storage (removed with the app or "Clear data") |

Set `WILDERMYST_SAVE_DIR` to use another folder. Delete the file to start a
new world. A save that cannot be read is renamed to `world.wmsave.bad` and a
new world starts, so it is never overwritten.
