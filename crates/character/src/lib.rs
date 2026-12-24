//! # character
//!
//! Engine-independent humanoid characters: a skeletal model loaded from
//! Blockbench `.bbmodel` files, keyframed bone animations with
//! cross-fading, and appearance data (race proportions, skin tone, eye
//! colour). The game crate turns a [`CharacterModel`] into Bevy entities
//! (one mesh per bone) and feeds poses from an [`Animator`] into their
//! transforms.

pub mod animation;
pub mod appearance;
pub mod bbmodel;
pub mod math;
pub mod model;

pub use animation::{Animation, Animator, Interpolation, Keyframe, Pose, Track, rest_pose, sample_pose};
pub use appearance::{Appearance, EYE_COLOURS, Race, SKIN_BONES, SKIN_TONES, recolour_eyes};
pub use bbmodel::{LoadError, decode_base64, load_bbmodel};
pub use model::{Bone, BoneMesh, CharacterModel, ModelTexture};

/// Names of the animation clips the player model must provide.
pub mod clips {
    pub const IDLE: &str = "Idle";
    pub const WALK: &str = "Walk";
    pub const RUN: &str = "Run";
    pub const CROUCH_IDLE: &str = "Crouch_Idle";
    pub const CROUCH_WALK: &str = "Crouch_Walk";
    pub const JUMP: &str = "Jump";
    pub const ATTACK_MELEE: &str = "Attack_Melee";
    pub const TOOL_SWING: &str = "Tool_Swing";
    pub const HIT_REACT: &str = "Hit_React";
    pub const DEATH_FALL: &str = "Death_Fall";
    pub const ALL: [&str; 10] =
        [IDLE, WALK, RUN, CROUCH_IDLE, CROUCH_WALK, JUMP, ATTACK_MELEE, TOOL_SWING, HIT_REACT, DEATH_FALL];
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{Mat3, Vec3};

    const PLAYER: &str = include_str!("../../../assets/models/player.bbmodel");

    fn player() -> CharacterModel {
        load_bbmodel(PLAYER).expect("player model loads")
    }

    #[test]
    fn player_model_has_skeleton_geometry_and_texture() {
        let model = player();
        for name in ["Pelvis_Lower", "Torso_Upper", "Head", "Arm_L_Forearm", "Leg_R_Shin"] {
            assert!(model.bone_index(name).is_some(), "missing bone {name}");
        }
        let head = &model.bones[model.bone_index("Head").unwrap()];
        assert_eq!(model.bones[head.parent.unwrap()].name, "Torso_Upper");
        // 12 boxes × 6 quads × 2 triangles.
        let triangles: usize = model.bones.iter().map(|b| b.mesh.triangle_count()).sum();
        assert_eq!(triangles, 144);
        for bone in &model.bones {
            let m = &bone.mesh;
            assert_eq!(m.positions.len(), m.normals.len());
            assert_eq!(m.positions.len(), m.uvs.len());
            assert!(m.indices.iter().all(|&i| (i as usize) < m.positions.len()));
            assert!(m.uvs.iter().flatten().all(|v| (0.0..=1.0).contains(v)));
        }
        let texture = model.texture.as_ref().expect("embedded texture");
        assert_eq!(&texture.png[..8], b"\x89PNG\r\n\x1a\n");
        // Humanoid proportions: about 43 units (2.7 blocks) tall, feet near 0.
        assert!((40.0..46.0).contains(&model.height()), "height {}", model.height());
    }

    #[test]
    fn faces_point_outwards_with_counter_clockwise_winding() {
        for bone in &player().bones {
            let m = &bone.mesh;
            for tri in m.indices.as_chunks::<3>().0 {
                let [a, b, c] = [0, 1, 2].map(|k| m.positions[tri[k] as usize]);
                let n = math::cross(math::sub(b, a), math::sub(c, a));
                assert!(math::dot(n, m.normals[tri[0] as usize]) > 0.0, "inward triangle in {}", bone.name);
            }
        }
    }

    #[test]
    fn face_texture_is_on_the_front_minus_z() {
        // The head face with the eyes must look along -Z (the camera's forward).
        let model = player();
        let head = &model.bones[model.bone_index("Head").unwrap()].mesh;
        let front: Vec<usize> = (0..head.normals.len()).filter(|&i| head.normals[i][2] < -0.9).collect();
        assert_eq!(front.len(), 4);
        // Eye pixels sit in the UV rectangle u 18..26 / v 0..8 (of 64).
        assert!(front.iter().all(|&i| head.uvs[i][0] >= 18.0 / 64.0 - 1e-4));
    }

    #[test]
    fn all_player_clips_exist_and_sample() {
        let model = player();
        for clip in clips::ALL {
            let index = model.animation_index(clip).unwrap_or_else(|| panic!("missing clip {clip}"));
            let animation = &model.animations[index];
            for step in 0..=20 {
                let pose = sample_pose(&model.bones, animation, animation.length * step as f32 / 20.0);
                assert!(pose.iter().flatten().all(|v| v.is_finite()));
            }
        }
        assert!(model.animations[model.animation_index(clips::WALK).unwrap()].looping);
        assert!(!model.animations[model.animation_index(clips::JUMP).unwrap()].looping);
    }

    /// Model-space position of the knee (shin pivot) under `pose`.
    fn knee(model: &CharacterModel, pose: &Pose) -> Vec3 {
        let shin = model.bone_index("Leg_R_Shin").unwrap();
        // Walk up the chain: p = pivot_parent + R_parent * (p_child - pivot_parent).
        let mut point = model.bones[shin].pivot;
        let mut bone = model.bones[shin].parent;
        while let Some(index) = bone {
            let b = &model.bones[index];
            let r = pose[index].map(f32::to_degrees);
            point = math::add(b.pivot, Mat3::from_euler_zyx_degrees(r).apply(math::sub(point, b.pivot)));
            bone = b.parent;
        }
        point
    }

    #[test]
    fn crouching_bends_the_knees_forward() {
        // Checks the Blockbench animation sign convention against the model's
        // front: in a crouch the knees must move towards -Z.
        let model = player();
        let crouch = &model.animations[model.animation_index(clips::CROUCH_IDLE).unwrap()];
        let rest = knee(&model, &rest_pose(&model.bones));
        let bent = knee(&model, &sample_pose(&model.bones, crouch, 0.0));
        assert!(bent[2] < rest[2] - 3.0, "knee z {} -> {}", rest[2], bent[2]);
    }
}
