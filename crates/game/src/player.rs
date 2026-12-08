//! Shared player controller and Android touch controls.
use std::f32::consts::FRAC_PI_2;
use bevy::input::{mouse::AccumulatedMouseMotion, touch::Touches};
use bevy::prelude::*;
use bevy::ui::prelude::*;
use bevy::ui::widget::Text;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};

#[derive(Resource, Clone, Debug)]
pub struct ControlSettings {
    pub mouse_sensitivity: f32,
    pub touch_sensitivity: f32,
    pub walk_speed: f32,
    pub sprint_multiplier: f32,
    pub crouch_multiplier: f32,
    pub fov_degrees: f32,
}
impl Default for ControlSettings {
    fn default() -> Self {
        Self { mouse_sensitivity: 0.0022, touch_sensitivity: 0.006, walk_speed: 6.0,
            sprint_multiplier: 1.65, crouch_multiplier: 0.45, fov_degrees: 75.0 }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CameraMode { #[default] FirstPerson, ThirdPerson }
#[derive(Component, Clone, Copy, Debug)]
pub struct PlayerView { pub mode: CameraMode, pub third_person_distance: f32 }
impl Default for PlayerView {
    fn default() -> Self { Self { mode: CameraMode::FirstPerson, third_person_distance: 4.25 } }
}
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct PlayerBody;
#[derive(Component, Clone, Copy, Debug)]
pub struct PlayerCamera;
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct FirstPersonController { pub yaw: f32, pub pitch: f32 }

/// Platform-neutral action state for gameplay systems.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct MobileInput {
    pub move_axis: Vec2,
    pub look_delta: Vec2,
    pub sprint: bool,
    pub crouch: bool,
    pub jump_pressed: bool,
    pub attack_pressed: bool,
    pub use_pressed: bool,
    pub interact_pressed: bool,
    pub toggle_view: bool,
}
#[derive(Resource, Default)]
struct TouchTracker {
    move_finger: Option<u64>,
    look_finger: Option<TouchId>,
    move_origin: Vec2,
    last_look_position: Vec2,
}
const JOYSTICK_RADIUS: f32 = 76.0;
pub const MAX_PITCH: f32 = FRAC_PI_2 - 0.01;
pub const EYE_HEIGHT: f32 = 1.62;
pub const TPS_TARGET_HEIGHT: f32 = 1.35;

impl FirstPersonController {
    pub fn apply_look(&mut self, delta: Vec2, sensitivity: f32) {
        self.yaw = (self.yaw - delta.x * sensitivity).rem_euclid(std::f32::consts::TAU);
        self.pitch = (self.pitch - delta.y * sensitivity).clamp(-MAX_PITCH, MAX_PITCH);
    }
    pub fn body_rotation(self) -> Quat { Quat::from_rotation_y(self.yaw) }
    pub fn camera_pitch(self) -> Quat { Quat::from_rotation_x(self.pitch) }
}
pub fn movement_intent(keys: &ButtonInput<KeyCode>) -> Vec3 {
    let pressed = |key| if keys.pressed(key) { 1.0 } else { 0.0 };
    let axis = |positive, negative| pressed(positive) - pressed(negative);
    Vec3::new(axis(KeyCode::KeyD, KeyCode::KeyA),
        axis(KeyCode::Space, KeyCode::ShiftLeft),
        axis(KeyCode::KeyW, KeyCode::KeyS))
}
pub fn world_direction(intent: Vec3, yaw: f32) -> Vec3 {
    let forward = Vec3::new(-yaw.sin(), 0.0, -yaw.cos());
    let right = Vec3::new(yaw.cos(), 0.0, -yaw.sin());
    (right * intent.x + forward * intent.z).normalize_or_zero() + Vec3::Y * intent.y.clamp(-1.0, 1.0)
}
pub fn camera_local_pose(view: PlayerView, controller: FirstPersonController) -> Transform {
    match view.mode {
        CameraMode::FirstPerson => Transform::from_xyz(0.0, EYE_HEIGHT, 0.0)
            .with_rotation(controller.camera_pitch()),
        CameraMode::ThirdPerson => {
            let distance = view.third_person_distance.max(1.0);
            let direction = Vec3::new(0.0, controller.pitch.sin(), -controller.pitch.cos());
            Transform::from_translation(Vec3::Y * TPS_TARGET_HEIGHT - direction * distance)
                .with_rotation(controller.camera_pitch())
        }
    }
}

pub struct PlayerPlugin;
impl Plugin for PlayerPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ControlSettings>()
            .init_resource::<MobileInput>()
            .init_resource::<TouchTracker>()
            .add_systems(Startup, (spawn_player_rig, spawn_mobile_hud))
            .add_systems(Update, (collect_touch_input, toggle_cursor_grab, toggle_camera_mode,
                mouse_look, player_movement, update_camera_pose).chain());
    }
}

