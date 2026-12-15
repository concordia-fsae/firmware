//! Render the Rust artifacts for a configured node.

use crate::artifact::{Artifact, RenderArtifact, RenderArtifacts};
use crate::codegen::Codegen;
use crate::network_model::Route;
use crate::rust::codegen::{RustCodegen, received_frames};

mod codec;
mod descriptors;
mod faults;
mod model;
mod names;
mod routes;

impl RenderArtifacts<&Codegen> for RustCodegen {
    type Artifacts = [Artifact; 6];

    fn render_artifacts(&self, context: &Codegen) -> Self::Artifacts {
        let faults = Faults::render_artifact(self);
        let [model, descriptors] = Model.render_artifacts(context);
        let [decode, encode] = Codec.render_artifacts((self, context));
        let routes = Routes::render_artifact(&context.node().forward_routes);
        [faults, model, descriptors, decode, encode, routes]
    }
}

struct Faults;

impl RenderArtifact<&RustCodegen> for Faults {
    fn render_artifact(codegen: &RustCodegen) -> Artifact {
        let mut output = String::new();
        Self::render_header(&mut output);
        if !codegen.sent_faults.is_empty() {
            Self::render_sent_fault_enum(codegen, &mut output);
            Self::render_sent_fault_accessors(codegen, &mut output);
            Self::render_try_from_i32_for_fault(&mut output);
            Self::render_from_fault_for_i32(&mut output);
        }
        Self::render_fault_count(codegen, &mut output);
        Self::render_received_faults(codegen, &mut output);
        Artifact::new("rust_faults_generated.rs", output)
    }
}

struct Model;

impl Model {
    fn render_model(context: &Codegen) -> Artifact {
        let mut output = String::new();
        Self::render_model_preamble(&mut output);
        Self::render_bus_type(context, &mut output);
        Self::render_discrete_types(context, &mut output);
        Self::render_signal_ids(context, &mut output);
        for (bus, received, name) in received_frames(context) {
            Self::render_signal_value_types(context, &mut output, bus, received, &name);
            Self::render_rx_values_struct(context, &mut output, bus, received, &name);
            Self::render_rx_values_constants_and_getters(
                context,
                &mut output,
                bus,
                received,
                &name,
            );
            Self::render_rx_values_measurements(context, &mut output, bus, received, &name);
        }
        Self::render_rx_message_enum(context, &mut output);
        Self::render_rx_message_impl_start(&mut output);
        Self::render_rx_message_frame_accessors(context, &mut output);
        Self::render_rx_message_name(context, &mut output);
        Self::render_rx_message_sender(context, &mut output);
        Self::render_rx_message_active_faults(context, &mut output);
        Self::render_rx_message_measurements(context, &mut output);
        Self::render_rx_message_impl_end(&mut output);
        Self::render_tx_module(context, &mut output);
        Self::render_network_struct(&mut output);
        Self::render_codec_modules(&mut output);
        Self::render_codec_reexports(&mut output);
        Artifact::new("rust_model_generated.rs", output)
    }

    fn render_descriptors(context: &Codegen) -> Artifact {
        let mut output = String::new();
        Self::render_descriptors_preamble(&mut output);
        Self::render_rx_messages(context, &mut output);
        Self::render_rx_signals(context, &mut output);
        Self::render_codec_type_aliases(&mut output);
        Self::render_tx_messages(context, &mut output);
        Self::render_tx_signals(context, &mut output);
        Self::render_signal_codecs(context, &mut output);
        Self::render_message_codecs(context, &mut output);
        Self::render_enum_values(context, &mut output);
        Self::render_network_accessors(&mut output);
        Self::render_buses(context, &mut output);
        Self::render_signal_lookup(context, &mut output);
        Artifact::new("rust_descriptors_generated.rs", output)
    }
}

impl RenderArtifacts<&Codegen> for Model {
    type Artifacts = [Artifact; 2];

    fn render_artifacts(&self, context: &Codegen) -> Self::Artifacts {
        [
            Self::render_model(context),
            Self::render_descriptors(context),
        ]
    }
}

struct Codec;

impl Codec {
    fn render_decode(codegen: &RustCodegen, context: &Codegen) -> Artifact {
        let mut output = String::new();
        Self::render_decode_preamble(&mut output);
        Self::render_ffi_block_start(&mut output);
        for decoder in &codegen.decoders {
            decoder.render_declaration(&mut output);
        }
        for getter in &codegen.store_getters {
            getter.render_declaration(&mut output);
        }
        Self::render_ffi_block_end(&mut output);
        for decoder in &codegen.decoders {
            decoder.render_values_struct(&mut output);
        }
        output.push_str("\n\n");
        for ((bus, received, name), decoder) in received_frames(context).zip(&codegen.decoders) {
            Self::render_from_store_impls(context, &mut output, bus, received, &name);
            Self::render_try_from_rx_frame_impl(
                context,
                &mut output,
                bus,
                received,
                &name,
                decoder,
            );
        }
        Self::render_rx_dispatch(context, &mut output);
        Self::render_transmitted_signal_decoder(&mut output);
        Artifact::new("rust_decode_generated.rs", output)
    }

    fn render_encode(codegen: &RustCodegen) -> Artifact {
        let mut output = String::new();
        Self::render_encode_preamble(&mut output);
        for encoder in &codegen.encoders {
            encoder.render_impl(&mut output, "    ");
        }
        Self::render_transmitted_signal_encoder(&mut output);
        Artifact::new("rust_encode_generated.rs", output)
    }
}

impl RenderArtifacts<(&RustCodegen, &Codegen)> for Codec {
    type Artifacts = [Artifact; 2];

    fn render_artifacts(&self, (codegen, context): (&RustCodegen, &Codegen)) -> Self::Artifacts {
        [
            Self::render_decode(codegen, context),
            Self::render_encode(codegen),
        ]
    }
}

struct Routes;

impl RenderArtifact<&[Route]> for Routes {
    fn render_artifact(routes: &[Route]) -> Artifact {
        let mut output = String::new();
        Self::render_header(routes, &mut output);
        Self::render_table(routes, &mut output);
        Artifact::new("rust_routes_generated.rs", output)
    }
}
