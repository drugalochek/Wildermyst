//! First-person camera and basic controls.
//!
//! Stage 1 uses a free-flying controller: there is no voxel collision yet
//! (it arrives with the Chunk System in stage 2), so the player is a camera
//! with mouse look and WASD movement. The math lives in pure functions so it
//! stays testable and reusable by the future physical controller.

use std::f32::consts::FRAC_PI_2;

use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};

/// Tunable controller settings.
#[derive(Resource, Clone, Debug)]
pub struct ControlSettings {
    /// Radians per pixel of mouse movement.
    pub mouse_sensitivity: f32,
    /// Radians per logical pixel of a look drag on a touch screen.
    pub touch_sensitivity: f32,
    /// Blocks per second.
    pub walk_speed: f32,
    pub sprint_multiplier: f32,
    /// Vertical field of view in degrees.
    pub fov_degrees: f32,
}

impl Default for ControlSettings {
    fn default() -> Self {
        ControlSettings {
            mouse_sensitivity: 0.0022,
            touch_sensitivity: 0.005,
            walk_speed: 6.0,
            sprint_multiplier: 3.0,
            fov_degrees: 75.0,
        }
    }
}

/// Marks the player camera and stores its view angles.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct FirstPersonController {
    /// Rotation around +Y, radians.
    pub yaw: f32,
    /// Rotation around the camera's X axis, radians, clamped to ±[`MAX_PITCH`].
    pub pitch: f32,
}

/// Slightly below 90° to avoid gimbal flip when looking straight up/down.
pub const MAX_PITCH: f32 = FRAC_PI_2 - 0.01;

/// Eye height above the feet, in blocks.
pub const EYE_HEIGHT: f32 = 1.62;

impl FirstPersonController {
    /// Applies a mouse delta (pixels; +x right, +y down).
    pub fn apply_mouse(&mut self, delta: Vec2, sensitivity: f32) {
        self.yaw -= delta.x * sensitivity;
        self.pitch = (self.pitch - delta.y * sensitivity).clamp(-MAX_PITCH, MAX_PITCH);
        self.yaw = self.yaw.rem_euclid(std::f32::consts::TAU);
    }

    pub fn rotation(&self) -> Quat {
        Quat::from_euler(EulerRot::YXZ, self.yaw, self.pitch, 0.0)
    }
}

/// Movement intent in controller space: x = strafe right, y = up, z = forward.
pub fn movement_intent(keys: &ButtonInput<KeyCode>) -> Vec3 {
    let pressed = |key: KeyCode| if keys.pressed(key) { 1.0 } else { 0.0 };
    let axis = |pos: KeyCode, neg: KeyCode| pressed(pos) - pressed(neg);
    Vec3::new(
        axis(KeyCode::KeyD, KeyCode::KeyA),
        axis(KeyCode::Space, KeyCode::ShiftLeft),
        axis(KeyCode::KeyW, KeyCode::KeyS),
    )
}

/// World-space velocity direction for `intent`, moving horizontally along the
/// view yaw (looking down does not slow you down) and vertically along +Y.
pub fn world_direction(intent: Vec3, yaw: f32) -> Vec3 {
    let forward = Vec3::new(-yaw.sin(), 0.0, -yaw.cos());
    let right = Vec3::new(yaw.cos(), 0.0, -yaw.sin());
    let horizontal = (right * intent.x + forward * intent.z).normalize_or_zero();
    horizontal + Vec3::Y * intent.y.clamp(-1.0, 1.0)
}

pub struct PlayerPlugin;

impl Plugin for PlayerPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ControlSettings>()
            .add_systems(Startup, spawn_player_camera)
            .add_systems(Update, (toggle_cursor_grab, mouse_look, fly_movement).chain());
    }
}

