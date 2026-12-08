//! Shared player controller with switchable first- and third-person camera rigs.
use std::f32::consts::FRAC_PI_2;

use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};

#[derive(Resource, Clone, Debug)]
pub struct ControlSettings {
    pub mouse_sensitivity: f32,
    pub walk_speed: f32,
    pub sprint_multiplier: f32,
    pub fov_degrees: f32,
}

impl Default for ControlSettings {
    fn default() -> Self {
        Self {
            mouse_sensitivity: 0.0022,
            walk_speed: 6.0,
            sprint_multiplier: 3.0,
            fov_degrees: 75.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CameraMode {
    #[default]
    FirstPerson,
    ThirdPerson,
}

#[derive(Component, Clone, Copy, Debug)]
pub struct PlayerView {
    pub mode: CameraMode,
    pub third_person_distance: f32,
}

impl Default for PlayerView {
    fn default() -> Self {
        Self { mode: CameraMode::FirstPerson, third_person_distance: 4.25 }
    }
}

#[derive(Component, Clone, Copy, Debug, Default)]
pub struct PlayerBody;

#[derive(Component, Clone, Copy, Debug)]
pub struct PlayerCamera;

#[derive(Component, Clone, Copy, Debug, Default)]
pub struct FirstPersonController {
    pub yaw: f32,
    pub pitch: f32,
}

pub const MAX_PITCH: f32 = FRAC_PI_2 - 0.01;
pub const EYE_HEIGHT: f32 = 1.62;
pub const TPS_TARGET_HEIGHT: f32 = 1.35;

impl FirstPersonController {
    pub fn apply_mouse(&mut self, delta: Vec2, sensitivity: f32) {
        self.yaw = (self.yaw - delta.x * sensitivity).rem_euclid(std::f32::consts::TAU);
        self.pitch = (self.pitch - delta.y * sensitivity).clamp(-MAX_PITCH, MAX_PITCH);
    }

    pub fn body_rotation(self) -> Quat {
        Quat::from_rotation_y(self.yaw)
    }

    pub fn camera_pitch(self) -> Quat {
        Quat::from_rotation_x(self.pitch)
    }
}

/// x = strafe, y = vertical movement, z = forward/backward.
pub fn movement_intent(keys: &ButtonInput<KeyCode>) -> Vec3 {
    let pressed = |key| if keys.pressed(key) { 1.0 } else { 0.0 };
    let axis = |positive, negative| pressed(positive) - pressed(negative);
    Vec3::new(
        axis(KeyCode::KeyD, KeyCode::KeyA),
        axis(KeyCode::Space, KeyCode::ShiftLeft),
        axis(KeyCode::KeyW, KeyCode::KeyS),
    )
}

pub fn world_direction(intent: Vec3, yaw: f32) -> Vec3 {
    let forward = Vec3::new(-yaw.sin(), 0.0, -yaw.cos());
    let right = Vec3::new(yaw.cos(), 0.0, -yaw.sin());
    let horizontal = (right * intent.x + forward * intent.z).normalize_or_zero();
    horizontal + Vec3::Y * intent.y.clamp(-1.0, 1.0)
}

/// Camera transform relative to the player root. FPS sits at eye height;
/// TPS orbits behind the upper torso while retaining the same yaw and pitch.
pub fn camera_local_pose(view: PlayerView, controller: FirstPersonController) -> Transform {
    match view.mode {
        CameraMode::FirstPerson => Transform::from_xyz(0.0, EYE_HEIGHT, 0.0)
            .with_rotation(controller.camera_pitch()),
        CameraMode::ThirdPerson => {
            let distance = view.third_person_distance.max(1.0);
            let direction = Vec3::new(0.0, controller.pitch.sin(), -controller.pitch.cos());
            let target = Vec3::Y * TPS_TARGET_HEIGHT;
            Transform::from_translation(target - direction * distance)
                .with_rotation(controller.camera_pitch())
        }
    }
}

pub struct PlayerPlugin;

impl Plugin for PlayerPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ControlSettings>()
            .add_systems(Startup, spawn_player_rig)
            .add_systems(
                Update,
                (
                    toggle_cursor_grab,
                    toggle_camera_mode,
                    mouse_look,
                    player_movement,
                    update_camera_pose,
                )
                    .chain(),
            );
    }
}

fn spawn_player_rig(mut commands: Commands, settings: Res<ControlSettings>) {
    let controller = FirstPersonController { yaw: 0.0, pitch: -0.25 };
    let player = commands
        .spawn((
            Name::new("Player"),
            PlayerBody,
            PlayerView::default(),
            controller,
            Transform::from_xyz(0.5, 1.0, 6.0).with_rotation(controller.body_rotation()),
            GlobalTransform::default(),
        ))
        .id();

    commands.spawn((
        Name::new("Player Camera"),
        PlayerCamera,
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection {
            fov: settings.fov_degrees.to_radians(),
            near: 0.05,
            ..default()
        }),
        camera_local_pose(PlayerView::default(), controller),
        ChildOf(player),
    ));
}

