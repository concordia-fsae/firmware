//! Node and frame data shared by the artifact generators.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::Result;

use crate::abi_model::{BindingAbi, BusAbi, suffix};
use crate::artifact::{ArtifactDirectory, RenderArtifacts};
use crate::c::CCodegen;
use crate::network_model::{DiscreteValues, Frame, FrameId, Network, Node};
use crate::python::PythonCodegen;
use crate::rust::RustCodegen;

/// Select and prepare typed data for an artifact generator.
///
/// The language's render module owns source spelling and file structure.
pub(crate) trait GenCodegen<Context: ?Sized>: Sized {
    fn build(self, context: &Context) -> Self;
}

/// Owns the resolved network and the bindings for the node being generated.
pub(crate) struct Codegen {
    network: Network,
    abi: BindingAbi,
}

impl Codegen {
    pub(crate) fn write_nodes(
        network: Network,
        nodes: impl IntoIterator<Item = (String, PathBuf)>,
        rust: bool,
        python: bool,
    ) -> Result<()> {
        let mut nodes = nodes.into_iter();
        let Some((node, directory)) = nodes.next() else {
            return Ok(());
        };
        let abi = BindingAbi::new(&network, &node)?;
        let mut codegen = Self { network, abi };
        codegen.write_artifacts(&directory, rust, python)?;
        for (node, directory) in nodes {
            codegen.abi = BindingAbi::new(&codegen.network, &node)?;
            codegen.write_artifacts(&directory, rust, python)?;
        }
        Ok(())
    }

    fn write_artifacts(&self, directory: &Path, rust: bool, python: bool) -> Result<()> {
        let output = ArtifactDirectory::new(directory)?;
        let c_codegen = CCodegen::new().build(self);
        output.write(c_codegen.render_artifacts(self))?;
        if rust {
            let rust_codegen = RustCodegen::new().build(self);
            output.write(rust_codegen.render_artifacts(self))?;
        }
        if python {
            let python_codegen = PythonCodegen::new().build(self);
            output.write(python_codegen.render_artifacts(self))?;
        }
        Ok(())
    }

    pub(crate) fn buses(&self) -> impl Iterator<Item = BusAbi> {
        self.abi.buses()
    }

    /// Enum tables in first-use order across received, codec, and transmitted fields.
    pub(crate) fn enum_tables(&self) -> Vec<&DiscreteValues> {
        let mut seen = BTreeSet::new();
        let mut tables = Vec::new();
        for bus in self.buses() {
            let signals = bus
                .catalog_received(self)
                .flat_map(|(subscription, _)| {
                    let frame = self.frame(subscription.frame);
                    subscription.signals(frame).chain(frame.value_fields())
                })
                .chain(
                    bus.catalog_transmitted(self)
                        .flat_map(|frame| frame.value_fields()),
                );
            for name in signals.filter_map(|signal| signal.discrete_values.as_deref()) {
                if seen.insert(name) {
                    tables.push(
                        self.network
                            .discrete_values
                            .iter()
                            .find(|table| table.name == name)
                            .expect("resolved signal must reference a defined enum"),
                    );
                }
            }
        }
        tables
    }

    pub(crate) fn display_name(&self, frame: &Frame, name: &str) -> String {
        let sender = self.sender(frame);
        sender.duplicate_index.map_or_else(
            || name.to_owned(),
            |_| format!("{}_{}", sender.alias, suffix(name)),
        )
    }

    pub(crate) fn network(&self) -> &Network {
        &self.network
    }

    pub(crate) fn node(&self) -> &Node {
        &self.network.nodes[self.abi.node_index()]
    }

    pub(crate) fn sender(&self, frame: &Frame) -> &Node {
        self.network
            .nodes
            .iter()
            .find(|node| node.key == frame.sender)
            .expect("resolved frame must have a sender")
    }

    pub(crate) fn frame(&self, id: FrameId) -> &Frame {
        &self.network.frames[id]
    }

    pub(crate) fn received(&self) -> impl Iterator<Item = &Frame> {
        self.node().received_frames.iter().map(|&id| self.frame(id))
    }

    pub(crate) fn transmitted(&self) -> impl Iterator<Item = &Frame> {
        self.node()
            .transmitted_frames
            .iter()
            .map(|&id| self.frame(id))
    }

    pub(crate) fn rx_name(&self, frame: &Frame, name: &str) -> String {
        let sender = self.sender(frame);
        if sender.duplicate_index.is_some() {
            format!("{}_{}", sender.name.to_ascii_uppercase(), suffix(name))
        } else {
            name.to_owned()
        }
    }

    pub(crate) fn tx_name(&self, frame: &Frame) -> String {
        if frame.forwarded {
            frame.name.clone()
        } else {
            self.rx_name(frame, &frame.name)
        }
    }

    pub(crate) fn sent_faults(&self) -> impl Iterator<Item = (String, i64)> {
        self.transmitted()
            .filter(|frame| frame.fault_message && !frame.forwarded)
            .flat_map(|frame| &frame.signals)
            .map(|signal| {
                let frame = &self.network().frames[signal.definition_frame];
                (
                    format!("{}_{}", self.sender(frame).name, suffix(&signal.name)),
                    i64::from(signal.wire.start_bit),
                )
            })
    }

    pub(crate) fn received_faults(&self) -> Vec<(&str, Vec<(&str, i64)>)> {
        let mut faults = Vec::<(&str, Vec<_>)>::new();
        for frame in self.received().filter(|frame| frame.fault_message) {
            let name = self.sender(frame).name.as_str();
            let group = faults
                .iter()
                .position(|(key, _)| *key == name)
                .unwrap_or_else(|| {
                    faults.push((name, Vec::new()));
                    faults.len() - 1
                });
            faults[group].1.extend(
                frame
                    .signals
                    .iter()
                    .map(|signal| (signal.name.as_str(), i64::from(signal.wire.start_bit))),
            );
        }
        faults.retain(|(_, signals)| !signals.is_empty());
        faults
    }
}

pub(crate) fn sanitize(name: &str) -> String {
    let name: String = name
        .chars()
        .map(|ch| if ch.is_alphanumeric() { ch } else { '_' })
        .collect();
    let name = name.trim_matches('_');
    if name.is_empty() {
        "value".into()
    } else if name.starts_with(|ch: char| ch.is_numeric()) {
        format!("_{name}")
    } else {
        name.into()
    }
}

pub(crate) fn pascal(name: &str) -> String {
    let mut output = String::new();
    let name = sanitize(name);
    let chars = name.chars();
    let mut previous = None::<char>;
    for ch in chars {
        if ch != '_' {
            if previous.is_none() || previous == Some('_') {
                output.extend(ch.to_uppercase());
            } else {
                output.push(ch);
            }
        }
        previous = Some(ch);
    }
    output
}
