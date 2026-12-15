//! Render the Rust network and typed message definitions.

use std::fmt::Write as _;

use crate::abi_model::{AbiScalar, BusAbi, SignalMetadata};
use crate::codegen::{Codegen, pascal};
use crate::network_model::{Frame, FrameSubscription, Signal, ValueType};

use crate::rust::codegen::{encoder_frames, received_frames};
use crate::rust::render::Model;
use crate::rust::render::names::{field_name, message_type_name, signal_type, signal_variant, ty};

impl Model {
    pub(super) fn render_model_preamble(output: &mut String) {
        output.push_str(
            r#"/*
 * rust_model_generated.rs
 * Generated Rust network types and descriptors.
 */

use crate::SignalMeasurement;
use crate::yamcan::{NetworkBus, RxFrame, SignalDescriptor};

"#,
        );
    }

    pub(super) fn render_bus_type(context: &Codegen, output: &mut String) {
        output.push_str(
            r#"#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Bus {
"#,
        );
        for bus in context.buses() {
            write!(
                output,
                r#"    {},
"#,
                pascal(bus.name(context))
            )
            .unwrap();
        }
        output.push_str(
            r#"}

impl NetworkBus for Bus {
    fn as_str(self) -> &'static str {
        match self {
"#,
        );
        for bus in context.buses() {
            write!(
                output,
                r#"            Self::{} => "{}",
"#,
                pascal(bus.name(context)),
                bus.name(context)
            )
            .unwrap();
        }
        output.push_str(
            r#"        }
    }
}

"#,
        );
    }

    pub(super) fn render_discrete_types(context: &Codegen, output: &mut String) {
        for enum_data in context.enum_tables() {
            let type_name = pascal(&enum_data.name);
            write!(
                output,
                r#"#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum {} {{
"#,
                type_name
            )
            .unwrap();
            for (label, raw) in &enum_data.values {
                let variant = pascal(label);
                write!(
                    output,
                    r#"    {} = {},
"#,
                    variant, raw
                )
                .unwrap();
            }
            write!(
                output,
                r#"}}

impl {} {{
    pub fn from_raw(value: i32) -> Option<Self> {{
        match value {{
"#,
                type_name
            )
            .unwrap();
            for (label, raw) in &enum_data.values {
                let variant = pascal(label);
                write!(
                    output,
                    r#"            {} => Some(Self::{}),
"#,
                    raw, variant
                )
                .unwrap();
            }
            output.push_str(
                r#"            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
"#,
            );
            for (label, _) in &enum_data.values {
                let variant = pascal(label);
                write!(
                    output,
                    r#"            Self::{} => "{}",
"#,
                    variant, label
                )
                .unwrap();
            }
            write!(
                output,
                r#"        }}
    }}

    pub fn as_raw(self) -> i32 {{
        self as i32
    }}
}}

impl core::convert::TryFrom<i32> for {} {{
    type Error = i32;

    fn try_from(value: i32) -> Result<Self, Self::Error> {{
        Self::from_raw(value).ok_or(value)
    }}
}}

impl From<{}> for i32 {{
    fn from(value: {}) -> Self {{
        value.as_raw()
    }}
}}

"#,
                type_name, type_name, type_name
            )
            .unwrap();
        }
    }

    pub(super) fn render_signal_ids(context: &Codegen, output: &mut String) {
        output.push_str(
            r#"
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SignalId {
"#,
        );
        for (bus, received, name) in received_frames(context) {
            let frame = context.frame(received.frame);
            for signal in received.signals(frame) {
                write!(
                    output,
                    r#"    {},
"#,
                    signal_variant(bus.name(context), &name, signal)
                )
                .unwrap();
            }
        }
        output.push_str(
            r#"}

impl SignalId {
    pub fn all() -> impl Iterator<Item = Self> {
        Network::signal_descriptors().iter().map(|descriptor| descriptor.id)
    }

    pub fn descriptor(self) -> &'static SignalDescriptor<Bus> {
        &Network::signal_descriptors()[self as usize]
    }

    pub fn name(self) -> &'static str {
        self.descriptor().signal_name
    }

    pub fn unit(self) -> Option<&'static str> {
        self.descriptor().unit
    }
}

"#,
        );
    }

