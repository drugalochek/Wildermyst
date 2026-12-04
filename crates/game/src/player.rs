//! First-person camera and movement.
//!
//! Two movement modes share the same camera and look controls:
//! - **walking**: gravity, jumping and voxel collision (the player is a
//!   0.6 × 1.8 block box resolved by `world_core::move_aabb`);
//! - **flying**: free flight without collision, handy for building and
//!   inspecting the world.
//!
//! The math lives in pure functions so it stays testable without a window.

use std::f32::consts::FRAC_PI_2;

use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};
use world_core::{Aabb, move_aabb};

use crate::blocks::Blocks;
use crate::touch::TouchControls;
use crate::world::{TerrainStreaming, VIEW_RADIUS, VoxelWorld};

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
/// Width (x and z) of the player's collision box, in blocks.
pub const PLAYER_WIDTH: f32 = 0.6;
/// Height of the player's collision box, in blocks.
pub const PLAYER_HEIGHT: f32 = 1.8;
/// Downward acceleration while walking, blocks/s².
pub const GRAVITY: f32 = 28.0;
/// Initial upward speed of a jump, blocks/s (≈ 1.3 blocks high).
pub const JUMP_SPEED: f32 = 8.5;
/// Fastest possible fall, blocks/s.
pub const TERMINAL_SPEED: f32 = 60.0;
/// Speed multiplier while sprinting in walking mode.
pub const WALK_SPRINT_MULTIPLIER: f32 = 1.6;
/// Falling below this height respawns the player.
pub const RESPAWN_BELOW_Y: f32 = -48.0;
/// Eye position on a floor whose top is at y = 1 (reference for tests).
pub const SPAWN_EYE: Vec3 = Vec3::new(0.5, 1.0 + EYE_HEIGHT, 6.0);
/// Where the camera waits, high above the spawn column, until the terrain
/// there has been generated.
pub const INITIAL_EYE: Vec3 = Vec3::new(0.5, 72.0, 0.5);

/// Spawn location on the ground; found once the spawn column is loaded.
#[derive(Resource, Clone, Copy, Debug)]
pub struct SpawnPoint {
    pub eye: Vec3,
    /// The player has been put on the ground at least once.
    pub placed: bool,
}

impl Default for SpawnPoint {
    fn default() -> Self {
        SpawnPoint { eye: INITIAL_EYE, placed: false }
    }
}

/// Current movement mode; `F` toggles it on desktop.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub enum MovementMode {
    Walking,
    Flying,
}

impl Default for MovementMode {
    /// Phones start flying: the touch controls have no jump button yet.
    fn default() -> Self {
        if cfg!(target_os = "android") { MovementMode::Flying } else { MovementMode::Walking }
    }
}

/// Physical state of the walking player.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct PlayerBody {
    /// Blocks per second, positive = up.
    pub vertical_velocity: f32,
    /// Standing on a solid surface (set by the last walking step).
    pub on_ground: bool,
}

/// Collision box of a player whose eyes are at `eye`.
pub fn player_aabb(eye: Vec3) -> Aabb {
    Aabb::from_feet([eye.x, eye.y - EYE_HEIGHT, eye.z], PLAYER_WIDTH, PLAYER_HEIGHT)
}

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
            .init_resource::<MovementMode>()
            .init_resource::<SpawnPoint>()
            .add_systems(Startup, spawn_player_camera)
            .add_systems(
                Update,
                (
                    place_player_at_spawn,
                    toggle_cursor_grab,
                    toggle_movement_mode,
                    mouse_look,
                    fly_movement,
                    walk_movement,
                )
                    .chain(),
            );
    }
}

