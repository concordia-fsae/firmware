"""Emit generated Rust network types, descriptors, and codec bindings."""

from __future__ import annotations

from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from rust_codegen import (
        RustEncoder,
        RustFaultContext,
        RustMessageDescriptor,
        RustModelContext,
        RustTxSignalDescriptor,
    )


def rust_decode(context: RustModelContext) -> str:
    bus_messages = context["bus_messages"]
    bus_variants = context["bus_variants"]
    extern_getters = context["extern_getters"]
    frame_decoders = context["frame_decoders"]
    parts: list[str] = []
    write = parts.append
    write("""\
/*
 * rust_decode_generated.rs
 * Generated Rust receive decoders and store accessors.
 */
use core::ffi::c_int;

use super::*;
use crate::yamcan::FrameDecodeError;

unsafe extern "C" {
""")
    for decoder in frame_decoders:
        write(
            f"    fn {decoder.symbol}(payload: *const u8, len: u8{decoder.args}) -> bool;\n"
        )
    for getter in extern_getters:
        write(
            f"    fn {getter.symbol}(val: *mut {getter.rust_type}{getter.node_arg}) -> c_int;\n"
        )
    write("""\
}

""")
    for decoder in frame_decoders:
        if decoder.fields:
            write(f"""\
#[repr(C)]
#[derive(Default)]
struct {decoder.symbol}_Values {{
""")
            for name, ty in decoder.fields:
                write(f"    {name}: {ty},\n")
            write("}\n")
    write("""\


""")
    for bus, messages in bus_messages.items():
        for message in messages:
            for signal in message["signals"]:
                write(f"""\
impl {signal["struct_ident"]} {{
    pub fn from_store() -> Self {{
        let mut raw = Default::default();
        unsafe {{ {signal["getter"]}(&mut raw{signal["store_index"]}); }}
        Self({signal["store_value"]})
    }}
}}
""")
            write(f"""\

impl TryFrom<&RxFrame> for {message["struct_ident"]} {{
    type Error = FrameDecodeError;

    fn try_from(message: &RxFrame) -> Result<Self, Self::Error> {{
        if message.remote || message.error || message.bus != Bus::{bus_variants[bus]} || message.arbitration_id != Self::ID {{
            return Err(FrameDecodeError::MessageType);
        }}
        if message.dlc < Self::LEN || message.dlc > 8 {{
            return Err(FrameDecodeError::Length);
        }}
""")
            if message["signals"]:
                write(
                    f'        let mut values = {message["decoder"]}_Values::default();\n'
                )
            write(f"""\
        // The C codec reads at most eight bytes and writes only this frame's fields.
        if !unsafe {{ {message["decoder"]}(message.data.as_ptr(), message.dlc{message["output_args"]}) }} {{
            return Err(FrameDecodeError::Checksum);
        }}
        Ok(Self {{
""")
            for signal in message["signals"]:
                write(
                    f'            {signal["method_name"]}: {signal["decode_value"]},\n'
                )
            write("""\
        })
    }
}
""")
    write("""\

impl From<RxFrame> for RxMessage {
    fn from(frame: RxFrame) -> Self {
        match (frame.bus, frame.arbitration_id) {
""")
    for bus, messages in bus_messages.items():
        for msg in messages:
            write(f"""\
            (Bus::{bus_variants[bus]}, {msg["struct_ident"]}::ID) =>
                match {msg["struct_ident"]}::try_from(&frame) {{
                    Ok(values) => Self::{msg["struct_ident"]}(values, frame),
                    Err(_) => Self::Unhandled(frame),
                }},
""")
    write("""\
            _ => Self::Unhandled(frame),
        }
    }
}

pub fn decode_transmitted_signal(
    bus: Bus,
    message_id: u32,
    data: [u8; 8],
    signal_name: &str,
) -> Option<f64> {
    crate::yamcan::decode_transmitted_signal(
        Network::tx_signal_descriptors(), bus, message_id, data, signal_name,
    )
}
""")
    return "".join(parts)


def _tx_signal(
    bus: str, message: RustMessageDescriptor, signal: RustTxSignalDescriptor
) -> str:
    return f"""\
    TxSignalDescriptor {{
        bus: Bus::{bus},
        message_name: "{message["name"]}",
        message_id: {message["id"]}u32,
        message_len: {message["len"]}u8,
        signal_name: "{signal["name"]}",
        unit: {signal["unit_option"]},
        kind: {signal["kind"]},
        enum_name: {signal["enum_option"]},
        start_bit: {signal["start_bit"]}u8,
        bit_width: {signal["bit_width"]}u8,
        scale: {signal["scale"]}f64,
        offset: {signal["offset"]}f64,
        signed: {signal["signed"]},
        byte_order: ByteOrder::{signal["byte_order"]},
        min: {signal["min"]}f64,
        max: {signal["max"]}f64,
    }},
"""


