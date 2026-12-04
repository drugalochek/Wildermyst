//! Loading and saving the world.
//!
//! The save file (format in `voxel_engine::save`) holds the world seed, the
//! time of day, the player's position and every block the player changed.
//! It is read once at start-up, before terrain streaming begins, and
//! written:
//! - every [`AUTOSAVE_INTERVAL_SECS`] seconds,
//! - when `F5` is pressed,
//! - when the app goes to the background (Android) and when it exits.
//!
//! Files are written to a temporary file first and then renamed over the
//! old save, so a crash while saving never leaves a half-written save.
//! A save that cannot be read is moved aside (`*.bad`) and a new world
//! starts instead of overwriting it.
//!
//! Location: `WILDERMYST_SAVE_DIR` if set, otherwise the app's internal
//! storage on Android, `%APPDATA%\Wildermyst` on Windows,
//! `~/Library/Application Support/Wildermyst` on macOS and
//! `$XDG_DATA_HOME/wildermyst` (`~/.local/share/wildermyst`) elsewhere.

use std::io;
use std::path::{Path, PathBuf};

use bevy::app::AppExit;
use bevy::prelude::*;
use bevy::window::AppLifecycle;
use voxel_engine::{PlayerSave, WorldSave};

use crate::blocks::Blocks;
use crate::environment::WorldClock;
use crate::player::{FirstPersonController, MovementMode, SpawnPoint};
use crate::world::{VoxelWorld, WorldSeed, world_dimensions};

/// File name of the (single) world save.
pub const SAVE_FILE_NAME: &str = "world.wmsave";
/// Seconds between automatic saves.
pub const AUTOSAVE_INTERVAL_SECS: f32 = 60.0;
/// Environment variable overriding the save directory.
pub const SAVE_DIR_ENV: &str = "WILDERMYST_SAVE_DIR";

/// Where the world is saved and when it was saved last.
#[derive(Resource, Debug)]
pub struct SaveSlot {
    /// `None` if no writable location is known: the game runs without saves.
    pub path: Option<PathBuf>,
    /// Seconds since the last save.
    since_save: f32,
}

impl SaveSlot {
    pub fn new(path: Option<PathBuf>) -> Self {
        SaveSlot { path, since_save: 0.0 }
    }
}

impl Default for SaveSlot {
    fn default() -> Self {
        SaveSlot::new(default_save_dir().map(|dir| dir.join(SAVE_FILE_NAME)))
    }
}

pub struct SavePlugin;

impl Plugin for SavePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SaveSlot>()
            .add_systems(PreStartup, load_world.before(crate::world::init_terrain_streaming))
            .add_systems(Update, autosave)
            .add_systems(Last, save_on_suspend_or_exit.after(bevy::window::ExitSystems));
    }
}

/// Save directory for this platform (see the module docs).
pub fn default_save_dir() -> Option<PathBuf> {
    match std::env::var_os(SAVE_DIR_ENV) {
        Some(dir) if !dir.is_empty() => Some(PathBuf::from(dir)),
        _ => platform_save_dir(),
    }
}

#[cfg(target_os = "android")]
fn platform_save_dir() -> Option<PathBuf> {
    bevy::android::ANDROID_APP.get().and_then(|app| app.internal_data_path())
}

#[cfg(not(target_os = "android"))]
fn platform_save_dir() -> Option<PathBuf> {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    if cfg!(target_os = "windows") {
        var("APPDATA").map(|dir| dir.join("Wildermyst"))
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|home| home.join("Library/Application Support/Wildermyst"))
    } else {
        var("XDG_DATA_HOME")
            .or_else(|| var("HOME").map(|home| home.join(".local/share")))
            .map(|dir| dir.join("wildermyst"))
    }
}

/// Writes `bytes` to `path` through a temporary file, creating the
/// directory if needed.
pub fn write_atomically(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(".tmp");
    let temporary = PathBuf::from(temporary);
    std::fs::write(&temporary, bytes)?;
    std::fs::rename(&temporary, path)
}

/// Moves an unreadable save out of the way so it is not overwritten.
fn set_aside(path: &Path) -> PathBuf {
    let mut aside = path.as_os_str().to_owned();
    aside.push(".bad");
    let aside = PathBuf::from(aside);
    if let Err(error) = std::fs::rename(path, &aside) {
        warn!("could not move {} aside: {error}", path.display());
    }
    aside
}

/// Player state worth saving.
pub fn player_save(eye: Vec3, controller: &FirstPersonController, mode: MovementMode) -> PlayerSave {
    PlayerSave {
        eye: eye.to_array(),
        yaw: controller.yaw,
        pitch: controller.pitch,
        flying: mode == MovementMode::Flying,
    }
}