fn spawn_player_camera(mut commands: Commands, settings: Res<ControlSettings>) {
    // Slightly downward view over the landscape; moved onto the ground by
    // `place_player_at_spawn` once the terrain below exists.
    let controller = FirstPersonController { yaw: 0.0, pitch: -0.25 };
    commands.spawn((
        Name::new("Player Camera"),
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection {
            fov: settings.fov_degrees.to_radians(),
            near: 0.05,
            ..default()
        }),
        Transform::from_translation(INITIAL_EYE).with_rotation(controller.rotation()),
        controller,
        PlayerBody::default(),
        crate::environment::distance_fog(VIEW_RADIUS),
        // MSAA makes some Android GPUs/drivers fail (bevyengine/bevy#8229).
        #[cfg(target_os = "android")]
        Msaa::Off,
    ));
}

/// Puts the player on top of the highest solid block of the spawn column as
/// soon as that column has been generated.
fn place_player_at_spawn(
    world: Res<VoxelWorld>,
    blocks: Res<Blocks>,
    streaming: Res<TerrainStreaming>,
    mut spawn: ResMut<SpawnPoint>,
    mut player: Query<(&mut Transform, &mut PlayerBody), With<FirstPersonController>>,
) {
    if spawn.placed || !streaming.is_loaded_at(spawn.eye) {
        return;
    }
    let (x, z) = (spawn.eye.x.floor() as i32, spawn.eye.z.floor() as i32);
    let top = voxel_engine::terrain::MAX_SURFACE_Y + voxel_engine::terrain::TREE_MAX_HEIGHT + 2;
    let Some(ground) = world.top_solid_y(&blocks.0, x, z, top, voxel_engine::terrain::WORLD_BOTTOM_Y) else {
        return;
    };
    spawn.eye = Vec3::new(spawn.eye.x, ground as f32 + 1.0 + EYE_HEIGHT, spawn.eye.z);
    spawn.placed = true;
    for (mut transform, mut body) in &mut player {
        transform.translation = spawn.eye;
        *body = PlayerBody::default();
    }
    info!("spawned at {:?} ({} terrain columns loaded)", spawn.eye, streaming.loaded_columns());
}

