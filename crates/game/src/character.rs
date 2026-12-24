//! The player's animated character model.
//!
//! The model and its animations come from `assets/models/player.bbmodel`
//! (Blockbench), loaded by the engine-independent `character` crate. Each
//! bone becomes one entity with its own mesh; animation only rotates bone
//! entities, so a frame costs a handful of transform updates and no mesh
//! rebuilds. The body is shown in the third-person view (`V`).
//!
//! The animation state follows the player controller: idle, walk, run,
//! crouch, jump, and a tool swing whenever a block is broken or placed.

use bevy::asset::RenderAssetUsages;
use bevy::image::{CompressedImageFormats, Image, ImageFormat, ImageSampler, ImageType};
use bevy::mesh::{Indices, Mesh};
use bevy::prelude::*;
use bevy::render::render_resource::{PrimitiveTopology, TextureFormat};
use character::{
    Animator, Appearance, BoneMesh, CharacterModel, SKIN_BONES, clips, load_bbmodel, recolour_eyes,
};

use crate::interaction::PlayerSwings;
use crate::player::{
    EYE_HEIGHT, FirstPersonController, MovementMode, PLAYER_HEIGHT, PlayerBody, SpawnPoint, ViewMode,
};

/// The player model, embedded so desktop and Android load it the same way.
const PLAYER_MODEL: &str = include_str!("../../../assets/models/player.bbmodel");
/// Cross-fade time between animation clips, seconds.
const FADE_SECS: f32 = 0.18;
/// Horizontal speed (blocks/s) above which the player counts as moving.
const MOVING_SPEED: f32 = 0.4;
/// Horizontal speed (blocks/s) above which walking turns into running.
const RUN_SPEED: f32 = 7.5;

/// The player's current look (the character creator will edit it).
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct PlayerAppearance(pub Appearance);

/// Root of the player's model.
#[derive(Component)]
pub struct PlayerModel;

/// A bone entity of a character model.
#[derive(Component)]
pub struct CharacterBone;

/// Animation state of a spawned character.
#[derive(Component)]
pub struct CharacterRig {
    model: CharacterModel,
    bones: Vec<Entity>,
    clips: ClipIds,
    animator: Animator,
    /// Model units → blocks, per axis (race proportions included).
    scale: Vec3,
    last_feet: Option<Vec3>,
    /// Smoothed horizontal speed, blocks/s.
    speed: f32,
    swings_seen: u32,
    /// A one-shot clip (tool swing) is playing and overrides locomotion.
    one_shot: bool,
}

/// Indices of the clips the state machine uses; missing ones fall back to idle.
#[derive(Clone, Copy, Debug)]
struct ClipIds {
    idle: usize,
    walk: usize,
    run: usize,
    crouch_idle: usize,
    crouch_walk: usize,
    jump: usize,
    swing: usize,
}

impl ClipIds {
    fn find(model: &CharacterModel) -> Option<Self> {
        let idle = model.animation_index(clips::IDLE)?;
        let or_idle = |name| model.animation_index(name).unwrap_or(idle);
        Some(ClipIds {
            idle,
            walk: or_idle(clips::WALK),
            run: or_idle(clips::RUN),
            crouch_idle: or_idle(clips::CROUCH_IDLE),
            crouch_walk: or_idle(clips::CROUCH_WALK),
            jump: or_idle(clips::JUMP),
            swing: or_idle(clips::TOOL_SWING),
        })
    }
}

/// What the body is doing, as far as animation is concerned.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Locomotion {
    pub speed: f32,
    pub airborne: bool,
    pub crouching: bool,
}

/// Picks the looping/locomotion clip for the current movement.
fn locomotion_clip(clips: &ClipIds, state: Locomotion) -> usize {
    let moving = state.speed > MOVING_SPEED;
    if state.airborne {
        clips.jump
    } else if state.crouching {
        if moving { clips.crouch_walk } else { clips.crouch_idle }
    } else if state.speed > RUN_SPEED {
        clips.run
    } else if moving {
        clips.walk
    } else {
        clips.idle
    }
}

