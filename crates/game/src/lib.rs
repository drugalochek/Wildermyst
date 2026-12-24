//! Bevy application layer for Wildermyst.

pub mod blocks;
pub mod character;
pub mod environment;
pub mod interaction;
pub mod player;
pub mod render_bridge;
pub mod save;
pub mod touch;
pub mod world;

use bevy::prelude::*;

pub const GAME_TITLE: &str = "Wildermyst";

pub struct WildermystPlugin;

impl Plugin for WildermystPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            blocks::BlocksPlugin,
            world::VoxelWorldPlugin,
            player::PlayerPlugin,
            interaction::InteractionPlugin,
            touch::TouchControlsPlugin,
            environment::EnvironmentPlugin,
            save::SavePlugin,
            character::CharacterPlugin,
        ));
    }
}

/// Shared entry point for desktop and Android.
///
/// Bevy's `bevy_main` macro supplies the platform-specific Android activity
/// glue while keeping the game initialization in one place.
#[bevy_main]
pub fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: GAME_TITLE.to_owned(),
                resolution: (1280, 720).into(),
                // Phones always run the game full screen.
                #[cfg(target_os = "android")]
                mode: bevy::window::WindowMode::BorderlessFullscreen(bevy::window::MonitorSelection::Primary),
                ..default()
            }),
            ..default()
        }))
        .add_plugins(WildermystPlugin)
        .run();
}
