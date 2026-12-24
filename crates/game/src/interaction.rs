//! Looking at, breaking and placing blocks.
//!
//! Every frame a ray is cast from the camera ([`REACH`] blocks) and the
//! targeted block is outlined by a translucent box. Input systems (mouse
//! here, touch in `crate::touch`) only *request* actions through
//! [`BlockActions`]; [`apply_block_actions`] performs them on the world.
//!
//! Water is ignored by the ray; plants, water and air can be built over,
//! and breaking a block also breaks the plant standing on it.

use bevy::prelude::*;
use bevy::window::{CursorOptions, PrimaryWindow};
use world_core::{BlockId, BlockPos, BlockShape, CellBox, RaycastHit, raycast};

use crate::blocks::{Blocks, PrototypeBlocks};
use crate::player::{FirstPersonController, cursor_captured, player_aabb, toggle_cursor_grab};
use crate::world::VoxelWorld;

/// How far the player can reach, in blocks.
pub const REACH: f32 = 6.0;

/// Block under the crosshair (screen centre), if any.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct BlockTarget(pub Option<RaycastHit>);

/// Pending block actions requested by input this frame.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct BlockActions {
    pub break_block: bool,
    pub place_block: bool,
}

/// Counts block actions actually performed (break or place); the
/// character animation plays a tool swing whenever it changes.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlayerSwings(pub u32);

/// Block placed by the place action; keys 1–9 and 0 select it on desktop.
#[derive(Resource, Clone, Copy, Debug)]
pub struct SelectedBlock(pub BlockId);

/// Marks the translucent target outline.
#[derive(Component)]
struct TargetOutline;

pub struct InteractionPlugin;

impl Plugin for InteractionPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<BlockTarget>()
            .init_resource::<BlockActions>()
            .init_resource::<PlayerSwings>()
            .add_systems(Startup, (select_default_block, spawn_target_outline))
            .add_systems(
                Update,
                (
                    mouse_block_actions.before(toggle_cursor_grab),
                    (update_block_target, apply_block_actions, update_target_outline).chain(),
                ),
            );
    }
}

/// Whether a block may be placed at `position` without trapping the player.
pub fn can_place_at(position: BlockPos, shape: CellBox, player_eye: Vec3) -> bool {
    !world_core::Aabb::of_cell(position, shape).intersects(&player_aabb(player_eye))
}

fn select_default_block(mut commands: Commands, ids: Res<PrototypeBlocks>) {
    commands.insert_resource(SelectedBlock(ids.hotbar()[0]));
}

fn spawn_target_outline(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        Name::new("Block Target Outline"),
        TargetOutline,
        Mesh3d(meshes.add(Cuboid::new(1.0, 1.0, 1.0))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgba(1.0, 1.0, 1.0, 0.18),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            ..default()
        })),
        Transform::IDENTITY,
        Visibility::Hidden,
    ));
}

/// Desktop: left click breaks, right click places (only while the mouse is
/// captured, so the click that captures it does not break a block).
fn mouse_block_actions(
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    cursor: Query<&CursorOptions, With<PrimaryWindow>>,
    ids: Res<PrototypeBlocks>,
    mut actions: ResMut<BlockActions>,
    mut selected: Option<ResMut<SelectedBlock>>,
) {
    if let Some(selected) = selected.as_mut() {
        const KEYS: [KeyCode; 10] = [
            KeyCode::Digit1,
            KeyCode::Digit2,
            KeyCode::Digit3,
            KeyCode::Digit4,
            KeyCode::Digit5,
            KeyCode::Digit6,
            KeyCode::Digit7,
            KeyCode::Digit8,
            KeyCode::Digit9,
            KeyCode::Digit0,
        ];
        for (key, block) in KEYS.into_iter().zip(ids.hotbar()) {
            if keys.just_pressed(key) {
                selected.0 = block;
            }
        }
    }
    if !cursor_captured(&cursor) {
        return;
    }
    actions.break_block |= mouse.just_pressed(MouseButton::Left);
    actions.place_block |= mouse.just_pressed(MouseButton::Right);
}