    pub(super) fn render_signal_value_types(
        context: &Codegen,
        output: &mut String,
        bus: BusAbi,
        received: &FrameSubscription,
        name: &str,
    ) {
        let frame = context.frame(received.frame);
        for signal in received.signals(frame) {
            write_signal_wrapper(output, context, bus, frame, name, signal);
        }
    }

    pub(super) fn render_rx_values_struct(
        context: &Codegen,
        output: &mut String,
        bus: BusAbi,
        received: &FrameSubscription,
        name: &str,
    ) {
        let frame = context.frame(received.frame);
        let struct_ident = message_type_name(bus.name(context), name);
        write!(
            output,
            r#"
#[derive(Clone, Debug)]
pub struct {} {{
"#,
            struct_ident
        )
        .unwrap();
        for signal in received.signals(frame) {
            write!(
                output,
                r#"    pub {}: {},
"#,
                field_name(context, frame, signal),
                field_type(signal, true)
            )
            .unwrap();
        }
        output.push_str("}\n\n");
    }

    pub(super) fn render_rx_values_constants_and_getters(
        context: &Codegen,
        output: &mut String,
        bus: BusAbi,
        received: &FrameSubscription,
        name: &str,
    ) {
        let frame = context.frame(received.frame);
        let struct_ident = message_type_name(bus.name(context), name);
        write!(
            output,
            r#"impl {} {{
    pub const NAME: &'static str = "{}";
    pub const ID: u32 = {}u32;
    const LEN: u8 = {}u8;
    pub const SIGNALS: &'static [SignalId] = &[
"#,
            struct_ident, name, frame.arbitration_id, frame.payload_length
        )
        .unwrap();
        for signal in received.signals(frame) {
            write!(
                output,
                r#"        SignalId::{},
"#,
                signal_variant(bus.name(context), name, signal)
            )
            .unwrap();
        }
        output.push_str(
            r#"    ];

"#,
        );
        for signal in received.signals(frame) {
            let field = field_name(context, frame, signal);
            let signal_struct = signal_type(
                bus.name(context),
                name,
                &context.display_name(frame, &signal.name),
            );
            write!(
                output,
                r#"    pub fn {}_signal(&self) -> {} {{
        {}(self.{})
    }}
"#,
                field, signal_struct, signal_struct, field
            )
            .unwrap();
        }
        output.push_str("}\n\n");
    }

    pub(super) fn render_rx_values_measurements(
        context: &Codegen,
        output: &mut String,
        bus: BusAbi,
        received: &FrameSubscription,
        name: &str,
    ) {
        let frame = context.frame(received.frame);
        let struct_ident = message_type_name(bus.name(context), name);
        write!(
            output,
            r#"impl {} {{
    pub fn measurements(&self) -> Vec<SignalMeasurement> {{
        let mut out = Vec::new();
"#,
            struct_ident
        )
        .unwrap();
        for signal in received.signals(frame) {
            write!(
                output,
                r#"        out.push(self.{}_signal().into());
"#,
                field_name(context, frame, signal)
            )
            .unwrap();
        }
        output.push_str(
            r#"        out
    }
}

"#,
        );
    }

    pub(super) fn render_rx_message_enum(context: &Codegen, output: &mut String) {
        output.push_str(
            r#"
/// A decoded message configured for this receiving node.
#[derive(Clone, Debug)]
pub enum RxMessage {
"#,
        );
        for (bus, _, name) in received_frames(context) {
            let struct_ident = message_type_name(bus.name(context), &name);
            write!(
                output,
                r#"    {}({}, RxFrame),
"#,
                struct_ident, struct_ident
            )
            .unwrap();
        }
        output.push_str(
            r#"    Unhandled(RxFrame),
}

"#,
        );
    }

    pub(super) fn render_rx_message_impl_start(output: &mut String) {
        output.push_str(
            r#"impl RxMessage {
"#,
        );
    }

