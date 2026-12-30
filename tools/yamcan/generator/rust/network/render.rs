//! Render the network-wide artifacts.

use anyhow::{Result, anyhow};

use crate::artifact::{Artifact, ArtifactDirectory, RenderArtifact, RenderArtifacts};
use crate::codegen::GenCodegen;
use crate::network::codegen::{DbcCodegen, Manifest, NetworkReports, StatsCodegen};
use crate::network_model::Network;

mod dbc;
mod manifest;
mod stats;

impl NetworkReports {
    pub(crate) fn write_artifacts(
        &self,
        network: &Network,
        output: &ArtifactDirectory,
    ) -> Result<()> {
        let stats = self.stats.clone().map(|index| {
            let codegen = StatsCodegen::new(network, index)?.build(network);
            let [artifact] = codegen.render_artifacts(());
            Ok(artifact)
        });
        let dbc = self.dbc.clone().map(|index| {
            let codegen = DbcCodegen::new(index).build(network);
            let [artifact] = codegen.render_artifacts(network);
            Ok(artifact)
        });
        output.write(stats.chain(dbc))
    }
}

impl RenderArtifacts<&Network> for DbcCodegen {
    type Artifacts = [Artifact; 1];

    fn render_artifacts(&self, network: &Network) -> Self::Artifacts {
        [DbcFile::render_artifact((self, network))]
    }
}

struct DbcFile;

impl RenderArtifact<(&DbcCodegen, &Network)> for DbcFile {
    fn render_artifact((codegen, network): (&DbcCodegen, &Network)) -> Artifact {
        let value_tables = Self::value_tables(&network.discrete_values);
        let mut output = String::new();
        Self::render_header(&mut output);
        Self::render_node_list(codegen, network, &mut output);
        Self::render_value_tables(&mut output, &value_tables);
        Self::render_frames(codegen, network, &mut output);
        Self::render_comments(codegen, network, &mut output);
        Self::render_signal_values(codegen, network, &mut output, &value_tables);
        Artifact::new(format!("{}.dbc", codegen.bus(network).name), output)
    }
}

impl RenderArtifacts<()> for StatsCodegen {
    type Artifacts = [Artifact; 1];

    fn render_artifacts(&self, (): ()) -> Self::Artifacts {
        [StatsFile::render_artifact(self)]
    }
}

struct StatsFile;

impl RenderArtifact<&StatsCodegen> for StatsFile {
    fn render_artifact(codegen: &StatsCodegen) -> Artifact {
        let mut output = String::new();
        Self::render_overview(codegen, &mut output);
        Self::render_unscheduled(codegen, &mut output);
        Self::render_totals(codegen, &mut output);
        let bus = codegen.bus_name.to_ascii_uppercase();
        let usage = codegen.usage();
        let warning = (usage > 0.8).then(|| format!("Warning: CANBus '{bus}' has high bus load"));
        let result = if usage <= 1.0 {
            Ok(())
        } else {
            Err(anyhow!("CAN Bus '{bus}' has total bus usage of {usage}"))
        };
        Artifact::new(format!("{}-stats.txt", codegen.bus_name), output)
            .with_console_report(warning, result)
    }
}

pub(crate) struct ManifestFile;

impl RenderArtifact<&Manifest, Result<Artifact>> for ManifestFile {
    fn render_artifact(manifest: &Manifest) -> Result<Artifact> {
        Ok(Artifact::new("manifest.yaml", Self::render_yaml(manifest)?))
    }
}