def rust_descriptors(context: RustModelContext) -> str:
    bus_interfaces = context["bus_interfaces"]
    bus_messages = context["bus_messages"]
    bus_order = context["bus_order"]
    bus_variants = context["bus_variants"]
    codec_bus_messages = context["codec_bus_messages"]
    discrete_enums = context["discrete_enums"]
    tx_bus_messages = context["tx_bus_messages"]
    parts: list[str] = []
    write = parts.append
    write("""\
/*
 * rust_descriptors_generated.rs
 * Generated Rust bus, message, signal, and enum descriptors.
 */
use super::*;
use crate::yamcan::{
    BusDescriptor, BusInterfaceType, ByteOrder, EnumValueDescriptor, MessageDescriptor, SignalKind,
};

static YAMCAN_MESSAGES: &[MessageDescriptor<Bus>] = &[
""")
    for bus in bus_order:
        for message in bus_messages[bus]:
            write(f"""\
    MessageDescriptor {{
        bus: Bus::{bus_variants[bus]},
        name: "{message["name"]}",
        id: {message["id"]}u32,
        len: {message["len"]}u8,
    }},
""")
    write("""\
];

static YAMCAN_SIGNALS: &[SignalDescriptor<Bus>] = &[
""")
    for bus in bus_order:
        for message in bus_messages[bus]:
            for signal in message["signals"]:
                write(f"""\
    SignalDescriptor {{
        id: {signal["struct_ident"]}::ID,
        bus: Bus::{bus_variants[bus]},
        message_name: "{message["name"]}",
        message_id: {message["id"]}u32,
        signal_name: {signal["struct_ident"]}::NAME,
        fqid: "{bus}/{message["name"]}/{signal["name"]}",
        unit: {signal["struct_ident"]}::UNIT,
        kind: {signal["kind"]},
        enum_name: {signal["enum_option"]},
    }},
""")
    write("""\
];

pub use crate::yamcan::ChecksumDescriptor;
pub type TxSignalDescriptor = crate::yamcan::TxSignalDescriptor<Bus>;
pub type MessageCodecDescriptor = crate::yamcan::MessageCodecDescriptor<Bus>;

static YAMCAN_TX_MESSAGES: &[MessageDescriptor<Bus>] = &[
""")
    for bus in bus_order:
        for message in tx_bus_messages[bus]:
            write(f"""\
    MessageDescriptor {{
        bus: Bus::{bus_variants[bus]},
        name: "{message["name"]}",
        id: {message["id"]}u32,
        len: {message["len"]}u8,
    }},
""")
    write("""\
];

static YAMCAN_TX_SIGNALS: &[TxSignalDescriptor] = &[
""")
    for bus in bus_order:
        for message in tx_bus_messages[bus]:
            for signal in message["signals"]:
                write(_tx_signal(bus_variants[bus], message, signal))
    write("""\
];

pub(super) static YAMCAN_SIGNAL_CODECS: &[TxSignalDescriptor] = &[
""")
    for bus in bus_order:
        for message in codec_bus_messages[bus]:
            for signal in message["signals"]:
                write(_tx_signal(bus_variants[bus], message, signal))
    write("""\
];

pub(super) static YAMCAN_MESSAGE_CODECS: &[MessageCodecDescriptor] = &[
""")
    for bus in bus_order:
        for message in codec_bus_messages[bus]:
            write(f"""\
    MessageCodecDescriptor {{
        bus: Bus::{bus_variants[bus]},
        name: "{message["name"]}",
        id: {message["id"]}u32,
        len: {message["len"]}u8,
        checksum: {message["checksum_expr"]},
    }},
""")
    write("""\
];

static YAMCAN_ENUM_VALUES: &[EnumValueDescriptor] = &[
""")
    for enum_name, enum_data in discrete_enums.items():
        for label, _, raw in enum_data["values"]:
            write(f"""\
    EnumValueDescriptor {{
        enum_name: "{enum_name}",
        label: "{label}",
        raw: {raw},
    }},
""")
    write("""\
];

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

static YAMCAN_BUSES: &[BusDescriptor<Bus>] = &[
""")
    for bus in bus_order:
        write(f"""\
    BusDescriptor {{
        name: Bus::{bus_variants[bus]},
        interface_type: BusInterfaceType::{bus_interfaces[bus]},
    }},
""")
    write("""\
];

impl Network {
    /// Signals configured for this frame on the receiving node, before decoding.
    pub fn signals_for(frame: &RxFrame) -> &'static [SignalId] {
        match (frame.bus, frame.arbitration_id) {
""")
    for bus, messages in bus_messages.items():
        for msg in messages:
            write(
                f'            (Bus::{bus_variants[bus]}, {msg["struct_ident"]}::ID) => {msg["struct_ident"]}::SIGNALS,\n'
            )
    write("""\
            _ => &[],
        }
    }
}
""")
    return "".join(parts)


