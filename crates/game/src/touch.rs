//! Touch-screen controls for phones and tablets.
//!
//! The screen is split in two halves:
//! - **left half** is a floating virtual stick: the point where the finger
//!   lands becomes the stick centre, dragging away from it moves the player;
//! - **right half** is the look area: dragging turns the camera.
//!
//! On touch devices the stick moves along the full view direction, so looking
//! up or down while pushing forward flies up or down (the free-flight
//! controller has no jump/crouch buttons yet). The math is kept in pure
//! functions so it is unit-testable without a window.

use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use crate::player::{ControlSettings, FirstPersonController};

/// Drag distance, in logical pixels, that gives full stick deflection.
pub const STICK_RADIUS: f32 = 90.0;
/// Deflection below this fraction of [`STICK_RADIUS`] is ignored.
pub const STICK_DEAD_ZONE: f32 = 0.12;

/// Which finger currently drives which control.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct TouchControls {
    /// Finger id and stick centre of the movement stick.
    pub stick: Option<(u64, Vec2)>,
    /// Finger id of the look drag.
    pub look: Option<u64>,
    /// Current stick deflection in controller space (x = right, z = forward),
    /// length in `0.0..=1.0`.
    pub move_intent: Vec3,
}

/// Converts a stick drag offset (screen pixels, +y down) into a movement
/// intent: x = strafe right, z = forward, clamped to unit length.
pub fn stick_intent(offset: Vec2, radius: f32) -> Vec3 {
    if radius <= 0.0 {
        return Vec3::ZERO;
    }
    let deflection = offset / radius;
    let length = deflection.length();
    if length < STICK_DEAD_ZONE {
        return Vec3::ZERO;
    }
    let deflection = if length > 1.0 { deflection / length } else { deflection };
    Vec3::new(deflection.x, 0.0, -deflection.y)
}

/// World-space velocity direction for a touch stick intent: forward follows
/// the full camera direction (including pitch), strafing stays horizontal.
pub fn touch_world_direction(intent: Vec3, rotation: Quat) -> Vec3 {
    let forward = rotation * Vec3::NEG_Z;
    let right = rotation * Vec3::X;
    let right = Vec3::new(right.x, 0.0, right.z).normalize_or_zero();
    forward * intent.z + right * intent.x
}

pub struct TouchControlsPlugin;

impl Plugin for TouchControlsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<TouchControls>()
            .add_systems(Update, (track_touches, touch_look, touch_movement).chain());
    }
}

/// Assigns new fingers to the stick (left half) or look area (right half)
/// and frees them when lifted.
fn track_touches(
    touches: Res<Touches>,
    window: Query<&Window, With<PrimaryWindow>>,
    mut controls: ResMut<TouchControls>,
) {
    let half_width = window.single().map(|w| w.width() * 0.5).unwrap_or(f32::INFINITY);
    for touch in touches.iter_just_pressed() {
        let on_left = touch.position().x < half_width;
        if on_left && controls.stick.is_none() {
            controls.stick = Some((touch.id(), touch.position()));
        } else if !on_left && controls.look.is_none() {
            controls.look = Some(touch.id());
        }
    }
    // Drop fingers that were lifted, canceled or are otherwise gone.
    if let Some((id, _)) = controls.stick
        && touches.get_pressed(id).is_none()
    {
        controls.stick = None;
    }
    if let Some(id) = controls.look
        && touches.get_pressed(id).is_none()
    {
        controls.look = None;
    }
    controls.move_intent = match controls.stick {
        Some((id, centre)) => touches
            .get_pressed(id)
            .map_or(Vec3::ZERO, |touch| stick_intent(touch.position() - centre, STICK_RADIUS)),
        None => Vec3::ZERO,
    };
}

fn touch_look(
    touches: Res<Touches>,
    controls: Res<TouchControls>,
    settings: Res<ControlSettings>,
    mut player: Query<(&mut FirstPersonController, &mut Transform)>,
) {
    let Some(delta) = controls.look.and_then(|id| touches.get_pressed(id)).map(|t| t.delta()) else {
        return;
    };
    if delta == Vec2::ZERO {
        return;
    }
    for (mut controller, mut transform) in &mut player {
        controller.apply_mouse(delta, settings.touch_sensitivity);
        transform.rotation = controller.rotation();
    }
}

fn touch_movement(
    time: Res<Time>,
    controls: Res<TouchControls>,
    settings: Res<ControlSettings>,
    mut player: Query<&mut Transform, With<FirstPersonController>>,
) {
    if controls.move_intent == Vec3::ZERO {
        return;
    }
    for mut transform in &mut player {
        let direction = touch_world_direction(controls.move_intent, transform.rotation);
        transform.translation += direction * settings.walk_speed * time.delta_secs();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stick_has_dead_zone_and_unit_clamp() {
        assert_eq!(stick_intent(Vec2::new(3.0, -2.0), STICK_RADIUS), Vec3::ZERO);
        let full = stick_intent(Vec2::new(0.0, -10.0 * STICK_RADIUS), STICK_RADIUS);
        assert!(full.abs_diff_eq(Vec3::Z, 1e-6), "dragging up moves forward: {full}");
        let right = stick_intent(Vec2::new(STICK_RADIUS * 0.5, 0.0), STICK_RADIUS);
        assert!(right.abs_diff_eq(Vec3::new(0.5, 0.0, 0.0), 1e-6));
        assert_eq!(stick_intent(Vec2::X, 0.0), Vec3::ZERO);
    }

    #[test]
    fn touch_forward_follows_pitch_and_strafe_stays_level() {
        let controller = FirstPersonController { yaw: 0.0, pitch: 0.5 };
        let rotation = controller.rotation();
        let up_forward = touch_world_direction(Vec3::Z, rotation);
        assert!(up_forward.y > 0.4, "looking up and pushing forward climbs: {up_forward}");
        let strafe = touch_world_direction(Vec3::X, rotation);
        assert!(strafe.abs_diff_eq(Vec3::X, 1e-5), "strafe is horizontal: {strafe}");
    }
}
