//! Deterministic, platform-independent integer hashing.
//!
//! Used wherever reproducible pseudo-randomness is needed (procedural
//! textures now, seed-based world generation later). Never depends on
//! `std`'s randomized hasher, so results are identical across runs,
//! platforms and builds — a requirement for "same seed → same world".

/// Finalizer from SplitMix64 — good avalanche, cheap.
#[inline]
pub const fn mix64(mut x: u64) -> u64 {
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

/// Hash of a 2D integer coordinate with a seed.
#[inline]
pub const fn hash2(seed: u64, x: i32, y: i32) -> u64 {
    mix64(seed ^ mix64(((x as u32 as u64) << 32) | (y as u32 as u64)))
}

/// Hash of a 3D integer coordinate with a seed.
#[inline]
pub const fn hash3(seed: u64, x: i32, y: i32, z: i32) -> u64 {
    mix64(hash2(seed, x, y) ^ mix64(z as u32 as u64 ^ 0x9e37_79b9_7f4a_7c15))
}

/// Maps a hash to a float in `[0, 1)`.
#[inline]
pub fn unit_f32(hash: u64) -> f32 {
    // Top 24 bits -> exact f32 mantissa range.
    (hash >> 40) as f32 / (1u64 << 24) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_splitmix64_reference() {
        // Pinned values: changing them changes every generated world/texture.
        // 0xe220a8397b1dcdaf is the first output of the reference SplitMix64 with seed 0.
        assert_eq!(mix64(0x9e37_79b9_7f4a_7c15), 0xe220_a839_7b1d_cdaf);
        assert_eq!(mix64(0), 0);
        assert_eq!(mix64(1), 0x5692_161d_100b_05e5);
    }

    #[test]
    fn inputs_are_distinguished() {
        assert_ne!(hash2(1, 0, 1), hash2(1, 1, 0));
        assert_ne!(hash2(1, -1, 0), hash2(1, 1, 0));
        assert_ne!(hash3(7, 1, 2, 3), hash3(8, 1, 2, 3));
        assert_ne!(hash3(7, 1, 2, 3), hash3(7, 1, 2, 4));
    }

    #[test]
    fn unit_range_and_rough_uniformity() {
        let mut sum = 0.0f64;
        let n = 10_000;
        for i in 0..n {
            let v = unit_f32(hash2(42, i, -i));
            assert!((0.0..1.0).contains(&v));
            sum += f64::from(v);
        }
        let mean = sum / f64::from(n);
        assert!((mean - 0.5).abs() < 0.02, "mean = {mean}");
    }
}