def rust_encode(tx_encoders: tuple[RustEncoder, ...]) -> str:
    parts: list[str] = []
    write = parts.append
    write("""\
/*
 * rust_encode_generated.rs
 * Generated Rust transmit encoders.
 */
use super::*;
use super::descriptors::{YAMCAN_MESSAGE_CODECS, YAMCAN_SIGNAL_CODECS};
use super::tx::*;
use crate::yamcan::{CanFrame, Message, MessageDescriptor};

""")
    for encoder in tx_encoders:
        write(f"""\
    impl {encoder.rust_type} {{
        pub fn encode(&self{encoder.counter_parameter}) -> Message {{
            Message::from_encoded(Bus::{encoder.rust_bus}, self.encode_frame({encoder.counter_value}))
        }}

        pub fn encode_frame(&self{encoder.counter_parameter}) -> CanFrame {{
            unsafe extern "C" {{
                fn {encoder.symbol}({encoder.args});
            }}
            let mut frame = CanFrame::default();
            unsafe {{ {encoder.symbol}({encoder.call}); }}
            frame
        }}
    }}

""")
    write("""\

pub fn encode_transmitted_signal(
    bus: Bus,
    message_name: &str,
    data: &mut [u8; 8],
    signal_name: &str,
    value: f64,
) -> Option<MessageDescriptor<Bus>> {
    crate::yamcan::encode_transmitted_signal(
        YAMCAN_SIGNAL_CODECS, YAMCAN_MESSAGE_CODECS, bus, message_name, data, signal_name, value,
    )
}
""")
    return "".join(parts)


def rust_faults(context: RustFaultContext) -> str:
    fault_count = context["fault_count"]
    faults_received = context["faults_received"]
    faults_sent = context["faults_sent"]
    parts: list[str] = []
    write = parts.append
    write("""\
/*
 * rust_faults_generated.rs
 * Generated Rust fault identifiers.
 */


""")
    if faults_sent:
        write("""\
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum FmFault {
""")
        for fault, variant, index in faults_sent:
            write(f"    {variant} = {index},\n")
        write("""\
}

impl FmFault {
    pub fn from_raw(value: i32) -> Option<Self> {
        match value {
""")
        for fault, variant, index in faults_sent:
            write(f"            {index} => Some(Self::{variant}),\n")
        write("""\
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
""")
        for fault, variant, index in faults_sent:
            write(f'            Self::{variant} => "{fault}",\n')
        write(f"""\
        }}
    }}

    pub fn as_raw(self) -> i32 {{
        self as i32
    }}
}}

impl core::convert::TryFrom<i32> for FmFault {{
    type Error = i32;

    fn try_from(value: i32) -> Result<Self, Self::Error> {{
        Self::from_raw(value).ok_or(value)
    }}
}}

impl From<FmFault> for i32 {{
    fn from(value: FmFault) -> Self {{
        value.as_raw()
    }}
}}

pub const FM_FAULT_COUNT: i32 = {fault_count};
""")
    else:
        write("pub const FM_FAULT_COUNT: i32 = 0;\n")
    if faults_received:
        write("""\

pub mod received_fault {
""")
        for faults in faults_received:
            for fault, index in faults:
                write(f"    pub const {fault}: i32 = {index};\n")
        write("}\n")
    return "".join(parts)


