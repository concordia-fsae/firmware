//! Render the Rust network descriptor tables.

use std::fmt::Write as _;

use serde_json::Number;
use yamcan_frame::ByteOrder;

use crate::abi_model::SignalMetadata;
use crate::codegen::{Codegen, pascal};
use crate::network_model::{Frame, Signal};
use crate::rust::codegen::{catalog_codecs, received_frames};
use crate::rust::render::Model;
use crate::rust::render::names::{message_type_name, signal_type};
use crate::wire::number_string;

fn write_tx_signal(output: &mut String, bus: &str, message: &Frame, name: &str, signal: &Signal) {
    let wire = &signal.wire;
    let metadata = SignalMetadata::new(signal, signal.name.clone());
    write!(
        output,
        r#"    TxSignalDescriptor {{
        bus: Bus::{},
        message_name: "{}",
        message_id: {}u32,
        message_len: {}u8,
        signal_name: "{}",
        unit: {},
        kind: {},
        enum_name: {},
        start_bit: {}u8,
        bit_width: {}u8,
        scale: {}f64,
        offset: {}f64,
        signed: {},
        byte_order: ByteOrder::{},
        min: {}f64,
        max: {}f64,
    }},
"#,
        bus,
        name,
        message.arbitration_id,
        message.payload_length,
        metadata.name,
        metadata.rust_unit(),
        metadata.rust_kind(),
        metadata.rust_enum(),
        wire.start_bit,
        wire.bit_width,
        float_literal(&wire.scale),
        float_literal(&wire.offset),
        wire.signedness == '-',
        order(wire.endianness),
        float_literal(&wire.minimum),
        float_literal(&wire.maximum)
    )
    .unwrap();
}

impl Model {
    pub(super) fn render_descriptors_preamble(output: &mut String) {
        output.push_str(
            r#"/*
 * rust_descriptors_generated.rs
 * Generated Rust bus, message, signal, and enum descriptors.
 */
use super::*;
use crate::yamcan::{
    BusDescriptor, BusInterfaceType, ByteOrder, EnumValueDescriptor, MessageDescriptor, SignalKind,
};

"#,
        );
    }

