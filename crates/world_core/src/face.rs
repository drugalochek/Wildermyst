//! Block faces (the six axis-aligned sides of a voxel cell) and face masks.
//!
//! Coordinate convention used across Wildermyst (matches Bevy):
//! right-handed, **+Y is up**, -Z is "forward/north" for a default camera.

/// One of the six sides of a voxel cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum BlockFace {
    PosX = 0,
    NegX = 1,
    PosY = 2,
    NegY = 3,
    PosZ = 4,
    NegZ = 5,
}

impl BlockFace {
    /// All faces in index order.
    pub const ALL: [BlockFace; 6] = [
        BlockFace::PosX,
        BlockFace::NegX,
        BlockFace::PosY,
        BlockFace::NegY,
        BlockFace::PosZ,
        BlockFace::NegZ,
    ];

    /// Stable index in `0..6`, usable for per-face arrays.
    #[inline]
    pub const fn index(self) -> usize {
        self as usize
    }

    /// Integer outward normal, also the offset to the neighbouring cell.
    #[inline]
    pub const fn normal(self) -> [i32; 3] {
        match self {
            BlockFace::PosX => [1, 0, 0],
            BlockFace::NegX => [-1, 0, 0],
            BlockFace::PosY => [0, 1, 0],
            BlockFace::NegY => [0, -1, 0],
            BlockFace::PosZ => [0, 0, 1],
            BlockFace::NegZ => [0, 0, -1],
        }
    }

    /// Outward normal as floats (for mesh data).
    #[inline]
    pub const fn normal_f32(self) -> [f32; 3] {
        let [x, y, z] = self.normal();
        [x as f32, y as f32, z as f32]
    }

    /// The face on the opposite side of the cell.
    #[inline]
    pub const fn opposite(self) -> BlockFace {
        match self {
            BlockFace::PosX => BlockFace::NegX,
            BlockFace::NegX => BlockFace::PosX,
            BlockFace::PosY => BlockFace::NegY,
            BlockFace::NegY => BlockFace::PosY,
            BlockFace::PosZ => BlockFace::NegZ,
            BlockFace::NegZ => BlockFace::PosZ,
        }
    }

    /// `true` for the four side faces (not top or bottom).
    #[inline]
    pub const fn is_side(self) -> bool {
        !matches!(self, BlockFace::PosY | BlockFace::NegY)
    }
}

/// Compact set of faces (one bit per [`BlockFace`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct FaceMask(u8);

impl FaceMask {
    pub const NONE: FaceMask = FaceMask(0);
    pub const ALL: FaceMask = FaceMask(0b0011_1111);

    #[inline]
    pub const fn contains(self, face: BlockFace) -> bool {
        self.0 & (1 << face as u8) != 0
    }

    #[inline]
    pub fn insert(&mut self, face: BlockFace) {
        self.0 |= 1 << face as u8;
    }

    #[inline]
    pub fn remove(&mut self, face: BlockFace) {
        self.0 &= !(1 << face as u8);
    }

    #[inline]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    #[inline]
    pub const fn count(self) -> u32 {
        self.0.count_ones()
    }

    /// Iterates the faces contained in the mask, in index order.
    pub fn iter(self) -> impl Iterator<Item = BlockFace> {
        BlockFace::ALL.into_iter().filter(move |f| self.contains(*f))
    }
}

impl FromIterator<BlockFace> for FaceMask {
    fn from_iter<I: IntoIterator<Item = BlockFace>>(iter: I) -> Self {
        let mut mask = FaceMask::NONE;
        for face in iter {
            mask.insert(face);
        }
        mask
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opposite_is_involution_and_negates_normal() {
        for face in BlockFace::ALL {
            assert_eq!(face.opposite().opposite(), face);
            let n = face.normal();
            let o = face.opposite().normal();
            assert_eq!([n[0] + o[0], n[1] + o[1], n[2] + o[2]], [0, 0, 0]);
        }
    }

    #[test]
    fn indices_are_unique_and_dense() {
        for (i, face) in BlockFace::ALL.iter().enumerate() {
            assert_eq!(face.index(), i);
        }
    }

    #[test]
    fn mask_operations() {
        let mut mask = FaceMask::NONE;
        assert!(mask.is_empty());
        mask.insert(BlockFace::PosY);
        mask.insert(BlockFace::NegZ);
        assert!(mask.contains(BlockFace::PosY));
        assert!(!mask.contains(BlockFace::PosX));
        assert_eq!(mask.count(), 2);
        mask.remove(BlockFace::PosY);
        assert_eq!(mask.iter().collect::<Vec<_>>(), vec![BlockFace::NegZ]);
        assert_eq!(FaceMask::ALL.count(), 6);
        assert_eq!(BlockFace::ALL.into_iter().collect::<FaceMask>(), FaceMask::ALL);
    }
}
