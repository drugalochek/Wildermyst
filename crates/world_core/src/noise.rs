//! Deterministic coherent noise for world generation.
//!
//! Lattice value noise with quintic interpolation, summed over octaves
//! (fractal Brownian motion). Built only on [`crate::hash`], so the same
//! seed produces bit-identical terrain on every platform and build.

use crate::hash::{hash2, hash3, mix64, unit_f32};

/// Quintic fade `6t⁵ − 15t⁴ + 10t³`: continuous first and second
/// derivatives, so terrain slopes have no visible lattice creases.
#[inline]
fn fade(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Lattice value in `[-1, 1)`.
#[inline]
fn lattice(seed: u64, x: i32, z: i32) -> f32 {
    unit_f32(hash2(seed, x, z)) * 2.0 - 1.0
}

/// 2D value noise in `[-1, 1]` with unit lattice spacing.
pub fn value_noise_2d(seed: u64, x: f32, z: f32) -> f32 {
    let (x0, z0) = (x.floor(), z.floor());
    let (ix, iz) = (x0 as i32, z0 as i32);
    let (tx, tz) = (fade(x - x0), fade(z - z0));
    let a = lerp(lattice(seed, ix, iz), lattice(seed, ix.wrapping_add(1), iz), tx);
    let b = lerp(
        lattice(seed, ix, iz.wrapping_add(1)),
        lattice(seed, ix.wrapping_add(1), iz.wrapping_add(1)),
        tx,
    );
    lerp(a, b, tz)
}

/// Smooth 3D value noise in `[-1, 1]` with unit lattice spacing (caves).
pub fn value_noise_3d(seed: u64, x: f32, y: f32, z: f32) -> f32 {
    let (x0, y0, z0) = (x.floor(), y.floor(), z.floor());
    let (ix, iy, iz) = (x0 as i32, y0 as i32, z0 as i32);
    let (tx, ty, tz) = (fade(x - x0), fade(y - y0), fade(z - z0));
    let at = |dx: i32, dy: i32, dz: i32| {
        unit_f32(hash3(seed, ix.wrapping_add(dx), iy.wrapping_add(dy), iz.wrapping_add(dz))) * 2.0 - 1.0
    };
    let plane = |dy: i32| {
        let a = lerp(at(0, dy, 0), at(1, dy, 0), tx);
        let b = lerp(at(0, dy, 1), at(1, dy, 1), tx);
        lerp(a, b, tz)
    };
    lerp(plane(0), plane(1), ty)
}

/// Fractal sum of [`value_noise_2d`] octaves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fbm {
    pub seed: u64,
    /// Number of octaves (at least 1).
    pub octaves: u32,
    /// Frequency of the first octave, in cycles per block.
    pub frequency: f32,
    /// Frequency multiplier per octave.
    pub lacunarity: f32,
    /// Amplitude multiplier per octave.
    pub gain: f32,
}

impl Fbm {
    /// Typical terrain settings: 4 octaves, lacunarity 2, gain 0.5.
    pub const fn new(seed: u64, frequency: f32) -> Self {
        Fbm { seed, octaves: 4, frequency, lacunarity: 2.0, gain: 0.5 }
    }

    pub const fn with_octaves(mut self, octaves: u32) -> Self {
        self.octaves = octaves;
        self
    }

    /// Normalized sample in `[-1, 1]`.
    pub fn sample(&self, x: f32, z: f32) -> f32 {
        let mut sum = 0.0;
        let mut norm = 0.0;
        let mut amplitude = 1.0;
        let mut frequency = self.frequency;
        for octave in 0..self.octaves.max(1) {
            // Every octave gets its own seed, so octaves do not line up.
            let seed = mix64(self.seed ^ u64::from(octave).wrapping_mul(0x9e37_79b9_7f4a_7c15));
            sum += amplitude * value_noise_2d(seed, x * frequency, z * frequency);
            norm += amplitude;
            amplitude *= self.gain;
            frequency *= self.lacunarity;
        }
        sum / norm
    }

    /// 3D variant of [`Fbm::sample`] (same octave seeds and weights).
    pub fn sample3(&self, x: f32, y: f32, z: f32) -> f32 {
        let mut sum = 0.0;
        let mut norm = 0.0;
        let mut amplitude = 1.0;
        let mut frequency = self.frequency;
        for octave in 0..self.octaves.max(1) {
            let seed = mix64(self.seed ^ u64::from(octave).wrapping_mul(0x9e37_79b9_7f4a_7c15));
            sum += amplitude * value_noise_3d(seed, x * frequency, y * frequency, z * frequency);
            norm += amplitude;
            amplitude *= self.gain;
            frequency *= self.lacunarity;
        }
        sum / norm
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_3d_is_smooth_bounded_and_varies_along_y() {
        let fbm = Fbm::new(9, 1.0 / 16.0).with_octaves(2);
        let mut prev = fbm.sample3(3.5, 0.0, -7.25);
        let (mut lo, mut hi) = (f32::MAX, f32::MIN);
        for i in 1..2000 {
            let y = i as f32 * 0.25;
            let v = fbm.sample3(3.5, y, -7.25);
            assert!((-1.0..=1.0).contains(&v));
            assert!((v - prev).abs() < 0.2, "jump at {y}");
            (lo, hi) = (lo.min(v), hi.max(v));
            prev = v;
        }
        assert!(hi - lo > 0.5, "too flat: {lo}..{hi}");
        assert_eq!(value_noise_3d(4, 1.0, 2.0, 3.0), value_noise_3d(4, 1.0, 2.0, 3.0));
    }

    #[test]
    fn noise_is_deterministic_and_seeded() {
        assert_eq!(value_noise_2d(3, 10.25, -7.5), value_noise_2d(3, 10.25, -7.5));
        assert_ne!(value_noise_2d(3, 10.25, -7.5), value_noise_2d(4, 10.25, -7.5));
    }

    #[test]
    fn noise_matches_lattice_at_integer_points_and_stays_in_range() {
        for i in -20..20 {
            let (x, z) = (i as f32, (i * 3) as f32);
            assert_eq!(value_noise_2d(9, x, z), lattice(9, i, i * 3));
        }
        let fbm = Fbm::new(1, 1.0 / 32.0);
        for i in 0..2000 {
            let (x, z) = (i as f32 * 0.73 - 700.0, i as f32 * -1.37 + 300.0);
            let v = value_noise_2d(1, x, z);
            assert!((-1.0..=1.0).contains(&v));
            assert!((-1.0..=1.0).contains(&fbm.sample(x, z)));
        }
    }

    #[test]
    fn noise_is_continuous() {
        // Neighbouring samples never jump: max slope of quintic value noise
        // is below 2 per lattice unit (1.875 × lattice range 2).
        let step = 0.01;
        let mut previous = value_noise_2d(5, -3.0, 0.4);
        let mut x = -3.0 + step;
        while x < 3.0 {
            let v = value_noise_2d(5, x, 0.4);
            assert!((v - previous).abs() < 4.0 * step, "jump at x = {x}");
            previous = v;
            x += step;
        }
    }

    #[test]
    fn fbm_has_variation() {
        let fbm = Fbm::new(77, 1.0 / 16.0).with_octaves(5);
        let samples: Vec<f32> = (0..256).map(|i| fbm.sample(i as f32, (i * 7 % 64) as f32)).collect();
        let min = samples.iter().copied().fold(f32::MAX, f32::min);
        let max = samples.iter().copied().fold(f32::MIN, f32::max);
        assert!(max - min > 0.5, "range {min}..{max}");
    }
}