pub struct CharacterPlugin;

impl Plugin for CharacterPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PlayerAppearance>().add_systems(Startup, spawn_player_model).add_systems(
            PostUpdate,
            animate_player_model.before(bevy::transform::TransformSystems::Propagate),
        );
    }
}

fn bone_mesh(mesh: &BoneMesh) -> Mesh {
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, mesh.positions.clone())
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, mesh.normals.clone())
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, mesh.uvs.clone())
        .with_inserted_indices(Indices::U32(mesh.indices.clone()))
}

fn model_texture(model: &CharacterModel, appearance: &Appearance) -> Option<Image> {
    let texture = model.texture.as_ref()?;
    let mut image = match Image::from_buffer(
        &texture.png,
        ImageType::Format(ImageFormat::Png),
        CompressedImageFormats::NONE,
        true,
        ImageSampler::nearest(),
        RenderAssetUsages::RENDER_WORLD,
    ) {
        Ok(image) => image,
        Err(error) => {
            error!("player model texture: {error}");
            return None;
        }
    };
    if image.texture_descriptor.format == TextureFormat::Rgba8UnormSrgb
        && let Some(data) = image.data.as_mut()
    {
        recolour_eyes(data, appearance.eye_colour);
    }
    Some(image)
}

fn spawn_player_model(
    mut commands: Commands,
    appearance: Res<PlayerAppearance>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let model = match load_bbmodel(PLAYER_MODEL) {
        Ok(model) => model,
        Err(error) => {
            error!("player model not loaded, playing without a body: {error}");
            return;
        }
    };
    let Some(clips) = ClipIds::find(&model) else {
        error!("player model has no {:?} animation, playing without a body", clips::IDLE);
        return;
    };
    let appearance = appearance.0;
    let texture = model_texture(&model, &appearance).map(|image| images.add(image));
    let material = |tint: Color| StandardMaterial {
        base_color: tint,
        base_color_texture: texture.clone(),
        perceptual_roughness: 0.9,
        reflectance: 0.2,
        ..default()
    };
    let clothes = materials.add(material(Color::WHITE));
    let [r, g, b] = appearance.skin_tone;
    let skin = materials.add(material(Color::srgb(r, g, b)));

    let [w, h, d] = appearance.race.proportions();
    let unit = PLAYER_HEIGHT / model.height().max(1.0);
    let scale = Vec3::new(w, h, d) * unit;

    let root = commands
        .spawn((Name::new("Player Model"), PlayerModel, Transform::from_scale(scale), Visibility::Hidden))
        .id();
    let mut bones = Vec::with_capacity(model.bones.len());
    for bone in &model.bones {
        let parent = bone.parent.map_or(root, |p| bones[p]);
        let [rx, ry, rz] = bone.rest_rotation.map(f32::to_radians);
        let transform = Transform::from_translation(Vec3::from_array(bone.offset_from_parent(&model.bones)))
            .with_rotation(Quat::from_euler(EulerRot::ZYX, rz, ry, rx));
        let mut entity = commands.spawn((
            Name::new(bone.name.clone()),
            CharacterBone,
            transform,
            Visibility::Inherited,
            ChildOf(parent),
        ));
        if !bone.mesh.is_empty() {
            let tinted = SKIN_BONES.contains(&bone.name.as_str());
            entity.insert((
                Mesh3d(meshes.add(bone_mesh(&bone.mesh))),
                MeshMaterial3d(if tinted { skin.clone() } else { clothes.clone() }),
            ));
        }
        bones.push(entity.id());
    }
    info!("player model: {} bones, {} animations", model.bones.len(), model.animations.len());
    commands.entity(root).insert(CharacterRig {
        animator: Animator::new(clips.idle, FADE_SECS),
        model,
        bones,
        clips,
        scale,
        last_feet: None,
        speed: 0.0,
        swings_seen: 0,
        one_shot: false,
    });
}

