//! Serialize the selected network messages as a YAML manifest.

use std::collections::BTreeMap;

use anyhow::Result;

use crate::network::codegen::Manifest;
use crate::network::render::ManifestFile;

impl ManifestFile {
    pub(super) fn render_yaml(manifest: &Manifest) -> Result<String> {
        Ok(serde_yaml::to_string(&BTreeMap::from([(
            "nodes",
            &manifest.nodes,
        )]))?)
    }
}