    pub(super) fn render_rx_message_frame_accessors(context: &Codegen, output: &mut String) {
        for signature in ["frame(&self) -> &RxFrame", "into_frame(self) -> RxFrame"] {
            write!(
                output,
                r#"    pub fn {} {{
        match self {{
"#,
                signature
            )
            .unwrap();
            for (bus, _, name) in received_frames(context) {
                let struct_ident = message_type_name(bus.name(context), &name);
                write!(
                    output,
                    r#"            Self::{}(_, frame) => frame,
"#,
                    struct_ident
                )
                .unwrap();
            }
            output.push_str(
                r#"            Self::Unhandled(frame) => frame,
        }
    }

"#,
            );
        }
    }

    pub(super) fn render_rx_message_name(context: &Codegen, output: &mut String) {
        output.push_str(
            r#"    pub fn name(&self) -> Option<&'static str> {
        match self {
"#,
        );
        for (bus, _, name) in received_frames(context) {
            let struct_ident = message_type_name(bus.name(context), &name);
            write!(
                output,
                r#"            Self::{}(..) => Some({}::NAME),
"#,
                struct_ident, struct_ident
            )
            .unwrap();
        }
        output.push_str(
            r#"            Self::Unhandled(_) => None,
        }
    }

"#,
        );
    }

    pub(super) fn render_rx_message_sender(context: &Codegen, output: &mut String) {
        output.push_str(
            r#"    pub fn sender(&self) -> Option<&'static str> {
        match self {
"#,
        );
        for (bus, received, name) in received_frames(context) {
            let struct_ident = message_type_name(bus.name(context), &name);
            write!(
                output,
                r#"            Self::{}(..) => Some("{}"),
"#,
                struct_ident,
                context.sender(context.frame(received.frame)).alias
            )
            .unwrap();
        }
        output.push_str(
            r#"            Self::Unhandled(_) => None,
        }
    }

"#,
        );
    }

    pub(super) fn render_rx_message_active_faults(context: &Codegen, output: &mut String) {
        output.push_str(r#"    /// A fault report returns its active signals, including an empty list when all are clear.
    pub fn active_faults(&self) -> Option<Vec<SignalMeasurement>> {
        match self {
"#);
        for (bus, received, name) in received_frames(context) {
            let struct_ident = message_type_name(bus.name(context), &name);
            let frame = context.frame(received.frame);
            if frame.fault_message && !received.fields.is_empty() {
                write!(
                    output,
                    r#"            Self::{}(message, _) => {{
                let mut faults = Vec::new();
"#,
                    struct_ident
                )
                .unwrap();
                for signal in received.signals(frame) {
                    let field = field_name(context, frame, signal);
                    write!(
                        output,
                        r#"                if message.{} == Some(FaultStatus::FAULT) {{
                    faults.push(message.{}_signal().into());
                }}
"#,
                        field, field
                    )
                    .unwrap();
                }
                output.push_str(
                    r#"                Some(faults)
            }
"#,
                );
            } else {
                if frame.fault_message {
                    write!(
                        output,
                        r#"            Self::{}(..) => Some(Vec::new()),
"#,
                        struct_ident
                    )
                    .unwrap();
                }
            }
        }
        output.push_str(
            r#"            _ => None,
        }
    }

