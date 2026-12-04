//! Renderer-independent day/night model: where the sun and moon are and
//! what the sky, fog and lighting look like at a given time of day.
//!
//! Time of day is a fraction in `0.0..1.0`: 0 is midnight, 0.25 sunrise,
//! 0.5 noon and 0.75 sunset. The sun travels from east (+X) over the sky to
//! west (−X), tilted slightly towards +Z; the moon is always opposite.
//!
//! The scene has a single directional light. It follows the sun by day and
//! the moon by night; both intensities fade to zero at the horizon, so the
//! switch between them is invisible. Colours are sRGB triples.

use std::f32::consts::TAU;

/// Illuminance of the noon sun, lux.
pub const SUN_LUX: f32 = 20_000.0;
/// Illuminance of the moon, lux (far brighter than reality: nights stay
/// playable and glowing blocks still stand out).
pub const MOON_LUX: f32 = 1_400.0;
/// Ambient light brightness by day and by night.
pub const DAY_AMBIENT: f32 = 450.0;
pub const NIGHT_AMBIENT: f32 = 70.0;
/// Real seconds of one full day.
pub const DEFAULT_DAY_LENGTH_SECS: f32 = 20.0 * 60.0;
/// Time of day of a new world: early morning.
pub const NEW_WORLD_TIME: f32 = 0.3;

const DAY_SKY: [f32; 3] = [0.63, 0.79, 0.95];
const SUNSET_SKY: [f32; 3] = [0.93, 0.57, 0.40];
const NIGHT_SKY: [f32; 3] = [0.035, 0.05, 0.11];
const NOON_LIGHT: [f32; 3] = [1.0, 0.95, 0.86];
const LOW_SUN_LIGHT: [f32; 3] = [1.0, 0.62, 0.38];
const MOON_LIGHT: [f32; 3] = [0.62, 0.72, 1.0];
const DAY_AMBIENT_COLOR: [f32; 3] = [0.72, 0.8, 1.0];
const NIGHT_AMBIENT_COLOR: [f32; 3] = [0.42, 0.52, 1.0];
/// Tilt of the sun's path towards +Z (keeps noon shadows readable).
const SUN_PATH_TILT: f32 = 0.35;

/// Lighting of the scene at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkyState {
    /// Unit vector pointing towards the sun.
    pub sun_direction: [f32; 3],
    /// Unit vector pointing towards the light source (sun or moon); never
    /// below the horizon while the light is on.
    pub light_direction: [f32; 3],
    /// Directional light illuminance, lux.
    pub light_illuminance: f32,
    pub light_color: [f32; 3],
    pub ambient_color: [f32; 3],
    pub ambient_brightness: f32,
    /// Sky (clear) colour; fog uses it too.
    pub sky_color: [f32; 3],
    /// Fog in-scattering colour when looking towards the light (rgb + strength).
    pub fog_glow: [f32; 4],
}

impl SkyState {
    /// Height of the sun above the horizon, `-1..1`.
    pub fn sun_height(&self) -> f32 {
        self.sun_direction[1]
    }

    /// Whether it is (mostly) night.
    pub fn is_night(&self) -> bool {
        self.sun_height() < -0.05
    }
}

/// Moves `time_of_day` forward by `dt` seconds of a `day_length` second day.
pub fn advance_time(time_of_day: f32, dt: f32, day_length: f32) -> f32 {
    if day_length <= 0.0 {
        return time_of_day.rem_euclid(1.0);
    }
    (time_of_day + dt / day_length).rem_euclid(1.0)
}

/// Unit vector towards the sun at `time_of_day`.
pub fn sun_direction(time_of_day: f32) -> [f32; 3] {
    let angle = TAU * (time_of_day - 0.25);
    normalize([angle.cos(), angle.sin(), SUN_PATH_TILT])
}