fn spawn_player_rig(mut commands: Commands, settings: Res<ControlSettings>) {
    let controller = FirstPersonController { yaw: 0.0, pitch: -0.25 };
    let view = PlayerView::default();
    let player = commands.spawn((Name::new("Player"), PlayerBody, view, controller,
        Transform::from_xyz(0.5, 1.0, 6.0).with_rotation(controller.body_rotation()),
        GlobalTransform::default())).id();
    commands.spawn((Name::new("Player Camera"), PlayerCamera, Camera3d::default(),
        Projection::Perspective(PerspectiveProjection {
            fov: settings.fov_degrees.to_radians(), near: 0.05, ..default()
        }), camera_local_pose(view, controller), ChildOf(player)));
}

fn spawn_mobile_hud(mut commands: Commands) {
    #[cfg(target_os = "android")]
    commands.spawn((
        Name::new("Mobile Controls HUD"),
        Node { position_type: PositionType::Absolute, width: Val::Percent(100.0),
            height: Val::Percent(100.0), ..default() },
        ZIndex(100),
    )).with_children(|hud| {
        hud_button(hud, "MOVE", Val::Px(24.0), Val::Auto, Val::Auto, Val::Px(24.0), 150.0, 150.0);
        hud_button(hud, "JUMP", Val::Auto, Val::Px(28.0), Val::Px(28.0), Val::Auto, 76.0, 76.0);
        hud_button(hud, "SPRINT", Val::Auto, Val::Px(118.0), Val::Px(32.0), Val::Auto, 72.0, 58.0);
        hud_button(hud, "CROUCH", Val::Auto, Val::Px(28.0), Val::Px(118.0), Val::Auto, 72.0, 58.0);
        hud_button(hud, "ATTACK", Val::Auto, Val::Px(118.0), Val::Px(118.0), Val::Auto, 72.0, 58.0);
        hud_button(hud, "USE", Val::Auto, Val::Px(208.0), Val::Px(118.0), Val::Auto, 72.0, 58.0);
        hud_button(hud, "INTERACT", Val::Auto, Val::Px(208.0), Val::Px(32.0), Val::Auto, 72.0, 58.0);
        hud_button(hud, "FPS/TPS", Val::Auto, Val::Px(28.0), Val::Auto, Val::Px(28.0), 72.0, 58.0);
    });
    #[cfg(not(target_os = "android"))]
    let _ = &mut commands;
}

#[cfg(target_os = "android")]
fn hud_button(parent: &mut ChildSpawnerCommands, label: &'static str,
    left: Val, right: Val, bottom: Val, top: Val, width: f32, height: f32) {
    parent.spawn((
        Node { position_type: PositionType::Absolute, left, right, bottom, top,
            width: Val::Px(width), height: Val::Px(height),
            justify_content: JustifyContent::Center, align_items: AlignItems::Center,
            border: UiRect::all(Val::Px(1.5)), ..default() },
        BackgroundColor(Color::srgba(0.035, 0.045, 0.055, 0.38)),
        BorderColor::all(Color::srgba(0.8, 0.85, 0.9, 0.55)),
    )).with_children(|button| {
        button.spawn((Text::new(label), TextFont { font_size: bevy::text::FontSize::Px(14.0), ..default() },
            TextColor(Color::srgba(1.0, 1.0, 1.0, 0.92))));
    });
}

