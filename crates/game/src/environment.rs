//! Sky, sun, ambient light and distance fog.
//!
//! Fog fades terrain into the sky colour just before the edge of the
//! streamed area, which hides chunk loading at the horizon and gives the
//! scene depth. The sun direction tints the fog warm when looking towards it.

use bevy::prelude::*;

use crate::world::WORLD_CHUNK_EDGE;

pub struct EnvironmentPlugin;

impl Plugin for EnvironmentPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ClearColor(sky_color()))
            .insert_resource(GlobalAmbientLight {
                color: Color::srgb(0.72, 0.8, 1.0),
                brightness: 450.0,
                ..default()
            })
            .add_systems(Startup, spawn_sun);
    }
}

/// Horizon sky colour; fog uses the same colour so the terrain melts into it.
pub fn sky_color() -> Color {
    Color::srgb(0.63, 0.79, 0.95)
}

/// Linear fog ending a little before the streamed area does.
pub fn distance_fog(view_radius_chunks: i32) -> DistanceFog {
    let far = (view_radius_chunks.max(1) as u32 * WORLD_CHUNK_EDGE) as f32;
    let (start, end) = fog_range(far);
    DistanceFog {
        color: sky_color(),
        directional_light_color: Color::srgba(1.0, 0.88, 0.66, 0.55),
        directional_light_exponent: 18.0,
        falloff: FogFalloff::Linear { start, end },
    }
}

/// Fog start/end for a view distance of `far` blocks.
pub fn fog_range(far: f32) -> (f32, f32) {
    (far * 0.4, (far - 12.0).max(far * 0.6))
}

fn spawn_sun(mut commands: Commands) {
    commands.spawn((
        Name::new("Sun"),
        DirectionalLight {
            color: Color::srgb(1.0, 0.95, 0.86),
            illuminance: light_consts::lux::FULL_DAYLIGHT,
            // Shadow maps crash some Android devices (bevyengine/bevy#8214).
            shadow_maps_enabled: cfg!(not(target_os = "android")),
            ..default()
        },
        // Mid-morning sun from the south-east: long, readable shadows.
        Transform::from_xyz(4.0, 7.0, 6.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fog_ends_inside_the_streamed_area() {
        for radius in 2..12 {
            let far = (radius as u32 * WORLD_CHUNK_EDGE) as f32;
            let (start, end) = fog_range(far);
            assert!(0.0 < start && start < end && end < far, "radius {radius}: {start}..{end} of {far}");
        }
    }
}