fn spawn_player_camera(mut commands: Commands, settings: Res<ControlSettings>) {
    // Feet on the grass platform (top at y = 1), looking at the test blocks.
    let controller = FirstPersonController { yaw: 0.0, pitch: -0.25 };
    commands.spawn((
        Name::new("Player Camera"),
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection {
            fov: settings.fov_degrees.to_radians(),
            near: 0.05,
            ..default()
        }),
        Transform::from_xyz(0.5, 1.0 + EYE_HEIGHT, 6.0).with_rotation(controller.rotation()),
        controller,
        // MSAA makes some Android GPUs/drivers fail (bevyengine/bevy#8229).
        #[cfg(target_os = "android")]
        Msaa::Off,
    ));
}

/// Left click captures the mouse, Escape releases it.
fn toggle_cursor_grab(
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    mut cursor: Query<&mut CursorOptions, With<PrimaryWindow>>,
) {
    let Ok(mut cursor) = cursor.single_mut() else {
        return;
    };
    if mouse.just_pressed(MouseButton::Left) {
        // `Locked` is not supported everywhere (e.g. some X11/Windows setups);
        // `Confined` is the portable fallback handled by the backend.
        cursor.grab_mode = CursorGrabMode::Locked;
        cursor.visible = false;
    }
    if keys.just_pressed(KeyCode::Escape) {
        cursor.grab_mode = CursorGrabMode::None;
        cursor.visible = true;
    }
}

fn cursor_captured(cursor: &Query<&CursorOptions, With<PrimaryWindow>>) -> bool {
    cursor.single().is_ok_and(|c| c.grab_mode != CursorGrabMode::None)
}

fn mouse_look(
    motion: Res<AccumulatedMouseMotion>,
    settings: Res<ControlSettings>,
    cursor: Query<&CursorOptions, With<PrimaryWindow>>,
    mut player: Query<(&mut FirstPersonController, &mut Transform)>,
) {
    if motion.delta == Vec2::ZERO || !cursor_captured(&cursor) {
        return;
    }
    for (mut controller, mut transform) in &mut player {
        controller.apply_mouse(motion.delta, settings.mouse_sensitivity);
        transform.rotation = controller.rotation();
    }
}

fn fly_movement(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    settings: Res<ControlSettings>,
    mut player: Query<(&FirstPersonController, &mut Transform)>,
) {
    let intent = movement_intent(&keys);
    if intent == Vec3::ZERO {
        return;
    }
    let sprint = if keys.pressed(KeyCode::ControlLeft) { settings.sprint_multiplier } else { 1.0 };
    for (controller, mut transform) in &mut player {
        let step = world_direction(intent, controller.yaw) * settings.walk_speed * sprint * time.delta_secs();
        transform.translation += step;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_view_looks_down_negative_z() {
        let c = FirstPersonController::default();
        let forward = c.rotation() * Vec3::NEG_Z;
        assert!(forward.abs_diff_eq(Vec3::NEG_Z, 1e-6));
        assert!(world_direction(Vec3::Z, 0.0).abs_diff_eq(Vec3::NEG_Z, 1e-6));
        assert!(world_direction(Vec3::X, 0.0).abs_diff_eq(Vec3::X, 1e-6));
    }

    #[test]
    fn movement_follows_yaw_and_matches_camera() {
        let mut c = FirstPersonController::default();
        c.apply_mouse(Vec2::new(-300.0, 0.0), 0.003); // turn left by 0.9 rad
        let cam_forward = c.rotation() * Vec3::NEG_Z;
        let move_forward = world_direction(Vec3::Z, c.yaw);
        assert!(cam_forward.abs_diff_eq(move_forward, 1e-5));
        let cam_right = c.rotation() * Vec3::X;
        assert!(cam_right.abs_diff_eq(world_direction(Vec3::X, c.yaw), 1e-5));
    }

    #[test]
    fn pitch_is_clamped_and_diagonal_is_normalized() {
        let mut c = FirstPersonController::default();
        c.apply_mouse(Vec2::new(0.0, -100_000.0), 0.01);
        assert_eq!(c.pitch, MAX_PITCH);
        let d = world_direction(Vec3::new(1.0, 0.0, 1.0), 0.3);
        assert!((d.length() - 1.0).abs() < 1e-5);
        assert_eq!(world_direction(Vec3::new(0.0, -1.0, 0.0), 1.0), Vec3::NEG_Y);
    }
}
