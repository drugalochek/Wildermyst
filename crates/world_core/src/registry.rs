//! Block registry: single source of truth for block definitions.

use std::collections::HashMap;
use std::fmt;

use crate::block::{
    BlockDefinition, BlockFaceTextures, BlockId, BlockKey, BlockShape, RenderLayer, TextureSlot,
};

/// Key of the built-in air block (always id 0).
pub const AIR_KEY: &str = "wildermyst:air";

/// Error returned by [`BlockRegistry::register`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RegistryError {
    DuplicateKey(BlockKey),
    Full,
}

impl fmt::Display for RegistryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RegistryError::DuplicateKey(key) => write!(f, "block `{key}` is already registered"),
            RegistryError::Full => write!(f, "block registry is full ({} entries)", u16::MAX as usize + 1),
        }
    }
}

impl std::error::Error for RegistryError {}

/// Holds every [`BlockDefinition`]; index = [`BlockId`].
#[derive(Clone, Debug)]
pub struct BlockRegistry {
    definitions: Vec<BlockDefinition>,
    by_key: HashMap<BlockKey, BlockId>,
}

impl Default for BlockRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl BlockRegistry {
    /// Creates a registry that already contains air as [`BlockId::AIR`].
    pub fn new() -> Self {
        let air_key = BlockKey::new(AIR_KEY).expect("air key is valid");
        let air = BlockDefinition {
            key: air_key.clone(),
            display_name: "Air".to_owned(),
            shape: BlockShape::Empty,
            render_layer: RenderLayer::Translucent,
            textures: BlockFaceTextures::uniform(TextureSlot(0)),
            solid: false,
            cull_same: false,
            fluid: false,
        };
        BlockRegistry { definitions: vec![air], by_key: HashMap::from([(air_key, BlockId::AIR)]) }
    }

    /// Registers a new block type and returns its runtime id.
    pub fn register(&mut self, definition: BlockDefinition) -> Result<BlockId, RegistryError> {
        if self.by_key.contains_key(&definition.key) {
            return Err(RegistryError::DuplicateKey(definition.key));
        }
        let id = u16::try_from(self.definitions.len()).map_err(|_| RegistryError::Full)?;
        let id = BlockId(id);
        self.by_key.insert(definition.key.clone(), id);
        self.definitions.push(definition);
        Ok(id)
    }

    /// Definition of `id`, `None` if the id is unknown.
    #[inline]
    pub fn get(&self, id: BlockId) -> Option<&BlockDefinition> {
        self.definitions.get(id.index())
    }

    /// Definition of `id`; unknown ids resolve to air (safe fallback for corrupted data).
    #[inline]
    pub fn get_or_air(&self, id: BlockId) -> &BlockDefinition {
        self.definitions.get(id.index()).unwrap_or(&self.definitions[0])
    }

    pub fn id_of(&self, key: &BlockKey) -> Option<BlockId> {
        self.by_key.get(key).copied()
    }

    /// Number of registered blocks, including air.
    pub fn len(&self) -> usize {
        self.definitions.len()
    }

    /// Always `false`: air is registered on construction.
    pub fn is_empty(&self) -> bool {
        self.definitions.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (BlockId, &BlockDefinition)> {
        self.definitions.iter().enumerate().map(|(i, d)| (BlockId(i as u16), d))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stone() -> BlockDefinition {
        BlockDefinition::solid(
            BlockKey::new("wildermyst:granite").unwrap(),
            "Granite",
            BlockShape::Full,
            BlockFaceTextures::uniform(TextureSlot(3)),
        )
    }

    #[test]
    fn air_is_preregistered() {
        let registry = BlockRegistry::new();
        assert_eq!(registry.len(), 1);
        assert!(registry.get(BlockId::AIR).unwrap().is_empty());
        assert_eq!(registry.id_of(&BlockKey::new(AIR_KEY).unwrap()), Some(BlockId::AIR));
    }

    #[test]
    fn register_and_lookup() {
        let mut registry = BlockRegistry::new();
        let id = registry.register(stone()).unwrap();
        assert_eq!(id, BlockId(1));
        assert_eq!(registry.get(id).unwrap().display_name, "Granite");
        assert_eq!(registry.id_of(&BlockKey::new("wildermyst:granite").unwrap()), Some(id));
        assert_eq!(registry.iter().count(), 2);
    }

    #[test]
    fn duplicate_keys_are_rejected() {
        let mut registry = BlockRegistry::new();
        registry.register(stone()).unwrap();
        assert!(matches!(registry.register(stone()), Err(RegistryError::DuplicateKey(_))));
        assert_eq!(registry.len(), 2);
    }

    #[test]
    fn unknown_id_falls_back_to_air() {
        let registry = BlockRegistry::new();
        assert!(registry.get(BlockId(42)).is_none());
        assert!(registry.get_or_air(BlockId(42)).is_empty());
    }
}
