//! Bevy application layer for Wildermyst.

pub mod blocks;
pub mod player;
pub mod render_bridge;
pub mod showcase;

use bevy::prelude::*;

pub const GAME_TITLE: &str = "Wildermyst";

pub struct WildermystPlugin;

impl Plugin for WildermystPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            blocks::BlocksPlugin,
            player::PlayerPlugin,
            showcase::ShowcasePlugin,
        ));
    }
}
