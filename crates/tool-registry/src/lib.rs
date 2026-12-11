//! Registry of every operation the app offers. The UI builds its groups and
//! tiles from `descriptors()`, so adding an operation needs no UI change.

use anybento_core::{Operation, OperationDescriptor};
use std::sync::Arc;

#[derive(Clone, Default)]
pub struct Registry {
    operations: Vec<Arc<dyn Operation>>,
}

impl Registry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, operation: Arc<dyn Operation>) {
        self.operations.push(operation);
    }

    pub fn register_all(&mut self, operations: Vec<Arc<dyn Operation>>) {
        self.operations.extend(operations);
    }

    pub fn get(&self, id: &str) -> Option<Arc<dyn Operation>> {
        self.operations
            .iter()
            .find(|op| op.descriptor().id == id)
            .cloned()
    }

    pub fn descriptors(&self) -> Vec<OperationDescriptor> {
        self.operations.iter().map(|op| op.descriptor()).collect()
    }

    pub fn len(&self) -> usize {
        self.operations.len()
    }

    pub fn is_empty(&self) -> bool {
        self.operations.is_empty()
    }
}

/// The registry with all 19 operations from the design references.
pub fn default_registry() -> Registry {
    let mut registry = Registry::new();
    registry.register_all(anybento_engine_video::operations());
    registry.register_all(anybento_engine_image::operations());
    registry.register_all(anybento_engine_audio::operations());
    registry.register_all(anybento_engine_pdf::operations());
    registry.register_all(anybento_engine_archive::operations());
    registry
}
