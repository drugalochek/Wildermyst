//! Keyframed bone rotations and an animator with cross-fading.
//!
//! Values are stored as authored in Blockbench (Euler degrees). Sampling
//! returns rotations already converted to the renderer convention: radians,
//! Euler order ZYX (`Rz · Ry · Rx`), with Blockbench's animation sign flips
//! applied (an animated rotation `(x, y, z)` turns the bone by `(-x, -y, z)`).

use crate::math::Vec3;
use crate::model::Bone;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interpolation {
    Linear,
    /// Catmull-Rom spline through the neighbouring keyframes (Blockbench
    /// "smooth").
    CatmullRom,
    /// Holds the value until the next keyframe.
    Step,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Keyframe {
    pub time: f32,
    /// Degrees, as authored.
    pub value: Vec3,
    pub interpolation: Interpolation,
}

/// Keyframes of one channel, sorted by time.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    pub keyframes: Vec<Keyframe>,
}

impl Track {
    pub fn new(mut keyframes: Vec<Keyframe>) -> Self {
        keyframes.sort_by(|a, b| a.time.total_cmp(&b.time));
        Track { keyframes }
    }

    /// Value at `time` (seconds); before the first / after the last
    /// keyframe the nearest keyframe is held.
    pub fn sample(&self, time: f32) -> Option<Vec3> {
        let keys = &self.keyframes;
        let first = keys.first()?;
        if keys.len() == 1 || time <= first.time {
            return Some(first.value);
        }
        let last = keys[keys.len() - 1];
        if time >= last.time {
            return Some(last.value);
        }
        let next = keys.iter().position(|k| k.time > time).unwrap_or(keys.len() - 1);
        let (a, b) = (keys[next - 1], keys[next]);
        let span = b.time - a.time;
        let t = if span > 0.0 { (time - a.time) / span } else { 1.0 };
        let interpolation = if b.interpolation == Interpolation::CatmullRom {
            Interpolation::CatmullRom
        } else {
            a.interpolation
        };
        Some(match interpolation {
            Interpolation::Step => a.value,
            Interpolation::Linear => lerp3(a.value, b.value, t),
            Interpolation::CatmullRom => {
                let before = if next >= 2 { keys[next - 2].value } else { a.value };
                let after = keys.get(next + 1).map_or(b.value, |k| k.value);
                std::array::from_fn(|i| catmull_rom(before[i], a.value[i], b.value[i], after[i], t))
            }
        })
    }
}

