//! Render the C artifacts for a configured node.

use crate::artifact::{Artifact, RenderArtifact, RenderArtifacts};
use crate::c::codegen::{CCodegen, CDecodeContext, CStoreContext, TxSchedule};
use crate::codegen::Codegen;

mod network;
mod rx_codec;
mod rx_store;
mod tx;
mod types;

impl RenderArtifacts<&Codegen> for CCodegen {
    type Artifacts = Vec<Artifact>;

    fn render_artifacts(&self, context: &Codegen) -> Self::Artifacts {
        let mut artifacts = Vec::from(MessagePack.render_artifacts((self, context)));
        artifacts.extend(MessageUnpack.render_artifacts(&self.codecs));
        artifacts.extend(Network.render_artifacts(context));
        artifacts.extend(RxStore.render_artifacts(&self.store));
        artifacts.extend(Schedule.render_artifacts(&self.schedule));
        artifacts.extend([
            RxTypes::render_artifact(&self.codecs),
            CodecAbi::render_artifact((self, context)),
            YamcanShared::render_artifact(&self.store),
        ]);
        artifacts
    }
}

struct MessagePack;

impl MessagePack {
    fn render_source(codegen: &CCodegen, context: &Codegen) -> Artifact {
        let mut output = String::new();
        Self::render_source_preamble(&mut output);
        for (binding, frame, payload) in codegen.encoders(context) {
            let values_name = context.rx_name(frame, &frame.name);
            tx::render_encoder_function(&binding, &values_name, payload, &mut output);
        }
        Artifact::new("MessagePack_generated.c", output)
    }

    fn render_public_header(codegen: &CCodegen, context: &Codegen) -> Artifact {
        let mut output = String::new();
        Self::render_public_header_preamble(&mut output);
        for (binding, frame, _) in codegen.encoders(context) {
            let values_name = context.rx_name(frame, &frame.name);
            tx::render_encoder_declaration(&binding, &values_name, &mut output);
        }
        Artifact::new("MessagePack_generated.h", output)
    }

    fn render_private_header(codegen: &CCodegen) -> Artifact {
        let mut output = String::new();
        Self::render_private_header_preamble(&mut output);
        Self::render_field_writers(codegen, &mut output);
        Artifact::new("MessagePack_private.h", output)
    }
}

impl RenderArtifacts<(&CCodegen, &Codegen)> for MessagePack {
    type Artifacts = [Artifact; 3];

    fn render_artifacts(&self, (codegen, context): (&CCodegen, &Codegen)) -> Self::Artifacts {
        [
            Self::render_source(codegen, context),
            Self::render_public_header(codegen, context),
            Self::render_private_header(codegen),
        ]
    }
}

struct MessageUnpack;

impl MessageUnpack {
    fn render_source(decode_context: &CDecodeContext) -> Artifact {
        let mut output = String::new();
        Self::render_source_preamble(&mut output);
        decode_context
            .payload_decoders
            .render_decoder_macros(&mut output);
        decode_context
            .payload_decoders
            .render_bit_reader_functions(&mut output);
        for bus in &decode_context.rx_codec_buses {
            bus.render_identify(&mut output);
            for decoder in &bus.messages {
                decoder.render_unpack_function(&mut output, bus);
                decoder.render_decode_function(&mut output, bus);
            }
        }
        Artifact::new("MessageUnpack_generated.c", output)
    }

    fn render_header(decode_context: &CDecodeContext) -> Artifact {
        let mut output = String::new();
        Self::render_header_preamble(&mut output);
        Self::render_id_lists(decode_context, &mut output);
        output.push('\n');
        for bus in &decode_context.rx_codec_buses {
            bus.render_message_kind_enum(&mut output);
            bus.render_identify_declaration(&mut output);
            bus.render_unpack_and_decode_declarations_heading(&mut output);
            for decoder in &bus.messages {
                decoder.render_unpack_declaration(&mut output, bus);
                decoder.render_decode_declaration(&mut output, bus);
            }
        }
        Artifact::new("MessageUnpack_generated.h", output)
    }
}

