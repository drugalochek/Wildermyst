//! Character customisation: race proportions, skin tone and eye colour.
//!
//! Groundwork for the character creator: the data and the pure functions
//! that apply it. The game currently uses the default human appearance;
//! a creation screen will edit an [`Appearance`] and store it in the save.

/// Playable races. Each race changes body proportions; race-specific
/// meshes, abilities and lore come later.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Race {
    #[default]
    Human,
    /// Tall and slender forest folk.
    Elf,
    /// Short, broad mountain folk.
    Dwarf,
}

impl Race {
    pub const ALL: [Race; 3] = [Race::Human, Race::Elf, Race::Dwarf];

    /// Body scale multipliers `[width, height, depth]` relative to a human.
    pub fn proportions(self) -> [f32; 3] {
        match self {
            Race::Human => [1.0, 1.0, 1.0],
            Race::Elf => [0.94, 1.06, 0.94],
            Race::Dwarf => [1.18, 0.8, 1.12],
        }
    }
}

/// Linear RGB colour, components in `0..=1`.
pub type Rgb = [f32; 3];

/// Preset skin tones from light to dark (sRGB).
pub const SKIN_TONES: [Rgb; 6] = [
    [0.98, 0.86, 0.76],
    [0.93, 0.76, 0.62],
    [0.80, 0.62, 0.47],
    [0.64, 0.46, 0.33],
    [0.45, 0.31, 0.22],
    [0.30, 0.20, 0.15],
];

/// Preset eye colours (sRGB): brown, hazel, green, blue, grey, amber.
pub const EYE_COLOURS: [Rgb; 6] = [
    [0.33, 0.20, 0.10],
    [0.50, 0.38, 0.18],
    [0.25, 0.50, 0.25],
    [0.25, 0.45, 0.80],
    [0.50, 0.55, 0.58],
    [0.85, 0.60, 0.15],
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Appearance {
    pub race: Race,
    /// Multiplies the texture of skin-covered bones (sRGB).
    pub skin_tone: Rgb,
    /// Replaces the eye pixels of the texture (sRGB).
    pub eye_colour: Rgb,
}

impl Default for Appearance {
    fn default() -> Self {
        Appearance { race: Race::Human, skin_tone: SKIN_TONES[1], eye_colour: EYE_COLOURS[0] }
    }
}

/// Bones whose texture is (mostly) bare skin and gets the skin tone.
pub const SKIN_BONES: [&str; 3] = ["Head", "Arm_L_Forearm", "Arm_R_Forearm"];

/// Texture pixels this dark (sum of RGB bytes) are the eyes. Model textures
/// mark the pupils with near-black pixels; nothing else may be that dark.
pub const EYE_MARKER_MAX_SUM: u32 = 60;

/// Recolours the eye-marker pixels of an RGBA8 image; returns how many
/// pixels were changed.
pub fn recolour_eyes(rgba: &mut [u8], eye: Rgb) -> usize {
    let target = eye.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
    let mut changed = 0;
    for pixel in rgba.as_chunks_mut::<4>().0 {
        let sum = pixel[0] as u32 + pixel[1] as u32 + pixel[2] as u32;
        if pixel[3] > 0 && sum <= EYE_MARKER_MAX_SUM {
            pixel[..3].copy_from_slice(&target);
            changed += 1;
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn races_differ_in_height() {
        assert!(Race::Elf.proportions()[1] > Race::Human.proportions()[1]);
        assert!(Race::Dwarf.proportions()[1] < Race::Human.proportions()[1]);
        assert!(Race::Dwarf.proportions()[0] > Race::Human.proportions()[0]);
    }

    #[test]
    fn only_dark_opaque_pixels_are_recoloured() {
        let mut image = vec![0, 0, 0, 255, 10, 10, 10, 0, 200, 150, 120, 255, 20, 20, 15, 255];
        assert_eq!(recolour_eyes(&mut image, [0.0, 0.0, 1.0]), 2);
        assert_eq!(&image[0..4], &[0, 0, 255, 255]);
        assert_eq!(&image[4..8], &[10, 10, 10, 0]); // transparent: untouched
        assert_eq!(&image[8..12], &[200, 150, 120, 255]);
        assert_eq!(&image[12..16], &[0, 0, 255, 255]);
    }
}
