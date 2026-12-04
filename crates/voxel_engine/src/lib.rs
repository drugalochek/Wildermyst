//! Core voxel-domain types. Rendering and chunk storage will be added in later milestones.

/// The initial block palette for the Wildermyst prototype.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum BlockKind {
    Grass,
    Dirt,
    Stone,
}

impl BlockKind {
    /// Returns whether this block occupies a solid voxel cell.
    pub const fn is_solid(self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::BlockKind;

    #[test]
    fn initial_block_kinds_are_solid() {
        for block in [BlockKind::Grass, BlockKind::Dirt, BlockKind::Stone] {
            assert!(block.is_solid());
        }
    }

    #[test]
    fn block_kinds_are_distinct() {
        assert_ne!(BlockKind::Grass, BlockKind::Dirt);
        assert_ne!(BlockKind::Dirt, BlockKind::Stone);
        assert_ne!(BlockKind::Grass, BlockKind::Stone);
    }
}