/// The sky at `time_of_day`.
pub fn sky_at(time_of_day: f32) -> SkyState {
    let sun = sun_direction(time_of_day.rem_euclid(1.0));
    let h = sun[1];
    let day = smoothstep(0.0, 0.25, h);
    let moon = smoothstep(0.0, 0.2, -h);

    let sky_color = if h >= 0.0 {
        lerp3(SUNSET_SKY, DAY_SKY, smoothstep(0.0, 0.3, h))
    } else {
        lerp3(NIGHT_SKY, SUNSET_SKY, smoothstep(-0.25, 0.0, h))
    };
    let (light_direction, light_illuminance, light_color) = if h >= 0.0 {
        (sun, SUN_LUX * day, lerp3(LOW_SUN_LIGHT, NOON_LIGHT, smoothstep(0.0, 0.35, h)))
    } else {
        ([-sun[0], -sun[1], -sun[2]], MOON_LUX * moon, MOON_LIGHT)
    };
    let ambient = smoothstep(-0.2, 0.25, h);
    let low_sun = 1.0 - smoothstep(0.05, 0.4, h.abs());
    let fog_glow = if h >= 0.0 {
        let c = lerp3([1.0, 0.88, 0.66], [1.0, 0.6, 0.35], low_sun);
        [c[0], c[1], c[2], 0.55 + 0.3 * low_sun]
    } else {
        [0.6, 0.7, 1.0, 0.12]
    };
    SkyState {
        sun_direction: sun,
        light_direction,
        light_illuminance,
        light_color,
        ambient_color: lerp3(NIGHT_AMBIENT_COLOR, DAY_AMBIENT_COLOR, ambient),
        ambient_brightness: NIGHT_AMBIENT + (DAY_AMBIENT - NIGHT_AMBIENT) * ambient,
        sky_color,
        fog_glow,
    }
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let length = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    [v[0] / length, v[1] / length, v[2] / length]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sun_rises_in_the_east_and_peaks_at_noon() {
        let rise = sun_direction(0.25);
        assert!(rise[0] > 0.9 && rise[1].abs() < 1e-5, "{rise:?}");
        assert!(sun_direction(0.5)[1] > 0.9);
        assert!(sun_direction(0.75)[0] < -0.9);
        assert!(sun_direction(0.0)[1] < -0.9);
        let noon = sky_at(0.5);
        let midnight = sky_at(0.0);
        assert!(!noon.is_night() && midnight.is_night());
        assert!((noon.light_illuminance - SUN_LUX).abs() < 1.0);
        assert!((midnight.light_illuminance - MOON_LUX).abs() < 1.0);
        assert!(noon.ambient_brightness > midnight.ambient_brightness);
        assert!(noon.sky_color[2] > 3.0 * midnight.sky_color[2]);
    }

    #[test]
    fn light_never_comes_from_below_and_changes_smoothly() {
        let steps = 5000;
        let mut previous = sky_at(0.0);
        for i in 1..=steps {
            let t = i as f32 / steps as f32;
            let sky = sky_at(t);
            if sky.light_illuminance > 0.0 {
                assert!(sky.light_direction[1] >= -1e-6, "t = {t}: {:?}", sky.light_direction);
            }
            let jump = (sky.light_illuminance - previous.light_illuminance).abs();
            assert!(jump < SUN_LUX * 0.01, "t = {t}: illuminance jumps by {jump}");
            for c in 0..3 {
                assert!((sky.sky_color[c] - previous.sky_color[c]).abs() < 0.02, "t = {t}: sky colour jumps");
            }
            assert!((sky.ambient_brightness - previous.ambient_brightness).abs() < 5.0);
            previous = sky;
        }
        // At the horizon both lights are off, so switching sun ↔ moon is invisible.
        assert!(sky_at(0.25).light_illuminance < 1.0);
        assert!(sky_at(0.75).light_illuminance < 1.0);
    }

    #[test]
    fn time_advances_and_wraps() {
        assert!((advance_time(0.5, 60.0, 1200.0) - 0.55).abs() < 1e-6);
        assert!((advance_time(0.99, 24.0, 1200.0) - 0.01).abs() < 1e-5);
        assert_eq!(advance_time(1.5, 1.0, 0.0), 0.5);
        assert!(sky_at(NEW_WORLD_TIME).sun_height() > 0.2, "new worlds start in daylight");
    }
}
