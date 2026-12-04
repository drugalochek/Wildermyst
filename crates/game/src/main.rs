use bevy::prelude::*;
use voxel_engine::BlockKind;

const PLAYER_MOVE_SPEED: f32 = 6.0;
const PLAYER_TURN_SPEED: f32 = 1.8;
const PLAYER_LOOK_SPEED: f32 = 1.4;
const PLAYER_PITCH_LIMIT: f32 = 1.35;

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Wildermyst".into(),
                resolution: (1280, 720).into(),
                ..default()
            }),
            ..default()
        }))
        .add_systems(Startup, setup_scene)
        .add_systems(Update, player_controller)
        .run();
}

#[derive(Component)]
struct PlayerCamera {
    yaw: f32,
    pitch: f32,
}

fn setup_scene(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(0.0, 1.8, 6.0).looking_at(Vec3::new(0.0, 0.5, 0.0), Vec3::Y),
        PlayerCamera {
            yaw: 0.0,
            pitch: -0.15,
        },
    ));

    let block_color = match BlockKind::Grass {
        BlockKind::Air => Color::NONE,
        BlockKind::Grass => Color::srgb(0.28, 0.48, 0.22),
        BlockKind::Dirt => Color::srgb(0.38, 0.25, 0.15),
        BlockKind::Stone => Color::srgb(0.42, 0.44, 0.46),
    };

    commands.spawn((
        Mesh3d(meshes.add(Cuboid::new(1.0, 1.0, 1.0))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: block_color,
            perceptual_roughness: 0.95,
            ..default()
        })),
        Transform::from_xyz(0.0, 0.5, 0.0),
    ));

    commands.spawn((
        DirectionalLight {
            illuminance: 12_000.0,
            ..default()
        },
        Transform::from_rotation(Quat::from_euler(
            EulerRot::XYZ,
            -0.8,
            -0.5,
            0.0,
        )),
    ));

    commands.spawn((
        Mesh3d(meshes.add(Cuboid::new(40.0, 0.1, 40.0))),
        MeshMaterial3d(materials.add(Color::srgb(0.16, 0.19, 0.15))),
        Transform::from_xyz(0.0, -0.1, 0.0),
    ));
}

fn player_controller(
    time: Res<Time>,
    keyboard: Res<ButtonInput<KeyCode>>,
    mut player_query: Query<(&mut Transform, &mut PlayerCamera)>,
) {
    let Ok((mut transform, mut camera)) = player_query.single_mut() else {
        return;
    };

    let delta_seconds = time.delta_secs();

    if keyboard.pressed(KeyCode::ArrowLeft) {
        camera.yaw += PLAYER_TURN_SPEED * delta_seconds;
    }
    if keyboard.pressed(KeyCode::ArrowRight) {
        camera.yaw -= PLAYER_TURN_SPEED * delta_seconds;
    }
    if keyboard.pressed(KeyCode::ArrowUp) {
        camera.pitch = (camera.pitch + PLAYER_LOOK_SPEED * delta_seconds)
            .clamp(-PLAYER_PITCH_LIMIT, PLAYER_PITCH_LIMIT);
    }
    if keyboard.pressed(KeyCode::ArrowDown) {
        camera.pitch = (camera.pitch - PLAYER_LOOK_SPEED * delta_seconds)
            .clamp(-PLAYER_PITCH_LIMIT, PLAYER_PITCH_LIMIT);
    }

    transform.rotation =
        Quat::from_euler(EulerRot::YXZ, camera.yaw, camera.pitch, 0.0);

    let mut movement = Vec3::ZERO;
    if keyboard.pressed(KeyCode::KeyW) {
        movement += *transform.forward();
    }
    if keyboard.pressed(KeyCode::KeyS) {
        movement -= *transform.forward();
    }
    if keyboard.pressed(KeyCode::KeyD) {
        movement += *transform.right();
    }
    if keyboard.pressed(KeyCode::KeyA) {
        movement -= *transform.right();
    }

    // Keep ground movement horizontal even when the camera is looking up or down.
    movement.y = 0.0;
    if movement.length_squared() > 0.0 {
        transform.translation += movement.normalize() * PLAYER_MOVE_SPEED * delta_seconds;
    }
}