impl RenderArtifacts<&CDecodeContext> for MessageUnpack {
    type Artifacts = [Artifact; 2];

    fn render_artifacts(&self, decode_context: &CDecodeContext) -> Self::Artifacts {
        [
            Self::render_source(decode_context),
            Self::render_header(decode_context),
        ]
    }
}

struct Network;

impl Network {
    fn render_defines_header(context: &Codegen) -> Artifact {
        let mut output = String::new();
        Self::render_defines_header_preamble(&mut output);
        Self::render_duplicate_nodes(context, &mut output);
        Self::render_node_properties(context, &mut output);
        Self::render_bus_enum(context, &mut output);
        Self::render_bus_config(context, &mut output);
        Self::render_frame_ids(context, &mut output);
        Artifact::new("NetworkDefines_generated.h", output)
    }

    fn render_types_header(context: &Codegen) -> Artifact {
        let mut output = String::new();
        Self::render_types_header_preamble(&mut output);
        Self::render_received_fault_defines(context, &mut output);
        Self::render_fault_enum(context, &mut output);
        Self::render_signal_enums(context, &mut output);
        Self::render_message_types(context, &mut output);
        Artifact::new("NetworkTypes_generated.h", output)
    }
}

impl RenderArtifacts<&Codegen> for Network {
    type Artifacts = [Artifact; 2];

    fn render_artifacts(&self, context: &Codegen) -> Self::Artifacts {
        [
            Self::render_defines_header(context),
            Self::render_types_header(context),
        ]
    }
}

struct RxStore;

impl RxStore {
    fn render_source(store_context: &CStoreContext) -> Artifact {
        let mut output = String::new();
        Self::render_source_preamble(&mut output);
        store_context
            .payload_decoders
            .render_decoder_macros(&mut output);
        store_context
            .payload_decoders
            .render_bit_reader_functions(&mut output);
        store_context.render_health_at_current_time(&mut output);
        store_context.render_finish_read(&mut output);
        CStoreContext::render_health_from_timestamp(&mut output);
        for bus in &store_context.rx_store_buses {
            output.push('\n');
            for message in &bus.stored {
                bus.render_duplicate_entry_accessor(&mut output, message);
                bus.render_lazy_signal_readers(&mut output, message);
                bus.render_message_getter(&mut output, message);
            }
            bus.render_signal_getters(&mut output);
        }
        store_context.render_health_getters(&mut output);
        store_context.render_store_functions(&mut output);
        store_context.render_store_dispatch(&mut output);
        Artifact::new("RxStore_generated.c", output)
    }

    fn render_header(store_context: &CStoreContext) -> Artifact {
        let mut output = String::new();
        Self::render_header_preamble(&mut output);
        Self::render_message_storage_aliases(store_context, &mut output);
        Self::render_health_getter_declarations(store_context, &mut output);
        Self::render_message_getter_declarations(store_context, &mut output);
        Self::render_signal_getter_declarations(store_context, &mut output);
        Self::render_store_declaration(&mut output);
        Self::render_inline_accessors_heading(&mut output);
        for bus in &store_context.rx_store_buses {
            for frame in &bus.frames {
                frame.render_raw_message_getter(&mut output, &bus.upper);
                frame.render_bridge_waiting_getter(&mut output, &bus.upper);
                frame.render_bridge_waiting_setter(&mut output, &bus.upper);
            }
        }
        Artifact::new("RxStore_generated.h", output)
    }
}

impl RenderArtifacts<&CStoreContext> for RxStore {
    type Artifacts = [Artifact; 2];

    fn render_artifacts(&self, store_context: &CStoreContext) -> Self::Artifacts {
        [
            Self::render_source(store_context),
            Self::render_header(store_context),
        ]
    }
}