fn update_block_target(
    world: Res<VoxelWorld>,
    blocks: Res<Blocks>,
    camera: Query<&Transform, With<FirstPersonController>>,
    mut target: ResMut<BlockTarget>,
) {
    target.0 = camera.single().ok().and_then(|transform| {
        let forward = transform.forward();
        raycast(transform.translation.to_array(), forward.to_array(), REACH, |position| {
            world.chunks().target_box_at(&blocks.0, position)
        })
    });
}

pub(crate) fn apply_block_actions(
    mut actions: ResMut<BlockActions>,
    mut world: ResMut<VoxelWorld>,
    mut target: ResMut<BlockTarget>,
    blocks: Res<Blocks>,
    selected: Option<Res<SelectedBlock>>,
    camera: Query<&Transform, With<FirstPersonController>>,
    mut swings: ResMut<PlayerSwings>,
) {
    let requested = std::mem::take(&mut *actions);
    let Some(hit) = target.0 else {
        return;
    };
    let definition_at =
        |world: &VoxelWorld, p: BlockPos| world.chunks().block_at(p).map(|id| blocks.0.get_or_air(id));
    if requested.break_block || requested.place_block {
        swings.0 = swings.0.wrapping_add(1);
    }
    if requested.break_block {
        world.set_block(hit.block, BlockId::AIR);
        // A plant cannot float: it goes with the block below it.
        let above = BlockPos::new(hit.block.x, hit.block.y + 1, hit.block.z);
        if definition_at(&world, above).is_some_and(|d| d.shape == BlockShape::Cross) {
            world.set_block(above, BlockId::AIR);
        }
        target.0 = None;
    } else if requested.place_block {
        let (Some(selected), Ok(camera)) = (selected, camera.single()) else {
            return;
        };
        // Building onto a plant replaces the plant itself.
        let replace_target = definition_at(&world, hit.block).is_some_and(|d| d.is_replaceable());
        let Some(position) = (if replace_target { Some(hit.block) } else { hit.place_position() }) else {
            return;
        };
        let occupied = definition_at(&world, position).is_some_and(|d| !d.is_replaceable());
        let Some(shape) = blocks.0.get_or_air(selected.0).shape.cell_box() else {
            return;
        };
        if !occupied && can_place_at(position, shape, camera.translation) {
            world.set_block(position, selected.0);
        }
    }
}

fn update_target_outline(
    target: Res<BlockTarget>,
    world: Res<VoxelWorld>,
    blocks: Res<Blocks>,
    mut outline: Query<(&mut Transform, &mut Visibility), With<TargetOutline>>,
) {
    let Ok((mut transform, mut visibility)) = outline.single_mut() else {
        return;
    };
    let shape =
        target.0.and_then(|hit| Some((hit.block, world.chunks().target_box_at(&blocks.0, hit.block)?)));
    match shape {
        Some((block, shape)) => {
            // Slightly larger than the shape to avoid z-fighting with its faces.
            let size = Vec3::from_array(shape.max) - Vec3::from_array(shape.min) + Vec3::splat(0.01);
            let centre = Vec3::new(block.x as f32, block.y as f32, block.z as f32)
                + (Vec3::from_array(shape.min) + Vec3::from_array(shape.max)) * 0.5;
            *transform = Transform::from_translation(centre).with_scale(size);
            *visibility = Visibility::Visible;
        }
        None => *visibility = Visibility::Hidden,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::EYE_HEIGHT;

    #[test]
    fn cannot_place_blocks_inside_the_player() {
        let eye = Vec3::new(0.5, EYE_HEIGHT, 0.5); // feet at y = 0 in cell (0, 0, 0)
        assert!(!can_place_at(BlockPos::new(0, 0, 0), CellBox::UNIT, eye));
        assert!(!can_place_at(BlockPos::new(0, 1, 0), CellBox::UNIT, eye));
        assert!(can_place_at(BlockPos::new(0, 2, 0), CellBox::UNIT, eye));
        assert!(can_place_at(BlockPos::new(0, -1, 0), CellBox::UNIT, eye));
        assert!(can_place_at(BlockPos::new(1, 0, 0), CellBox::UNIT, eye));
    }
}