type PlayerState = (&'static Transform, &'static FirstPersonController, &'static PlayerBody);

fn animate_player_model(
    time: Res<Time>,
    (view, mode, spawn, swings): (Res<ViewMode>, Res<MovementMode>, Res<SpawnPoint>, Res<PlayerSwings>),
    player: Query<PlayerState, (Without<PlayerModel>, Without<CharacterBone>)>,
    mut rig: Query<(&mut CharacterRig, &mut Transform, &mut Visibility), With<PlayerModel>>,
    mut bone_transforms: Query<
        &mut Transform,
        (With<CharacterBone>, Without<PlayerModel>, Without<FirstPersonController>),
    >,
) {
    let (Ok((eye, controller, body)), Ok((mut rig, mut root, mut visibility))) =
        (player.single(), rig.single_mut())
    else {
        return;
    };
    let shown = *view == ViewMode::ThirdPerson && spawn.placed;
    visibility.set_if_neq(if shown { Visibility::Visible } else { Visibility::Hidden });

    let dt = time.delta_secs();
    let feet = eye.translation - Vec3::Y * EYE_HEIGHT;
    if let Some(last) = rig.last_feet
        && dt > 0.0
    {
        let moved = Vec2::new(feet.x - last.x, feet.z - last.z).length() / dt;
        // Teleports (respawn, save load) must not register as running.
        let moved = if moved > 40.0 { 0.0 } else { moved };
        rig.speed += (moved - rig.speed) * (dt * 12.0).min(1.0);
    }
    rig.last_feet = Some(feet);

    let rig = &mut *rig;
    if swings.0 != rig.swings_seen {
        rig.swings_seen = swings.0;
        rig.animator.play(rig.clips.swing, true);
        rig.one_shot = true;
    }
    let one_shot_running =
        rig.one_shot && !rig.model.animations[rig.animator.current()].finished(rig.animator.elapsed());
    if !one_shot_running {
        rig.one_shot = false;
        let state = Locomotion {
            speed: rig.speed,
            airborne: *mode == MovementMode::Walking && !body.on_ground && body.vertical_velocity.abs() > 0.5,
            crouching: body.crouching,
        };
        rig.animator.play(locomotion_clip(&rig.clips, state), false);
    }
    rig.animator.advance(dt);

    // Root: feet on the ground, facing the view direction.
    let lift = -rig.model.bounds_min[1] * rig.scale.y;
    *root = Transform::from_translation(feet + Vec3::Y * lift)
        .with_rotation(Quat::from_rotation_y(controller.yaw))
        .with_scale(rig.scale);
    if !shown {
        return;
    }
    let pose = rig.animator.pose(&rig.model.bones, &rig.model.animations);
    for (entity, [x, y, z]) in rig.bones.iter().zip(pose) {
        if let Ok(mut transform) = bone_transforms.get_mut(*entity) {
            transform.rotation = Quat::from_euler(EulerRot::ZYX, z, y, x);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rig_clips() -> ClipIds {
        let model = load_bbmodel(PLAYER_MODEL).expect("player model loads");
        ClipIds::find(&model).expect("idle clip")
    }

    #[test]
    fn locomotion_picks_the_expected_clip() {
        let clips = rig_clips();
        let state = |speed, airborne, crouching| Locomotion { speed, airborne, crouching };
        assert_eq!(locomotion_clip(&clips, state(0.0, false, false)), clips.idle);
        assert_eq!(locomotion_clip(&clips, state(5.0, false, false)), clips.walk);
        assert_eq!(locomotion_clip(&clips, state(9.0, false, false)), clips.run);
        assert_eq!(locomotion_clip(&clips, state(0.0, false, true)), clips.crouch_idle);
        assert_eq!(locomotion_clip(&clips, state(2.0, false, true)), clips.crouch_walk);
        assert_eq!(locomotion_clip(&clips, state(5.0, true, false)), clips.jump);
        // The model provides every clip, so none falls back to idle.
        let all = [clips.walk, clips.run, clips.crouch_idle, clips.crouch_walk, clips.jump, clips.swing];
        assert!(all.iter().all(|&c| c != clips.idle));
    }
}