fn collect_touch_input(touches: Res<Touches>, windows: Query<&Window, With<PrimaryWindow>>,
    mut tracker: ResMut<TouchTracker>, mut mobile: ResMut<MobileInput>) {
    mobile.move_axis = Vec2::ZERO;
    mobile.look_delta = Vec2::ZERO;
    mobile.sprint = false;
    mobile.crouch = false;
    mobile.jump_pressed = false;
    mobile.attack_pressed = false;
    mobile.use_pressed = false;
    mobile.interact_pressed = false;
    mobile.toggle_view = false;

    let Ok(window) = windows.single() else { return; };
    let size = Vec2::new(window.width(), window.height());
    if size.min_element() <= 0.0 { return; }

    for touch in touches.iter_just_pressed() {
        let p = touch.position();
        if p.x < size.x * 0.46 && p.y > size.y * 0.42 {
            tracker.move_finger = Some(touch.id());
            tracker.move_origin = p;
        } else if p.x >= size.x * 0.46 && p.y < size.y * 0.78 {
            tracker.look_finger = Some(touch.id());
            tracker.last_look_position = p;
        }

        let right = size.x - p.x;
        let bottom = size.y - p.y;
        if right < 118.0 && bottom < 118.0 { mobile.jump_pressed = true; }
        else if (118.0..=210.0).contains(&right) && bottom < 100.0 { mobile.sprint = true; }
        else if right < 118.0 && (118.0..=210.0).contains(&bottom) { mobile.crouch = true; }
        else if (118.0..=210.0).contains(&right) && (118.0..=210.0).contains(&bottom) { mobile.attack_pressed = true; }
        else if (208.0..=290.0).contains(&right) && (118.0..=210.0).contains(&bottom) { mobile.use_pressed = true; }
        else if (208.0..=290.0).contains(&right) && bottom < 100.0 { mobile.interact_pressed = true; }
        if right < 110.0 && p.y < 100.0 { mobile.toggle_view = true; }
    }

    for touch in touches.iter() {
        let id = touch.id();
        let p = touch.position();
        let right = size.x - p.x;
        let bottom = size.y - p.y;
        if tracker.move_finger == Some(id) {
            mobile.move_axis = Vec2::new(p.x - tracker.move_origin.x,
                tracker.move_origin.y - p.y).clamp_length_max(JOYSTICK_RADIUS) / JOYSTICK_RADIUS;
        }
        if tracker.look_finger == Some(id) {
            mobile.look_delta += p - tracker.last_look_position;
            tracker.last_look_position = p;
        }
        mobile.sprint |= (118.0..=210.0).contains(&right) && bottom < 100.0;
        mobile.crouch |= right < 118.0 && (118.0..=210.0).contains(&bottom);
    }
    if tracker.move_finger.is_some_and(|id| touches.just_released(id)) { tracker.move_finger = None; }
    if tracker.look_finger.is_some_and(|id| touches.just_released(id)) { tracker.look_finger = None; }
}