fn lerp3(a: Vec3, b: Vec3, t: f32) -> Vec3 {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

fn catmull_rom(p0: f32, p1: f32, p2: f32, p3: f32, t: f32) -> f32 {
    let t2 = t * t;
    let t3 = t2 * t;
    0.5 * (2.0 * p1
        + (p2 - p0) * t
        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
        + (3.0 * p1 - p0 - 3.0 * p2 + p3) * t3)
}

/// One named animation clip.
#[derive(Clone, Debug, PartialEq)]
pub struct Animation {
    pub name: String,
    /// Seconds.
    pub length: f32,
    pub looping: bool,
    /// Rotation track per bone (same indexing as `CharacterModel::bones`).
    pub rotations: Vec<Option<Track>>,
}

impl Animation {
    /// Clip-local time for `elapsed` seconds since the clip started.
    pub fn local_time(&self, elapsed: f32) -> f32 {
        if self.length <= 0.0 {
            0.0
        } else if self.looping {
            elapsed.rem_euclid(self.length)
        } else {
            elapsed.clamp(0.0, self.length)
        }
    }

    pub fn finished(&self, elapsed: f32) -> bool {
        !self.looping && elapsed >= self.length
    }

    /// Animated rotation offset of `bone` in Blockbench degrees (zero when
    /// the clip does not animate it).
    fn offset_degrees(&self, bone: usize, elapsed: f32) -> Vec3 {
        let time = self.local_time(elapsed);
        self.rotations.get(bone).and_then(|t| t.as_ref()).and_then(|t| t.sample(time)).unwrap_or([0.0; 3])
    }
}

/// Final bone rotations (radians, Euler ZYX components `[x, y, z]`).
pub type Pose = Vec<Vec3>;

/// Rest pose of `bones`.
pub fn rest_pose(bones: &[Bone]) -> Pose {
    bones.iter().map(|b| b.rest_rotation.map(f32::to_radians)).collect()
}

/// Pose of `animation` at `elapsed` seconds.
pub fn sample_pose(bones: &[Bone], animation: &Animation, elapsed: f32) -> Pose {
    bones
        .iter()
        .enumerate()
        .map(|(index, bone)| {
            let [dx, dy, dz] = animation.offset_degrees(index, elapsed);
            let [rx, ry, rz] = bone.rest_rotation;
            [(rx - dx).to_radians(), (ry - dy).to_radians(), (rz + dz).to_radians()]
        })
        .collect()
}

/// Plays clips and cross-fades between them.
#[derive(Clone, Debug, PartialEq)]
pub struct Animator {
    current: usize,
    elapsed: f32,
    previous: Option<(usize, f32)>,
    /// Progress of the cross-fade, `0..=1`.
    blend: f32,
    fade_secs: f32,
}

impl Animator {
    pub fn new(clip: usize, fade_secs: f32) -> Self {
        Animator { current: clip, elapsed: 0.0, previous: None, blend: 1.0, fade_secs }
    }

    pub fn current(&self) -> usize {
        self.current
    }

    /// Seconds since the current clip started.
    pub fn elapsed(&self) -> f32 {
        self.elapsed
    }

    /// Switches to `clip` (no-op if it is already playing, unless
    /// `restart`), cross-fading from the current pose.
    pub fn play(&mut self, clip: usize, restart: bool) {
        if clip == self.current && !restart {
            return;
        }
        self.previous = Some((self.current, self.elapsed));
        self.current = clip;
        self.elapsed = 0.0;
        self.blend = if self.fade_secs > 0.0 { 0.0 } else { 1.0 };
    }

    pub fn advance(&mut self, dt: f32) {
        self.elapsed += dt;
        if let Some((_, elapsed)) = &mut self.previous {
            *elapsed += dt;
        }
        if self.blend < 1.0 {
            self.blend = (self.blend + dt / self.fade_secs).min(1.0);
        }
        if self.blend >= 1.0 {
            self.previous = None;
        }
    }

    pub fn pose(&self, bones: &[Bone], animations: &[Animation]) -> Pose {
        let Some(current) = animations.get(self.current) else {
            return rest_pose(bones);
        };
        let to = sample_pose(bones, current, self.elapsed);
        match self.previous.and_then(|(clip, elapsed)| Some((animations.get(clip)?, elapsed))) {
            Some((from_clip, elapsed)) if self.blend < 1.0 => {
                let from = sample_pose(bones, from_clip, elapsed);
                // Smoothstep easing hides the start/end of the fade.
                let t = self.blend * self.blend * (3.0 - 2.0 * self.blend);
                from.iter().zip(&to).map(|(a, b)| lerp3(*a, *b, t)).collect()
            }
            _ => to,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(time: f32, x: f32, interpolation: Interpolation) -> Keyframe {
        Keyframe { time, value: [x, 0.0, 0.0], interpolation }
    }

    #[test]
    fn linear_and_step_interpolation() {
        let track =
            Track::new(vec![key(1.0, 10.0, Interpolation::Linear), key(0.0, 0.0, Interpolation::Linear)]);
        assert_eq!(track.sample(-1.0), Some([0.0; 3]));
        assert_eq!(track.sample(0.5), Some([5.0, 0.0, 0.0]));
        assert_eq!(track.sample(2.0), Some([10.0, 0.0, 0.0]));
        let step = Track::new(vec![key(0.0, 0.0, Interpolation::Step), key(1.0, 10.0, Interpolation::Step)]);
        assert_eq!(step.sample(0.9), Some([0.0; 3]));
    }

    #[test]
    fn catmull_rom_passes_through_keys_and_is_smooth() {
        let keys = [0.0, 20.0, 0.0, -20.0, 0.0];
        let track = Track::new(
            keys.iter().enumerate().map(|(i, &x)| key(i as f32, x, Interpolation::CatmullRom)).collect(),
        );
        for (i, &x) in keys.iter().enumerate() {
            assert!((track.sample(i as f32).unwrap()[0] - x).abs() < 1e-4);
        }
        // Overshoots slightly past the peak neighbourhood, never jumps.
        let mut previous = track.sample(0.0).unwrap()[0];
        for step in 1..=400 {
            let value = track.sample(step as f32 / 100.0).unwrap()[0];
            assert!((value - previous).abs() < 1.0, "jump at {step}");
            previous = value;
        }
    }

    #[test]
    fn looping_and_one_shot_time() {
        let clip = |looping| Animation { name: "a".into(), length: 2.0, looping, rotations: vec![] };
        assert!((clip(true).local_time(5.0) - 1.0).abs() < 1e-6);
        assert_eq!(clip(false).local_time(5.0), 2.0);
        assert!(clip(false).finished(2.0));
        assert!(!clip(true).finished(100.0));
    }

    #[test]
    fn animator_cross_fades_between_clips() {
        let bone = Bone {
            name: "b".into(),
            parent: None,
            pivot: [0.0; 3],
            rest_rotation: [0.0; 3],
            mesh: Default::default(),
        };
        let constant = |x: f32| Animation {
            name: format!("{x}"),
            length: 1.0,
            looping: true,
            rotations: vec![Some(Track::new(vec![key(0.0, x, Interpolation::Linear)]))],
        };
        let clips = [constant(0.0), constant(-90.0)];
        let bones = [bone];
        let mut animator = Animator::new(0, 0.2);
        animator.play(1, false);
        let start = animator.pose(&bones, &clips)[0][0];
        animator.advance(0.1);
        let middle = animator.pose(&bones, &clips)[0][0];
        animator.advance(0.2);
        let end = animator.pose(&bones, &clips)[0][0];
        // Blockbench sign convention: authored -90° on X turns the bone by +90°.
        assert!(start.abs() < 1e-6);
        assert!((middle - 45f32.to_radians()).abs() < 1e-3);
        assert!((end - 90f32.to_radians()).abs() < 1e-6);
    }
}