fn toggle_cursor_grab(
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    mut cursor: Query<&mut CursorOptions, With<PrimaryWindow>>,
) {
    let Ok(mut cursor) = cursor.single_mut() else { return; };
    if mouse.just_pressed(MouseButton::Left) {
        cursor.grab_mode = CursorGrabMode::Locked;
        cursor.visible = false;
    }
    if keys.just_pressed(KeyCode::Escape) {
        cursor.grab_mode = CursorGrabMode::None;
        cursor.visible = true;
    }
}

fn cursor_captured(cursor: &Query<&CursorOptions, With<PrimaryWindow>>) -> bool {
    cursor.single().is_ok_and(|options| options.grab_mode != CursorGrabMode::None)
}

/// V switches view without resetting player yaw, pitch, or movement.
fn toggle_camera_mode(
    keys: Res<ButtonInput<KeyCode>>,
    mut player: Query<&mut PlayerView, With<PlayerBody>>,
) {
    if !keys.just_pressed(KeyCode::KeyV) { return; }
    for mut view in &mut player {
        view.mode = match view.mode {
            CameraMode::FirstPerson => CameraMode::ThirdPerson,
            CameraMode::ThirdPerson => CameraMode::FirstPerson,
        };
        info!("camera mode: {:?}", view.mode);
    }
}

fn mouse_look(
    motion: Res<AccumulatedMouseMotion>,
    settings: Res<ControlSettings>,
    cursor: Query<&CursorOptions, With<PrimaryWindow>>,
    mut player: Query<(&mut FirstPersonController, &mut Transform), With<PlayerBody>>,
) {
    if motion.delta == Vec2::ZERO || !cursor_captured(&cursor) { return; }
    for (mut controller, mut transform) in &mut player {
        controller.apply_mouse(motion.delta, settings.mouse_sensitivity);
        transform.rotation = controller.body_rotation();
    }
}

fn player_movement(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    settings: Res<ControlSettings>,
    mut player: Query<(&FirstPersonController, &mut Transform), With<PlayerBody>>,
) {
    let intent = movement_intent(&keys);
    if intent == Vec3::ZERO { return; }
    let sprint = if keys.pressed(KeyCode::ControlLeft) {
        settings.sprint_multiplier
    } else {
        1.0
    };
    for (controller, mut transform) in &mut player {
        transform.translation += world_direction(intent, controller.yaw)
            * settings.walk_speed * sprint * time.delta_secs();
    }
}

fn update_camera_pose(
    player: Query<(&FirstPersonController, &PlayerView), With<PlayerBody>>,
    mut camera: Query<&mut Transform, With<PlayerCamera>>,
) {
    let (Ok((controller, view)), Ok(mut camera_transform)) =
        (player.single(), camera.single_mut())
    else { return; };
    *camera_transform = camera_local_pose(*view, *controller);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn movement_follows_yaw_and_diagonal_is_normalized() {
        let mut controller = FirstPersonController::default();
        controller.apply_mouse(Vec2::new(-300.0, 0.0), 0.003);
        let direction = world_direction(Vec3::Z, controller.yaw);
        assert!(direction.is_finite());
        assert!((direction.length() - 1.0).abs() < 1e-5);
        let diagonal = world_direction(Vec3::new(1.0, 0.0, 1.0), 0.3);
        assert!((diagonal.length() - 1.0).abs() < 1e-5);
    }

    #[test]
    fn pitch_is_clamped() {
        let mut controller = FirstPersonController::default();
        controller.apply_mouse(Vec2::new(0.0, -100_000.0), 0.01);
        assert_eq!(controller.pitch, MAX_PITCH);
    }

    #[test]
    fn fps_and_tps_have_distinct_camera_positions() {
        let controller = FirstPersonController::default();
        let fps = camera_local_pose(PlayerView::default(), controller);
        let tps = camera_local_pose(
            PlayerView { mode: CameraMode::ThirdPerson, ..default() },
            controller,
        );
        assert!((fps.translation.y - EYE_HEIGHT).abs() < 1e-6);
        assert!(tps.translation.z > 0.0);
        assert!(tps.translation.distance(Vec3::Y * TPS_TARGET_HEIGHT) > 1.0);
    }
}