/// Reads the save (if any) and sets up the world, clock and player from it.
fn load_world(
    slot: Res<SaveSlot>,
    blocks: Res<Blocks>,
    mut seed: ResMut<WorldSeed>,
    mut world: ResMut<VoxelWorld>,
    mut clock: ResMut<WorldClock>,
    mut spawn: ResMut<SpawnPoint>,
    mut mode: ResMut<MovementMode>,
) {
    let Some(path) = slot.path.as_deref() else {
        warn!("no save location on this platform: the world will not be saved");
        return;
    };
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            info!("new world (will be saved to {})", path.display());
            return;
        }
        Err(error) => {
            error!("could not read {}: {error}; starting a new world", path.display());
            set_aside(path);
            return;
        }
    };
    let loaded = match WorldSave::decode(&bytes, &blocks.0, world_dimensions()) {
        Ok(loaded) => loaded,
        Err(error) => {
            let aside = set_aside(path);
            error!("{}: {error}; kept as {} and starting a new world", path.display(), aside.display());
            return;
        }
    };
    let save = loaded.save;
    if loaded.skipped_edits > 0 {
        warn!("{} saved blocks no longer exist and were skipped", loaded.skipped_edits);
    }
    info!("loaded {} ({} edited blocks)", path.display(), save.edits.len());
    seed.0 = save.seed;
    clock.time_of_day = save.time_of_day.rem_euclid(1.0);
    world.set_edits(save.edits);
    if let Some(player) = save.player {
        let eye = Vec3::from_array(player.eye);
        if eye.is_finite() && player.yaw.is_finite() && player.pitch.is_finite() {
            *spawn = SpawnPoint { eye, yaw: player.yaw, pitch: player.pitch, restored: true, placed: false };
            *mode = if player.flying { MovementMode::Flying } else { MovementMode::Walking };
        }
    }
}

/// Everything [`write_save`] needs, as one system parameter.
#[derive(bevy::ecs::system::SystemParam)]
struct SaveSources<'w, 's> {
    blocks: Res<'w, Blocks>,
    seed: Res<'w, WorldSeed>,
    voxels: Res<'w, VoxelWorld>,
    clock: Res<'w, WorldClock>,
    spawn: Res<'w, SpawnPoint>,
    mode: Res<'w, MovementMode>,
    player: Query<'w, 's, (&'static Transform, &'static FirstPersonController)>,
}

impl SaveSources<'_, '_> {
    fn snapshot(&self) -> WorldSave {
        // Until the player has been put into the world their position is
        // only a placeholder high above the spawn column.
        let player = self
            .player
            .single()
            .ok()
            .filter(|_| self.spawn.placed)
            .map(|(transform, controller)| player_save(transform.translation, controller, *self.mode));
        WorldSave {
            seed: self.seed.0,
            time_of_day: self.clock.time_of_day,
            player,
            edits: self.voxels.edits().clone(),
        }
    }
}

fn write_save(slot: &mut SaveSlot, sources: &SaveSources<'_, '_>, reason: &str) {
    slot.since_save = 0.0;
    let Some(path) = slot.path.as_deref() else {
        return;
    };
    let bytes = sources.snapshot().encode(&sources.blocks.0);
    match write_atomically(path, &bytes) {
        Ok(()) => info!("saved ({reason}, {} bytes)", bytes.len()),
        Err(error) => error!("could not save to {}: {error}", path.display()),
    }
}

fn autosave(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mut slot: ResMut<SaveSlot>,
    sources: SaveSources,
) {
    slot.since_save += time.delta_secs();
    if keys.just_pressed(KeyCode::F5) {
        write_save(&mut slot, &sources, "F5");
    } else if slot.since_save >= AUTOSAVE_INTERVAL_SECS {
        write_save(&mut slot, &sources, "autosave");
    }
}

/// Android may kill a backgrounded app without warning, so save while it
/// is still running; desktop saves when the window closes.
fn save_on_suspend_or_exit(
    mut lifecycle: MessageReader<AppLifecycle>,
    mut exit: MessageReader<AppExit>,
    mut slot: ResMut<SaveSlot>,
    sources: SaveSources,
) {
    let suspending = lifecycle.read().filter(|event| **event == AppLifecycle::WillSuspend).count() > 0;
    let exiting = exit.read().count() > 0;
    if suspending {
        write_save(&mut slot, &sources, "suspend");
    } else if exiting {
        write_save(&mut slot, &sources, "exit");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_write_replaces_the_old_file() {
        let dir = std::env::temp_dir().join(format!("wildermyst-save-test-{}", std::process::id()));
        let path = dir.join("nested").join(SAVE_FILE_NAME);
        write_atomically(&path, b"first").unwrap();
        write_atomically(&path, b"second").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"second");
        let leftovers: Vec<_> = std::fs::read_dir(path.parent().unwrap()).unwrap().collect();
        assert_eq!(leftovers.len(), 1, "no temporary file is left behind");

        let aside = set_aside(&path);
        assert!(!path.exists());
        assert_eq!(std::fs::read(&aside).unwrap(), b"second");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn player_state_round_trips_through_the_save() {
        let controller = FirstPersonController { yaw: 1.25, pitch: -0.5 };
        let save = player_save(Vec3::new(1.5, 70.62, -3.5), &controller, MovementMode::Flying);
        assert_eq!(save.eye, [1.5, 70.62, -3.5]);
        assert_eq!((save.yaw, save.pitch, save.flying), (1.25, -0.5, true));
        assert!(!player_save(Vec3::ZERO, &controller, MovementMode::Walking).flying);
    }
}
