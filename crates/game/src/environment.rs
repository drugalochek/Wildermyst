//! Day/night cycle: sky, sun/moon light, ambient light and distance fog.
//!
//! [`WorldClock`] advances the time of day; every frame the scene lighting
//! is set from `voxel_engine::sky_at`, which keeps the colour and
//! brightness model renderer-independent and testable. Holding `T` makes
//! time run [`FAST_FORWARD`] times faster (handy for looking at nights).
//!
//! Fog fades terrain into the sky colour just before the edge of the
//! streamed area, which hides chunk loading at the horizon and gives the
//! scene depth. The fog is tinted towards the sun or moon when looking
//! at it.

use bevy::prelude::*;
use voxel_engine::sky::{DEFAULT_DAY_LENGTH_SECS, NEW_WORLD_TIME};
use voxel_engine::{SkyState, advance_time, sky_at};

use crate::world::WORLD_CHUNK_EDGE;

/// Time-of-day speed-up while `T` is held.
pub const FAST_FORWARD: f32 = 60.0;

/// Time of day (`0.0..1.0`, 0 = midnight, 0.5 = noon) and day length.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct WorldClock {
    pub time_of_day: f32,
    /// Real seconds of one full day.
    pub day_length_secs: f32,
}

impl Default for WorldClock {
    fn default() -> Self {
        WorldClock { time_of_day: NEW_WORLD_TIME, day_length_secs: DEFAULT_DAY_LENGTH_SECS }
    }
}

/// Marks the single directional light (sun by day, moon by night).
#[derive(Component)]
pub struct SkyLight;

pub struct EnvironmentPlugin;

impl Plugin for EnvironmentPlugin {
    fn build(&self, app: &mut App) {
        let sky = sky_at(NEW_WORLD_TIME);
        app.init_resource::<WorldClock>()
            .insert_resource(ClearColor(srgb(sky.sky_color)))
            .insert_resource(GlobalAmbientLight {
                color: srgb(sky.ambient_color),
                brightness: sky.ambient_brightness,
                ..default()
            })
            .add_systems(Startup, spawn_sky_light)
            .add_systems(Update, (advance_clock, apply_sky).chain());
    }
}

fn srgb([r, g, b]: [f32; 3]) -> Color {
    Color::srgb(r, g, b)
}

/// Linear fog ending a little before the streamed area does. Its colours
/// are updated every frame by the day/night cycle.
pub fn distance_fog(view_radius_chunks: i32) -> DistanceFog {
    let far = (view_radius_chunks.max(1) as u32 * WORLD_CHUNK_EDGE) as f32;
    let (start, end) = fog_range(far);
    let sky = sky_at(NEW_WORLD_TIME);
    let [r, g, b, a] = sky.fog_glow;
    DistanceFog {
        color: srgb(sky.sky_color),
        directional_light_color: Color::srgba(r, g, b, a),
        directional_light_exponent: 18.0,
        falloff: FogFalloff::Linear { start, end },
    }
}

/// Fog start/end for a view distance of `far` blocks.
pub fn fog_range(far: f32) -> (f32, f32) {
    (far * 0.4, (far - 12.0).max(far * 0.6))
}

/// Rotation of a directional light shining from `towards_light` (a unit
/// vector pointing at the sun or moon).
pub fn light_rotation(towards_light: [f32; 3]) -> Quat {
    let shine = -Vec3::from_array(towards_light);
    // The sun path is tilted, so the light is never exactly vertical; the
    // fallback only guards against degenerate input.
    let up = if shine.cross(Vec3::Y).length_squared() > 1e-6 { Vec3::Y } else { Vec3::Z };
    Transform::IDENTITY.looking_to(shine, up).rotation
}

fn spawn_sky_light(mut commands: Commands, clock: Res<WorldClock>) {
    let sky = sky_at(clock.time_of_day);
    commands.spawn((
        Name::new("Sky Light"),
        SkyLight,
        DirectionalLight {
            color: srgb(sky.light_color),
            illuminance: sky.light_illuminance,
            // Shadow maps crash some Android devices (bevyengine/bevy#8214).
            shadow_maps_enabled: cfg!(not(target_os = "android")),
            ..default()
        },
        Transform::from_rotation(light_rotation(sky.light_direction)),
    ));
}

fn advance_clock(time: Res<Time>, keys: Res<ButtonInput<KeyCode>>, mut clock: ResMut<WorldClock>) {
    let speed = if keys.pressed(KeyCode::KeyT) { FAST_FORWARD } else { 1.0 };
    clock.time_of_day = advance_time(clock.time_of_day, time.delta_secs() * speed, clock.day_length_secs);
}

fn apply_sky(
    clock: Res<WorldClock>,
    mut clear: ResMut<ClearColor>,
    mut ambient: ResMut<GlobalAmbientLight>,
    mut lights: Query<(&mut DirectionalLight, &mut Transform), With<SkyLight>>,
    mut fogs: Query<&mut DistanceFog>,
) {
    let sky: SkyState = sky_at(clock.time_of_day);
    clear.0 = srgb(sky.sky_color);
    ambient.color = srgb(sky.ambient_color);
    ambient.brightness = sky.ambient_brightness;
    for (mut light, mut transform) in &mut lights {
        light.color = srgb(sky.light_color);
        light.illuminance = sky.light_illuminance;
        transform.rotation = light_rotation(sky.light_direction);
    }
    let [r, g, b, a] = sky.fog_glow;
    for mut fog in &mut fogs {
        fog.color = srgb(sky.sky_color);
        fog.directional_light_color = Color::srgba(r, g, b, a);
    }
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

    #[test]
    fn light_shines_away_from_the_sun() {
        for t in [0.3, 0.5, 0.7, 0.9, 0.0] {
            let sky = sky_at(t);
            let forward = light_rotation(sky.light_direction) * Vec3::NEG_Z;
            let towards = Vec3::from_array(sky.light_direction);
            assert!(forward.dot(-towards) > 0.999, "t = {t}");
        }
        // Degenerate input still gives a valid rotation.
        assert!(light_rotation([0.0, 1.0, 0.0]).is_finite());
    }
}