def rust_model(context: RustModelContext) -> str:
    bus_messages = context["bus_messages"]
    bus_order = context["bus_order"]
    bus_variants = context["bus_variants"]
    discrete_enums = context["discrete_enums"]
    frame_accessors = context["frame_accessors"]
    rust_tx_types = context["rust_tx_types"]
    parts: list[str] = []
    write = parts.append
    write("""\
/*
 * rust_model_generated.rs
 * Generated Rust network types and descriptors.
 */

use crate::SignalMeasurement;
use crate::yamcan::{
    NetworkBus,
    RxFrame,
    SignalDescriptor,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Bus {
""")
    for bus in bus_order:
        write(f"    {bus_variants[bus]},\n")
    write("""\
}

impl NetworkBus for Bus {
    fn as_str(self) -> &'static str {
        match self {
""")
    for bus in bus_order:
        write(f'            Self::{bus_variants[bus]} => "{bus}",\n')
    write("""\
        }
    }
}

""")
    for enum_name, enum_data in discrete_enums.items():
        write(f"""\
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum {enum_data["type_name"]} {{
""")
        for label, variant, raw in enum_data["values"]:
            write(f"    {variant} = {raw},\n")
        write(f"""\
}}

impl {enum_data["type_name"]} {{
    pub fn from_raw(value: i32) -> Option<Self> {{
        match value {{
""")
        for label, variant, raw in enum_data["values"]:
            write(f"            {raw} => Some(Self::{variant}),\n")
        write("""\
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
""")
        for label, variant, raw in enum_data["values"]:
            write(f'            Self::{variant} => "{label}",\n')
        write(f"""\
        }}
    }}

    pub fn as_raw(self) -> i32 {{
        self as i32
    }}
}}

impl core::convert::TryFrom<i32> for {enum_data["type_name"]} {{
    type Error = i32;

    fn try_from(value: i32) -> Result<Self, Self::Error> {{
        Self::from_raw(value).ok_or(value)
    }}
}}

impl From<{enum_data["type_name"]}> for i32 {{
    fn from(value: {enum_data["type_name"]}) -> Self {{
        value.as_raw()
    }}
}}

""")
    write("""\

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SignalId {
""")
    for bus in bus_order:
        for message in bus_messages[bus]:
            for signal in message["signals"]:
                write(f'    {signal["variant"]},\n')
    write("""\
}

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

""")
    for bus in bus_order:
        for message in bus_messages[bus]:
            for signal in message["signals"]:
                write(f"""\
#[derive(Clone, Copy, Debug)]
pub struct {signal["struct_ident"]}(pub {signal["field_type"]});

impl {signal["struct_ident"]} {{
    pub const NAME: &'static str = "{signal["name"]}";
    pub const UNIT: Option<&'static str> = {signal["unit_option"]};
    pub const ID: SignalId = SignalId::{signal["variant"]};
}}

impl From<{signal["struct_ident"]}> for SignalMeasurement {{
    fn from(sample: {signal["struct_ident"]}) -> Self {{
        let id = {signal["struct_ident"]}::ID;
""")
                if signal["enum_type"]:
                    write(f"""\
        Self::Enum {{
            signal: id,
            raw: sample.0.map(i32::from),
            label: sample.0.map({signal["enum_type"]}::as_str),
        }}
""")
                elif signal["measurement_kind"] == "Boolean":
                    write("        Self::Bool(id, sample.0)\n")
                elif signal["measurement_kind"] == "Unsigned":
                    write("        Self::U64(id, u64::from(sample.0))\n")
                elif signal["measurement_kind"] == "Signed":
                    write("        Self::I64(id, i64::from(sample.0))\n")
                else:
                    write("        Self::F64(id, f64::from(sample.0))\n")
                write("""\
    }
}
""")
            write(f"""\

#[derive(Clone, Debug)]
pub struct {message["struct_ident"]} {{
""")
            for signal in message["signals"]:
                write(f'    pub {signal["method_name"]}: {signal["field_type"]},\n')
            write(f"""\
}}

impl {message["struct_ident"]} {{
    pub const NAME: &'static str = "{message["name"]}";
    pub const ID: u32 = {message["id"]}u32;
    const LEN: u8 = {message["len"]}u8;
    pub const SIGNALS: &'static [SignalId] = &[
""")
            for signal in message["signals"]:
                write(f'        SignalId::{signal["variant"]},\n')
            write("""\
    ];

""")
            for signal in message["signals"]:
                write(f"""\
    pub fn {signal["method_name"]}_signal(&self) -> {signal["struct_ident"]} {{
        {signal["struct_ident"]}(self.{signal["method_name"]})
    }}
""")
            write(f"""\
}}

impl {message["struct_ident"]} {{
    pub fn measurements(&self) -> Vec<SignalMeasurement> {{
        let mut out = Vec::new();
""")
            for signal in message["signals"]:
                write(
                    f'        out.push(self.{signal["method_name"]}_signal().into());\n'
                )
            write("""\
        out
    }
}

""")
    write("""\

/// A decoded message configured for this receiving node.
#[derive(Clone, Debug)]
pub enum RxMessage {
""")
    for messages in bus_messages.values():
        for msg in messages:
            write(f'    {msg["struct_ident"]}({msg["struct_ident"]}, RxFrame),\n')
    write("""\
    Unhandled(RxFrame),
}

impl RxMessage {
""")
    for signature in frame_accessors:
        write(f"""\
    pub fn {signature} {{
        match self {{
""")
        for messages in bus_messages.values():
            for msg in messages:
                write(f'            Self::{msg["struct_ident"]}(_, frame) => frame,\n')
        write("""\
            Self::Unhandled(frame) => frame,
        }
    }

""")
    write("""\
    pub fn name(&self) -> Option<&'static str> {
        match self {
""")
    for messages in bus_messages.values():
        for msg in messages:
            write(
                f'            Self::{msg["struct_ident"]}(..) => Some({msg["struct_ident"]}::NAME),\n'
            )
    write("""\
            Self::Unhandled(_) => None,
        }
    }

    pub fn sender(&self) -> Option<&'static str> {
        match self {
""")
    for messages in bus_messages.values():
        for msg in messages:
            write(
                f'            Self::{msg["struct_ident"]}(..) => Some("{msg["sender"]}"),\n'
            )
    write("""\
            Self::Unhandled(_) => None,
        }
    }

    /// A fault report returns its active signals, including an empty list when all are clear.
    pub fn active_faults(&self) -> Option<Vec<SignalMeasurement>> {
        match self {
""")
    for messages in bus_messages.values():
        for msg in messages:
            if msg["has_fault_signals"]:
                write(f"""\
            Self::{msg["struct_ident"]}(message, _) => {{
                let mut faults = Vec::new();
""")
                for signal in msg["signals"]:
                    write(f"""\
                if message.{signal["method_name"]} == Some(FaultStatus::FAULT) {{
                    faults.push(message.{signal["method_name"]}_signal().into());
                }}
""")
                write("""\
                Some(faults)
            }
""")
            elif msg["fault_message"]:
                write(
                    f'            Self::{msg["struct_ident"]}(..) => Some(Vec::new()),\n'
                )
    write("""\
            _ => None,
        }
    }

    pub fn measurements(&self) -> Vec<SignalMeasurement> {
        match self {
""")
    for messages in bus_messages.values():
        for msg in messages:
            write(
                f'            Self::{msg["struct_ident"]}(message, _) => message.measurements(),\n'
            )
    write("""\
            Self::Unhandled(_) => Vec::new(),
        }
    }
}

/// Complete caller-owned transmit values. Each encoder returns the wire ID,
/// DLC and bytes, and can be used independently of the firmware scheduler.
pub mod tx {
    use super::*;

""")
    for msg in rust_tx_types:
        write(f"""\
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct {msg["rust_type"]} {{
""")
        for f in msg["signals"]:
            write(f'        pub {f["member"]}: {f["field_type"]},\n')
        write(f"""\
    }}

    impl {msg["rust_type"]} {{
        pub const ID: u32 = {msg["hex_id"]};
        pub const DLC: u8 = {msg["len"]};
    }}
""")
    write("""\
}

pub struct Network;

mod descriptors {
    include!("rust_descriptors_generated.rs");
}

mod decode {
    include!("rust_decode_generated.rs");
}

mod encode {
    include!("rust_encode_generated.rs");
}

pub use descriptors::{ChecksumDescriptor, MessageCodecDescriptor, TxSignalDescriptor};
pub use decode::decode_transmitted_signal;
pub use encode::encode_transmitted_signal;
""")
    return "".join(parts)


def rust_routes(context: RustModelContext) -> str:
    forward_routes = context["forward_routes"]
    parts: list[str] = []
    write = parts.append
    write("""\
/*
 * rust_routes_generated.rs
 * Generated forwarding routes for the configured node.
 */

use crate::forward::ForwardRoute;
""")
    if forward_routes:
        write("""\
use crate::forward::ForwardPolicy;
use crate::rust_model_generated::Bus;
""")
    write("""\

pub(crate) static ROUTES: &[ForwardRoute] = &[
""")
    for route in forward_routes:
        write(f"""\
    ForwardRoute {{
        source_bus: Bus::{route["source_variant"]},
        dest_bus: Bus::{route["dest_variant"]},
        policy: ForwardPolicy::{route["policy"]},
        bridged_ids: &[{route["bridged_ids"]}],
    }},
""")
    write("];\n")
    return "".join(parts)
