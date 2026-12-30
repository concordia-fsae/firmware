//! Render the Python modules for a configured node.

use crate::artifact::{Artifact, RenderArtifacts};
use crate::codegen::Codegen;
use crate::python::codegen::PythonCodegen;

mod enums;
mod metadata;

impl PythonCodegen {
    fn render_metadata(&self) -> Artifact {
        let mut output = String::new();
        self.render_metadata_preamble(&mut output);
        self.render_buses(&mut output);
        self.render_rx_messages(&mut output);
        self.render_tx_messages(&mut output);
        self.render_rx_signals(&mut output);
        self.render_tx_signals(&mut output);
        self.render_enum_values(&mut output);
        Artifact::new("yamcan_metadata.py", output)
    }

    fn render_enums(&self, context: &Codegen) -> Artifact {
        let mut output = String::new();
        self.render_enums_preamble(&mut output);
        self.render_baudrate_enum(&mut output);
        if let Some(group) = &self.duplicate_group {
            self.render_duplicate_node_enum(&mut output, group);
        }
        self.render_bus_enum(context, &mut output);
        for table in &context.network().discrete_values {
            self.render_discrete_enum(&mut output, table);
        }
        if !self.sent_faults.is_empty() {
            self.render_fault_enum(context, &mut output);
        }
        Artifact::new("yamcan_enums.py", output)
    }
}

impl RenderArtifacts<&Codegen> for PythonCodegen {
    type Artifacts = [Artifact; 2];

    fn render_artifacts(&self, context: &Codegen) -> Self::Artifacts {
        [self.render_metadata(), self.render_enums(context)]
    }
}
