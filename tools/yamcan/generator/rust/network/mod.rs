//! Network artifact preparation and rendering.

mod codegen;
mod render;

pub(crate) use codegen::{Manifest, NetworkReports};
pub(crate) use render::ManifestFile;