fn toggle_cursor_grab(mouse: Res<ButtonInput<MouseButton>>, keys: Res<ButtonInput<KeyCode>>,
    mut cursor: Query<&mut CursorOptions, With<PrimaryWindow>>) {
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
fn toggle_camera_mode(keys: Res<ButtonInput<KeyCode>>, mobile: Res<MobileInput>,
    mut player: Query<&mut PlayerView, With<PlayerBody>>) {
    if !keys.just_pressed(KeyCode::KeyV) && !mobile.toggle_view { return; }
    for mut view in &mut player {
        view.mode = match view.mode { CameraMode::FirstPerson => CameraMode::ThirdPerson,
            CameraMode::ThirdPerson => CameraMode::FirstPerson };
    }
}
fn mouse_look(motion: Res<AccumulatedMouseMotion>, settings: Res<ControlSettings>,
    mobile: Res<MobileInput>, cursor: Query<&CursorOptions, With<PrimaryWindow>>,
    mut player: Query<(&mut FirstPersonController, &mut Transform), With<PlayerBody>>) {
    let mouse_delta = if cursor_captured(&cursor) { motion.delta } else { Vec2::ZERO };
    if mouse_delta == Vec2::ZERO && mobile.look_delta == Vec2::ZERO { return; }
    for (mut controller, mut transform) in &mut player {
        controller.apply_look(mouse_delta, settings.mouse_sensitivity);
        controller.apply_look(mobile.look_delta, settings.touch_sensitivity);
        transform.rotation = controller.body_rotation();
    }
}
fn player_movement(time: Res<Time>, keys: Res<ButtonInput<KeyCode>>,
    settings: Res<ControlSettings>, mobile: Res<MobileInput>,
    mut player: Query<(&FirstPersonController, &mut Transform), With<PlayerBody>>) {
    let keyboard = movement_intent(&keys);
    let mut intent = Vec3::new(keyboard.x + mobile.move_axis.x,
        keyboard.y + if mobile.jump_pressed { 1.0 } else if mobile.crouch { -1.0 } else { 0.0 },
        keyboard.z + mobile.move_axis.y);
    if intent.length_squared() > 1.0 { intent = intent.normalize(); }
    if intent == Vec3::ZERO { return; }
    let sprinting = keys.pressed(KeyCode::ControlLeft) || mobile.sprint;
    let crouching = keys.pressed(KeyCode::ShiftLeft) || mobile.crouch;
    let speed = settings.walk_speed
        * if sprinting { settings.sprint_multiplier } else { 1.0 }
        * if crouching { settings.crouch_multiplier } else { 1.0 };
    for (controller, mut transform) in &mut player {
        transform.translation += world_direction(intent, controller.yaw) * speed * time.delta_secs();
    }
}
fn update_camera_pose(player: Query<(&FirstPersonController, &PlayerView), With<PlayerBody>>,
    mut camera: Query<&mut Transform, With<PlayerCamera>>) {
    let (Ok((controller, view)), Ok(mut camera_transform)) = (player.single(), camera.single_mut()) else { return; };
    *camera_transform = camera_local_pose(*view, *controller);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn movement_follows_yaw_and_diagonal_is_normalized() {
        let mut controller = FirstPersonController::default();
        controller.apply_look(Vec2::new(-300.0, 0.0), 0.003);
        let direction = world_direction(Vec3::Z, controller.yaw);
        assert!(direction.is_finite());
        assert!((direction.length() - 1.0).abs() < 1e-5);
        assert!((world_direction(Vec3::new(1.0, 0.0, 1.0), 0.3).length() - 1.0).abs() < 1e-5);
    }
    #[test] fn pitch_is_clamped() {
        let mut controller = FirstPersonController::default();
        controller.apply_look(Vec2::new(0.0, -100_000.0), 0.01);
        assert_eq!(controller.pitch, MAX_PITCH);
    }
    #[test] fn fps_and_tps_have_distinct_camera_positions() {
        let controller = FirstPersonController::default();
        let fps = camera_local_pose(PlayerView::default(), controller);
        let tps = camera_local_pose(PlayerView { mode: CameraMode::ThirdPerson, ..default() }, controller);
        assert!((fps.translation.y - EYE_HEIGHT).abs() < 1e-6);
        assert!(tps.translation.z > 0.0);
        assert!(tps.translation.distance(Vec3::Y * TPS_TARGET_HEIGHT) > 1.0);
    }
}