    pub(super) fn render_rx_messages(context: &Codegen, output: &mut String) {
        output.push_str("static YAMCAN_MESSAGES: &[MessageDescriptor<Bus>] = &[\n");
        for (bus, received, name) in received_frames(context) {
            let frame = context.frame(received.frame);
            let variant = pascal(bus.name(context));
            write!(
                output,
                r#"    MessageDescriptor {{
        bus: Bus::{},
        name: "{}",
        id: {}u32,
        len: {}u8,
    }},
"#,
                variant, name, frame.arbitration_id, frame.payload_length
            )
            .unwrap();
        }
        output.push_str("];\n");
    }

    pub(super) fn render_rx_signals(context: &Codegen, output: &mut String) {
        output.push_str(
            r#"
static YAMCAN_SIGNALS: &[SignalDescriptor<Bus>] = &[
"#,
        );
        for (bus, received, name) in received_frames(context) {
            let frame = context.frame(received.frame);
            let variant = pascal(bus.name(context));
            for signal in received.signals(frame) {
                let metadata =
                    SignalMetadata::new(signal, context.display_name(frame, &signal.name));
                let struct_ident = signal_type(bus.name(context), &name, &metadata.name);
                write!(
                    output,
                    r#"    SignalDescriptor {{
        id: {}::ID,
        bus: Bus::{},
        message_name: "{}",
        message_id: {}u32,
        signal_name: {}::NAME,
        fqid: "{}/{}/{}",
        unit: {}::UNIT,
        kind: {},
        enum_name: {},
    }},
"#,
                    struct_ident,
                    variant,
                    name,
                    frame.arbitration_id,
                    struct_ident,
                    bus.name(context),
                    name,
                    metadata.name,
                    struct_ident,
                    metadata.rust_kind(),
                    metadata.rust_enum()
                )
                .unwrap();
            }
        }
        output.push_str("];\n");
    }

    pub(super) fn render_codec_type_aliases(output: &mut String) {
        output.push_str(
            r#"
pub use crate::yamcan::ChecksumDescriptor;
pub type TxSignalDescriptor = crate::yamcan::TxSignalDescriptor<Bus>;
pub type MessageCodecDescriptor = crate::yamcan::MessageCodecDescriptor<Bus>;

"#,
        );
    }

    pub(super) fn render_tx_messages(context: &Codegen, output: &mut String) {
        output.push_str(
            r#"static YAMCAN_TX_MESSAGES: &[MessageDescriptor<Bus>] = &[
"#,
        );
        for bus in context.buses() {
            let variant = pascal(bus.name(context));
            for frame in bus.catalog_transmitted(context) {
                write!(
                    output,
                    r#"    MessageDescriptor {{
        bus: Bus::{},
        name: "{}",
        id: {}u32,
        len: {}u8,
    }},
"#,
                    variant, &frame.name, frame.arbitration_id, frame.payload_length
                )
                .unwrap();
            }
        }
        output.push_str("];\n");
    }

    pub(super) fn render_tx_signals(context: &Codegen, output: &mut String) {
        output.push_str(
            r#"
static YAMCAN_TX_SIGNALS: &[TxSignalDescriptor] = &[
"#,
        );
        for bus in context.buses() {
            let variant = pascal(bus.name(context));
            for frame in bus.catalog_transmitted(context) {
                for signal in frame.value_fields() {
                    write_tx_signal(output, &variant, frame, &frame.name, signal);
                }
            }
        }
        output.push_str("];\n");
    }

    pub(super) fn render_signal_codecs(context: &Codegen, output: &mut String) {
        output.push_str(
            r#"
pub(super) static YAMCAN_SIGNAL_CODECS: &[TxSignalDescriptor] = &[
"#,
        );
        for bus in context.buses() {
            let variant = pascal(bus.name(context));
            for (frame, name) in catalog_codecs(context, bus) {
                for signal in frame.value_fields() {
                    write_tx_signal(output, &variant, frame, &name, signal);
                }
            }
        }
        output.push_str("];\n");
    }

    pub(super) fn render_message_codecs(context: &Codegen, output: &mut String) {
        output.push_str(
            r#"
pub(super) static YAMCAN_MESSAGE_CODECS: &[MessageCodecDescriptor] = &[
"#,
        );
        for bus in context.buses() {
            let variant = pascal(bus.name(context));
            for (frame, name) in catalog_codecs(context, bus) {
                let checksum = frame.checksum.as_ref().map_or_else(|| "None".into(), |checksum| format!(
                    "Some(ChecksumDescriptor {{ start_bit: {}u8, bit_width: {}u8, crc: {:#x}u32, payload_mask: {:#x}u64, byte_order: ByteOrder::{} }})",
                    checksum.field.start_bit, checksum.field.bit_width, checksum.seed, checksum.payload_mask, order(checksum.field.endianness)
                ));
                write!(
                    output,
                    r#"    MessageCodecDescriptor {{
        bus: Bus::{},
        name: "{}",
        id: {}u32,
        len: {}u8,
        checksum: {},
    }},
"#,
                    variant, name, frame.arbitration_id, frame.payload_length, checksum
                )
                .unwrap();
            }
        }
        output.push_str("];\n");
    }

    pub(super) fn render_enum_values(context: &Codegen, output: &mut String) {
        output.push_str(
            r#"
static YAMCAN_ENUM_VALUES: &[EnumValueDescriptor] = &[
"#,
        );
        for enum_data in context.enum_tables() {
            let enum_name = &enum_data.name;
            for (label, raw) in &enum_data.values {
                write!(
                    output,
                    r#"    EnumValueDescriptor {{
        enum_name: "{}",
        label: "{}",
        raw: {},
    }},
"#,
                    enum_name, label, raw
                )
                .unwrap();
            }
        }
        output.push_str("];\n");
    }

    pub(super) fn render_network_accessors(output: &mut String) {
        output.push_str(
            r#"
impl Network {
    pub fn buses() -> &'static [BusDescriptor<Bus>] {
        YAMCAN_BUSES
    }

    pub fn bus_descriptor_for(bus: Bus) -> Option<&'static BusDescriptor<Bus>> {
        Self::buses().iter().find(|descriptor| descriptor.name == bus)
    }

    pub fn message_descriptors() -> &'static [MessageDescriptor<Bus>] {
        YAMCAN_MESSAGES
    }

    pub fn signal_descriptors() -> &'static [SignalDescriptor<Bus>] {
        YAMCAN_SIGNALS
    }

    pub fn tx_message_descriptors() -> &'static [MessageDescriptor<Bus>] {
        YAMCAN_TX_MESSAGES
    }

    pub fn tx_signal_descriptors() -> &'static [TxSignalDescriptor] {
        YAMCAN_TX_SIGNALS
    }

    pub fn enum_value_descriptors() -> &'static [EnumValueDescriptor] {
        YAMCAN_ENUM_VALUES
    }
}
"#,
        );
    }

    pub(super) fn render_buses(context: &Codegen, output: &mut String) {
        output.push_str("\nstatic YAMCAN_BUSES: &[BusDescriptor<Bus>] = &[\n");
        for bus in context.buses() {
            write!(
                output,
                r#"    BusDescriptor {{
        name: Bus::{},
        interface_type: BusInterfaceType::{},
    }},
"#,
                pascal(bus.name(context)),
                bus.interface_type(context).variant_name()
            )
            .unwrap();
        }
        output.push_str("];\n");
    }

    pub(super) fn render_signal_lookup(context: &Codegen, output: &mut String) {
        output.push_str(
            r#"
impl Network {
    /// Signals configured for this frame on the receiving node, before decoding.
    pub fn signals_for(frame: &RxFrame) -> &'static [SignalId] {
        match (frame.bus, frame.arbitration_id) {
"#,
        );
        for (bus, _, name) in received_frames(context) {
            let struct_ident = message_type_name(bus.name(context), &name);
            write!(
                output,
                r#"            (Bus::{}, {}::ID) => {}::SIGNALS,
"#,
                pascal(bus.name(context)),
                struct_ident,
                struct_ident
            )
            .unwrap();
        }
        output.push_str(
            r#"            _ => &[],
        }
    }
}
"#,
        );
    }
}

impl SignalMetadata {
    pub(super) fn rust_enum(&self) -> String {
        rust_option(self.enum_name.as_deref())
    }

    pub(super) fn rust_unit(&self) -> String {
        rust_option(Some(&self.unit))
    }

    pub(super) fn rust_kind(&self) -> String {
        format!("SignalKind::{}", self.kind.name())
    }
}

fn rust_option(value: Option<&str>) -> String {
    value
        .filter(|value| !value.is_empty())
        .map_or_else(|| "None".into(), |value| format!("Some(\"{value}\")"))
}

fn float_literal(value: &Number) -> String {
    number_string(&Number::from_f64(value.as_f64().unwrap()).unwrap())
}

fn order(endian: u8) -> &'static str {
    if endian == 0 {
        ByteOrder::Big
    } else {
        ByteOrder::Little
    }
    .variant_name()
}