struct RxTypes;

impl RenderArtifact<&CDecodeContext> for RxTypes {
    fn render_artifact(decode_context: &CDecodeContext) -> Artifact {
        let mut output = String::new();
        Self::render_header(&mut output);
        Self::render_value_types(decode_context, &mut output);
        Artifact::new("RxTypes_generated.h", output)
    }
}

struct Schedule;

impl Schedule {
    fn render_stubbing_header(schedule: &TxSchedule) -> Artifact {
        let mut output = String::new();
        Self::render_stubbing_header_preamble(&mut output);
        Self::render_transmit_predicates(schedule, &mut output);
        Artifact::new("TemporaryStubbing.h", output)
    }

    fn render_source(schedule: &TxSchedule) -> Artifact {
        let mut output = String::new();
        Self::render_source_preamble(&mut output);
        if schedule.has_injection {
            TxSchedule::render_injection_state_enum(&mut output);
            TxSchedule::render_injection_slot_struct(&mut output);
            TxSchedule::render_inject_payload(&mut output);
        }
        output.push('\n');
        for message in schedule.injected() {
            message.render_injection_slot(&mut output);
            message.render_injection_pending(&mut output);
        }
        schedule.render_cantx_inject(&mut output);
        schedule.render_forward_readers(&mut output);
        schedule.render_retry_forward(&mut output);
        for bus in &schedule.tx_buses {
            for table in &bus.tables {
                table.render_pack_functions(&mut output, &bus.messages);
                table.render_pack_table(&mut output, &bus.name, &bus.messages);
            }
        }
        schedule.render_bus_schedule_tables(&mut output);
        schedule.render_can_schedule_table(&mut output);
        schedule.render_accept_injection(&mut output);
        schedule.render_cantx_init(&mut output);
        TxSchedule::render_cantx_step(&mut output);
        Self::render_submit_guard_end(&mut output);
        Artifact::new("TxSchedule_generated.c", output)
    }

    fn render_header(schedule: &TxSchedule) -> Artifact {
        let mut output = String::new();
        Self::render_header_preamble(&mut output);
        Self::render_scheduler_declarations(&mut output);
        Self::render_pending_declarations(schedule, &mut output);
        Self::render_submit_guard_end(&mut output);
        Artifact::new("TxSchedule_generated.h", output)
    }
}

impl RenderArtifacts<&TxSchedule> for Schedule {
    type Artifacts = [Artifact; 3];

    fn render_artifacts(&self, schedule: &TxSchedule) -> Self::Artifacts {
        [
            Self::render_stubbing_header(schedule),
            Self::render_source(schedule),
            Self::render_header(schedule),
        ]
    }
}

struct CodecAbi;

impl RenderArtifact<(&CCodegen, &Codegen)> for CodecAbi {
    fn render_artifact((codegen, context): (&CCodegen, &Codegen)) -> Artifact {
        let mut output = String::new();
        Self::render_header(&mut output);
        for (binding, frame, _) in codegen.encoders(context) {
            let values_name = context.rx_name(frame, &frame.name);
            tx::render_encoder_adapter(&binding, &values_name, frame, &mut output);
        }
        for bus in &codegen.codecs.rx_codec_buses {
            for message in &bus.messages {
                message.render_adapter(&mut output, bus);
            }
        }
        Artifact::new("CodecAbi_generated.c", output)
    }
}

struct YamcanShared;

impl RenderArtifact<&CStoreContext> for YamcanShared {
    fn render_artifact(store_context: &CStoreContext) -> Artifact {
        let mut output = String::new();
        Self::render_header(&mut output);
        Self::render_bus_storage_types(store_context, &mut output);
        Self::render_shared_state_struct(store_context, &mut output);
        Self::render_shared_state_extern(&mut output);
        Self::render_shared_init_declarations(&mut output);
        Artifact::new("YamcanShared.h", output)
    }
}