/// Left click captures the mouse, Escape releases it.
pub(crate) fn toggle_cursor_grab(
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

/// `F` switches between walking and flying.
fn toggle_movement_mode(
    keys: Res<ButtonInput<KeyCode>>,
    mut mode: ResMut<MovementMode>,
    mut bodies: Query<&mut PlayerBody>,
) {
    if !keys.just_pressed(KeyCode::KeyF) {
        return;
    }
    *mode = match *mode {
        MovementMode::Walking => MovementMode::Flying,
        MovementMode::Flying => MovementMode::Walking,
    };
    for mut body in &mut bodies {
        *body = PlayerBody::default();
    }
    info!("movement mode: {:?}", *mode);
}

pub(crate) fn cursor_captured(cursor: &Query<&CursorOptions, With<PrimaryWindow>>) -> bool {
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
    mode: Res<MovementMode>,
    mut player: Query<(&FirstPersonController, &mut Transform)>,
) {
    if *mode != MovementMode::Flying {
        return;
    }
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

/// One walking step: horizontal input, gravity, jumping and collision.
///
/// Returns the new eye position and body state. `shape_at` is the world's
/// collision query (see `ChunkMap::collision_box_at`).
pub fn walk_step(
    eye: Vec3,
    mut body: PlayerBody,
    horizontal_velocity: Vec3,
    jump: bool,
    dt: f32,
    shape_at: impl FnMut(world_core::BlockPos) -> Option<world_core::CellBox>,
) -> (Vec3, PlayerBody) {
    if jump && body.on_ground {
        body.vertical_velocity = JUMP_SPEED;
    }
    body.vertical_velocity = (body.vertical_velocity - GRAVITY * dt).max(-TERMINAL_SPEED);
    let delta = [horizontal_velocity.x * dt, body.vertical_velocity * dt, horizontal_velocity.z * dt];
    let result = move_aabb(player_aabb(eye), delta, shape_at);
    body.on_ground = result.landed(delta);
    if result.blocked[1] {
        body.vertical_velocity = 0.0;
    }
    (eye + Vec3::from_array(result.offset), body)
}

fn walk_movement(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    settings: Res<ControlSettings>,
    mode: Res<MovementMode>,
    touch: Res<TouchControls>,
    (world, blocks): (Res<VoxelWorld>, Res<Blocks>),
    (streaming, spawn): (Res<TerrainStreaming>, Res<SpawnPoint>),
    mut player: Query<(&FirstPersonController, &mut Transform, &mut PlayerBody)>,
) {
    if *mode != MovementMode::Walking || !spawn.placed {
        return;
    }
    // Large frame hitches would otherwise turn into huge collision steps.
    let dt = time.delta_secs().min(0.05);
    let keys_intent = movement_intent(&keys);
    let intent = Vec3::new(keys_intent.x + touch.move_intent.x, 0.0, keys_intent.z + touch.move_intent.z);
    let sprint = if keys.pressed(KeyCode::ControlLeft) { WALK_SPRINT_MULTIPLIER } else { 1.0 };
    let jump = keys.pressed(KeyCode::Space);
    for (controller, mut transform, mut body) in &mut player {
        // Wait for the terrain under the player instead of falling through it.
        if !streaming.is_loaded_at(transform.translation) {
            continue;
        }
        let velocity = world_direction(intent, controller.yaw) * settings.walk_speed * sprint;
        let (eye, next) = walk_step(transform.translation, *body, velocity, jump, dt, |position| {
            world.chunks().collision_box_at(&blocks.0, position)
        });
        transform.translation = eye;
        *body = next;
        if transform.translation.y < RESPAWN_BELOW_Y {
            transform.translation = spawn.eye;
            *body = PlayerBody::default();
        }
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

    /// Solid floor whose top is at y = 1 (like the test platform).
    fn platform(p: world_core::BlockPos) -> Option<world_core::CellBox> {
        (p.y <= 0).then_some(world_core::CellBox::UNIT)
    }

    #[test]
    fn walking_player_falls_lands_and_jumps() {
        let mut eye = SPAWN_EYE + Vec3::Y * 3.0;
        let mut body = PlayerBody::default();
        for _ in 0..120 {
            (eye, body) = walk_step(eye, body, Vec3::ZERO, false, 1.0 / 60.0, platform);
        }
        assert!(body.on_ground);
        let feet = eye.y - EYE_HEIGHT;
        assert!((feet - 1.0).abs() < 0.01, "feet at {feet}");

        // Jump: rises about JUMP_SPEED² / 2g ≈ 1.29 blocks, then lands again.
        let mut peak = feet;
        (eye, body) = walk_step(eye, body, Vec3::ZERO, true, 1.0 / 60.0, platform);
        assert!(!body.on_ground);
        for _ in 0..120 {
            (eye, body) = walk_step(eye, body, Vec3::ZERO, false, 1.0 / 60.0, platform);
            peak = peak.max(eye.y - EYE_HEIGHT);
        }
        assert!(body.on_ground);
        assert!((1.1..1.5).contains(&(peak - 1.0)), "jump height {}", peak - 1.0);
    }

    #[test]
    fn walking_player_is_stopped_by_walls() {
        let wall = |p: world_core::BlockPos| (p.y <= 0 || p.z == 3).then_some(world_core::CellBox::UNIT);
        let mut eye = Vec3::new(0.5, 1.0 + EYE_HEIGHT + 0.001, 0.5);
        let mut body = PlayerBody::default();
        for _ in 0..120 {
            (eye, body) = walk_step(eye, body, Vec3::new(0.0, 0.0, 6.0), false, 1.0 / 60.0, wall);
        }
        assert!(player_aabb(eye).max[2] <= 3.0, "walked into the wall: {eye}");
        assert!(eye.z > 2.5, "should reach the wall: {eye}");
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