"#,
        );
    }

    pub(super) fn render_rx_message_measurements(context: &Codegen, output: &mut String) {
        output.push_str(
            r#"    pub fn measurements(&self) -> Vec<SignalMeasurement> {
        match self {
"#,
        );
        for (bus, _, name) in received_frames(context) {
            let struct_ident = message_type_name(bus.name(context), &name);
            write!(
                output,
                r#"            Self::{}(message, _) => message.measurements(),
"#,
                struct_ident
            )
            .unwrap();
        }
        output.push_str(
            r#"            Self::Unhandled(_) => Vec::new(),
        }
    }
"#,
        );
    }

    pub(super) fn render_rx_message_impl_end(output: &mut String) {
        output.push_str(
            r#"}

"#,
        );
    }

    pub(super) fn render_tx_module(context: &Codegen, output: &mut String) {
        output.push_str(
            r#"/// Complete caller-owned transmit values. Each encoder returns the wire ID,
/// DLC and bytes, and can be used independently of the firmware scheduler.
pub mod tx {
    use super::*;

"#,
        );
        for (bus, frame) in encoder_frames(context) {
            let rust_type = message_type_name(bus.name(context), &frame.name);
            write!(
                output,
                r#"    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct {} {{
"#,
                rust_type
            )
            .unwrap();
            for field in bus.encoder(context, frame).fields() {
                write!(
                    output,
                    r#"        pub {}: {},
"#,
                    field.member(),
                    field_type(field.signal(frame), false)
                )
                .unwrap();
            }
            write!(
                output,
                r#"    }}

    impl {} {{
        pub const ID: u32 = {:#x};
        pub const DLC: u8 = {};
    }}
"#,
                rust_type, frame.arbitration_id, frame.payload_length
            )
            .unwrap();
        }
        output.push_str(
            r#"}

"#,
        );
    }

    pub(super) fn render_network_struct(output: &mut String) {
        output.push_str(
            r#"pub struct Network;

"#,
        );
    }

    pub(super) fn render_codec_modules(output: &mut String) {
        output.push_str(
            r#"mod descriptors {
    include!("rust_descriptors_generated.rs");
}

mod decode {
    include!("rust_decode_generated.rs");
}

mod encode {
    include!("rust_encode_generated.rs");
}

"#,
        );
    }

    pub(super) fn render_codec_reexports(output: &mut String) {
        output.push_str(r#"pub use descriptors::{ChecksumDescriptor, MessageCodecDescriptor, TxSignalDescriptor};
pub use decode::decode_transmitted_signal;
pub use encode::encode_transmitted_signal;
"#);
    }
}

fn write_signal_wrapper(
    output: &mut String,
    context: &Codegen,
    bus: BusAbi,
    frame: &Frame,
    name: &str,
    signal: &Signal,
) {
    let metadata = SignalMetadata::new(signal, context.display_name(frame, &signal.name));
    let struct_ident = signal_type(bus.name(context), name, &metadata.name);
    write!(
        output,
        r#"#[derive(Clone, Copy, Debug)]
pub struct {}(pub {});

impl {} {{
    pub const NAME: &'static str = "{}";
    pub const UNIT: Option<&'static str> = {};
    pub const ID: SignalId = SignalId::{};
}}

impl From<{}> for SignalMeasurement {{
    fn from(sample: {}) -> Self {{
        let id = {}::ID;
"#,
        struct_ident,
        field_type(signal, true),
        struct_ident,
        metadata.name,
        metadata.rust_unit(),
        signal_variant(bus.name(context), name, signal),
        struct_ident,
        struct_ident,
        struct_ident
    )
    .unwrap();
    if let Some(enum_name) = signal.discrete_values.as_deref() {
        write!(
            output,
            r#"        Self::Enum {{
            signal: id,
            raw: sample.0.map(i32::from),
            label: sample.0.map({}::as_str),
        }}
"#,
            pascal(enum_name)
        )
        .unwrap();
    } else {
        let (variant, value) = measurement_value(signal);
        writeln!(output, "        Self::{variant}(id, {value})").unwrap();
    }
    output.push_str(
        r#"    }
}
"#,
    );
}

fn field_type(signal: &Signal, receive: bool) -> String {
    match signal.discrete_values.as_deref().map(pascal) {
        Some(name) if receive => format!("Option<{name}>"),
        Some(name) => name,
        None => ty(AbiScalar::Value(signal.value_type)).into(),
    }
}

fn measurement_value(signal: &Signal) -> (&'static str, &'static str) {
    match signal.value_type {
        ValueType::Boolean => ("Bool", "sample.0"),
        ValueType::U8 | ValueType::U16 | ValueType::U32 | ValueType::U64 => {
            ("U64", "u64::from(sample.0)")
        }
        ValueType::I8 | ValueType::I16 | ValueType::I32 | ValueType::I64 => {
            ("I64", "i64::from(sample.0)")
        }
        ValueType::F32 | ValueType::F64 => ("F64", "f64::from(sample.0)"),
    }
}
