/*
 * rust_model_generated.rs
 * Generated Rust message and signal descriptors.
 */

<%!
from collections import OrderedDict

TYPE_MAP = {
    "float32_t": "f32",
    "float64_t": "f64",
    "uint8_t": "u8",
    "uint16_t": "u16",
    "uint32_t": "u32",
    "uint64_t": "u64",
    "int8_t": "i8",
    "int16_t": "i16",
    "int32_t": "i32",
    "int64_t": "i64",
    "bool": "bool",
}


def rust_type_for(signal):
    if signal.discrete_values:
        return "c_int"
    if signal.is_boolean():
        return "bool"
    return TYPE_MAP.get(signal.datatype.name, "f64")


def sanitize_ident(name):
    chars = []
    for ch in name:
        if ch.isalnum():
            chars.append(ch)
        else:
            chars.append("_")

    ident = "".join(chars).strip("_")
    if not ident:
        ident = "value"
    if ident[0].isdigit():
        ident = "_" + ident
    return ident


def rust_pascal(name):
    sanitized = sanitize_ident(name)
    parts = []
    current = ""
    for idx, ch in enumerate(sanitized):
        if ch == "_":
            if current:
                parts.append(current)
                current = ""
            continue
        if (
            current
            and ch.isupper()
            and (current[-1].islower() or (idx + 1 < len(sanitized) and sanitized[idx + 1].islower()))
        ):
            parts.append(current)
            current = ch
            continue
        current += ch

    if current:
        parts.append(current)

    if not parts:
        return "Value"
    return "".join(part[:1].upper() + part[1:] for part in parts)
%>
<%
bus_order = []
bus_messages = OrderedDict()
tx_bus_messages = OrderedDict()
codec_bus_messages = OrderedDict()
frame_decoders = OrderedDict()
extern_getters = OrderedDict()
discrete_enums = OrderedDict()

def codec_signal_entries(message):
    signal_entries = []
    for signal in message.signal_objs.values():
        if signal.validation_role.name != "none":
            continue

        if signal.discrete_values:
            enum_type = rust_pascal(signal.discrete_values.name)
            discrete_enums.setdefault(
                signal.discrete_values.name,
                {
                    "type_name": enum_type,
                    "values": list(signal.discrete_values.values.items()),
                },
            )
            signal_kind = "SignalKind::Enum"
        elif signal.is_boolean():
            enum_type = None
            signal_kind = "SignalKind::Boolean"
        else:
            enum_type = None
            signal_kind = "SignalKind::Numeric"

        signal_entries.append(
            {
                "name": signal.name,
                "enum_name": signal.discrete_values.name if signal.discrete_values else None,
                "enum_type": enum_type,
                "unit": signal.unit.name if signal.unit else "",
                "kind": signal_kind,
                "start_bit": signal.start_bit,
                "bit_width": signal.native_representation.bit_width,
                "scale": float(signal.scale),
                "offset": float(signal.offset),
                "signed": "true" if signal.native_representation.signedness.name == "signed" else "false",
                "min": float(signal.native_representation.range.min),
                "max": float(signal.native_representation.range.max),
            }
        )
    return signal_entries

def codec_message_entry(bus, message_name, message):
    checksum = None
    if message.checksum_sig is not None:
        checksum = {
            "start_bit": message.checksum_sig.start_bit,
            "bit_width": message.checksum_sig.native_representation.bit_width,
            "crc": message.crc32(),
        }
    return {
        "ident": f"{bus}_{message_name}".upper(),
        "name": message_name,
        "id": message.id,
        "len": message.length_bytes,
        "checksum": checksum,
        "signals": codec_signal_entries(message),
    }

for node in nodes:
    for bus in node.on_buses:
        if bus not in bus_messages:
            bus_messages[bus] = []
            bus_order.append(bus)
        if bus not in codec_bus_messages:
            codec_bus_messages[bus] = []

        seen_message_idents = {message["ident"] for message in bus_messages[bus]}
        seen_tx_message_idents = {message["ident"] for message in tx_bus_messages.get(bus, [])}
        seen_codec_message_idents = {message["ident"] for message in codec_bus_messages[bus]}
        for message_name, message in node.received_msgs.items():
            if (bus, message_name) not in node.rx_fields_by_source:
                continue

            duplicate_msg = message.node_ref.duplicateNode
            msg_alias = message.node_ref.alias if duplicate_msg else None
            msg_suffix = message.name.split('_', 1)[1] if duplicate_msg else message.name
            msg_display = f"{msg_alias}_{msg_suffix}" if msg_alias else message.name
            msg_ident = f"{bus}_{msg_display}".upper()
            if msg_ident in seen_message_idents:
                continue

            signal_entries = []
            for signal in node.rx_value_fields(bus, message):
                signal_name = signal.name
                sig_suffix = signal_name.split('_', 1)[1]
                getter_suffix = signal.name if not duplicate_msg else f"{message.node_ref.name.upper()}_{sig_suffix}"
                rust_type = rust_type_for(signal)

                if signal.discrete_values:
                    enum_type = rust_pascal(signal.discrete_values.name)
                    discrete_enums.setdefault(
                        signal.discrete_values.name,
                        {
                            "type_name": enum_type,
                            "values": list(signal.discrete_values.values.items()),
                        },
                    )
                else:
                    enum_type = None

                getter_symbol = f"CANRX_{bus.upper()}_get_{getter_suffix}"
                getter_key = (getter_symbol, rust_type, duplicate_msg)
                extern_getters.setdefault(
                    getter_key,
                    {
                        "symbol": getter_symbol,
                        "rust_type": rust_type,
                        "duplicate": duplicate_msg,
                    },
                )

                field_type = f"Option<{enum_type}>" if enum_type else rust_type
                if duplicate_msg:
                    sig_display = f"{message.node_ref.alias}_{sig_suffix}"
                    method_source = sig_suffix
                else:
                    sig_display = signal.name
                    method_source = signal.name

                method_name = sanitize_ident(method_source)
                signal_struct_ident = f"{msg_ident}_{sanitize_ident(sig_display).upper()}_SIGNAL"
                if enum_type:
                    signal_kind = "SignalKind::Enum"
                elif field_type == "bool":
                    signal_kind = "SignalKind::Boolean"
                else:
                    signal_kind = "SignalKind::Numeric"

                signal_entries.append(
                    {
                        "name": sig_display,
                        "unit": signal.unit.name if signal.unit else "",
                        "getter": getter_symbol,
                        "node_id": message.node_ref.offset if duplicate_msg else None,
                        "method_name": method_name,
                        "struct_ident": signal_struct_ident,
                        "variant": rust_pascal(f"{bus}_{msg_display}_{sig_suffix}"),
                        "enum_type": enum_type,
                        "enum_name": signal.discrete_values.name if signal.discrete_values else None,
                        "field_type": field_type,
                        "kind": signal_kind,
                        "raw_type": rust_type,
                    }
                )

            message_struct_ident = rust_pascal(f"{bus}_{msg_display}")
            decoder = f"CANRX_{bus.upper()}_decodeFrame_{message.name}"
            if any(field["enum_type"] for field in signal_entries):
                decoder += "_rust"
            frame_decoders[decoder] = signal_entries
            bus_messages[bus].append(
                {
                    "decoder": decoder,
                    "ident": msg_ident,
                    "name": msg_display,
                    "sender": message.node_ref.alias,
                    "fault_message": message.fault_message,
                    "id": message.id,
                    "len": message.length_bytes,
                    "signals": signal_entries,
                    "struct_ident": message_struct_ident,
                }
            )
            seen_message_idents.add(msg_ident)
            if msg_ident not in seen_codec_message_idents:
                codec_bus_messages[bus].append(codec_message_entry(bus, msg_display, message))
                seen_codec_message_idents.add(msg_ident)

        if bus not in tx_bus_messages:
            tx_bus_messages[bus] = []
        for message_name, message in node.messages.items():
            if bus not in message.source_buses:
                continue

            msg_ident = f"{bus}_{message.name}".upper()
            if msg_ident in seen_tx_message_idents:
                continue

            signal_entries = []
            for signal in message.signal_objs.values():
                if signal.validation_role.name != "none":
                    continue

                if signal.discrete_values:
                    enum_type = rust_pascal(signal.discrete_values.name)
                    discrete_enums.setdefault(
                        signal.discrete_values.name,
                        {
                            "type_name": enum_type,
                            "values": list(signal.discrete_values.values.items()),
                        },
                    )
                    signal_kind = "SignalKind::Enum"
                elif signal.is_boolean():
                    enum_type = None
                    signal_kind = "SignalKind::Boolean"
                else:
                    enum_type = None
                    signal_kind = "SignalKind::Numeric"

                signal_entries.append(
                    {
                        "name": signal.name,
                        "member": message.rx_name(signal.name),
                        "field_type": enum_type or rust_type_for(signal),
                        "enum_name": signal.discrete_values.name if signal.discrete_values else None,
                        "enum_type": enum_type,
                        "unit": signal.unit.name if signal.unit else "",
                        "kind": signal_kind,
                        "start_bit": signal.start_bit,
                        "bit_width": signal.native_representation.bit_width,
                        "scale": float(signal.scale),
                        "offset": float(signal.offset),
                        "signed": "true" if signal.native_representation.signedness.name == "signed" else "false",
                        "min": float(signal.native_representation.range.min),
                        "max": float(signal.native_representation.range.max),
                    }
                )

            tx_bus_messages[bus].append(
                {
                    "ident": msg_ident,
                    "encode": f"CANTX_{bus.upper()}_encode_{message.tx_id_name()}",
                    "counter": message.counter_sig is not None,
                    "forwarded": message.from_bridge,
                    "name": message.name,
                    "id": message.id,
                    "len": message.length_bytes,
                    "signals": signal_entries,
                }
            )
            seen_tx_message_idents.add(msg_ident)
            if msg_ident not in seen_codec_message_idents:
                codec_bus_messages[bus].append(codec_message_entry(bus, message.name, message))
                seen_codec_message_idents.add(msg_ident)
%>\
use core::ffi::c_int;

use crate::SignalMeasurement;
use crate::yamcan::{
    FrameDecodeError,
    BusDescriptor,
    BusInterfaceType,
    EnumValueDescriptor,
    MessageDescriptor,
    NetworkBus,
    RxFrame,
    SignalDescriptor,
    SignalKind,
};

unsafe extern "C" {
%for decoder, fields in frame_decoders.items():
  %if any(field["enum_type"] for field in fields):
    fn ${decoder}(payload: *const u8, len: u8, ${", ".join(f"field{i}: *mut {f['raw_type']}" for i, f in enumerate(fields))}) -> bool;
  %else:
    fn ${decoder}(payload: *const u8, len: u8${f", values: *mut {decoder}_Values" if fields else ""}) -> bool;
  %endif
%endfor
%for getter in extern_getters.values():
    fn ${getter["symbol"]}(val: *mut ${getter["rust_type"]}${', node_id: u8' if getter["duplicate"] else ''}) -> c_int;
%endfor
}

%for decoder, fields in frame_decoders.items():
  %if fields:
#[repr(C)]
#[derive(Default)]
struct ${decoder}_Values {
    %for i, field in enumerate(fields):
    field${i}: ${field["raw_type"]},
    %endfor
}
  %endif
%endfor

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Bus {
%for bus in bus_order:
    ${rust_pascal(bus)},
%endfor
}

impl NetworkBus for Bus {
    fn as_str(self) -> &'static str {
        match self {
%for bus in bus_order:
            Self::${rust_pascal(bus)} => "${bus}",
%endfor
        }
    }
}

%for enum_name, enum_data in discrete_enums.items():
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum ${enum_data["type_name"]} {
    %for label, raw in enum_data["values"]:
    ${rust_pascal(label)} = ${raw},
    %endfor
}

impl ${enum_data["type_name"]} {
    pub fn from_raw(value: i32) -> Option<Self> {
        match value {
        %for label, raw in enum_data["values"]:
            ${raw} => Some(Self::${rust_pascal(label)}),
        %endfor
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
        %for label, raw in enum_data["values"]:
            Self::${rust_pascal(label)} => "${label}",
        %endfor
        }
    }

    pub fn as_raw(self) -> i32 {
        self as i32
    }
}

impl core::convert::TryFrom<i32> for ${enum_data["type_name"]} {
    type Error = i32;

    fn try_from(value: i32) -> Result<Self, Self::Error> {
        Self::from_raw(value).ok_or(value)
    }
}

impl From<${enum_data["type_name"]}> for i32 {
    fn from(value: ${enum_data["type_name"]}) -> Self {
        value.as_raw()
    }
}

%endfor

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SignalId {
%for bus in bus_order:
  %for message in bus_messages[bus]:
    %for signal in message["signals"]:
    ${signal["variant"]},
    %endfor
  %endfor
%endfor
}

impl SignalId {
    pub fn all() -> impl Iterator<Item = Self> {
        YAMCAN_SIGNALS.iter().map(|descriptor| descriptor.id)
    }

    pub fn descriptor(self) -> &'static SignalDescriptor<Bus> {
        &YAMCAN_SIGNALS[self as usize]
    }

    pub fn name(self) -> &'static str {
        self.descriptor().signal_name
    }

    pub fn unit(self) -> Option${"<"}&'static str> {
        self.descriptor().unit
    }
}

%for bus in bus_order:
  %for message in bus_messages[bus]:
    %for signal in message["signals"]:
#[derive(Clone, Copy, Debug)]
pub struct ${signal["struct_ident"]}(pub ${signal["field_type"]});

impl ${signal["struct_ident"]} {
    pub const NAME: &'static str = "${signal["name"]}";
    pub const UNIT: Option${"<"}&'static str> = ${'None' if signal["unit"] == '' else 'Some("' + signal["unit"] + '")'};
    pub const ID: SignalId = SignalId::${signal["variant"]};

    pub fn from_store() -> Self {
        let mut raw = Default::default();
        unsafe { ${signal["getter"]}(&mut raw${', ' + str(signal["node_id"]) + 'u8' if signal["node_id"] is not None else ''}); }
        Self(${signal["enum_type"] + "::from_raw(raw)" if signal["enum_type"] else "raw"})
    }
}

impl From<${signal["struct_ident"]}> for SignalMeasurement {
    fn from(sample: ${signal["struct_ident"]}) -> Self {
        let id = ${signal["struct_ident"]}::ID;
        %if signal["enum_type"]:
        Self::Enum {
            signal: id,
            raw: sample.0.map(i32::from),
            label: sample.0.map(${signal["enum_type"]}::as_str),
        }
        %elif signal["field_type"] == "bool":
        Self::Bool(id, sample.0)
        %elif signal["field_type"].startswith("u"):
        Self::U64(id, u64::from(sample.0))
        %elif signal["field_type"].startswith("i"):
        Self::I64(id, i64::from(sample.0))
        %else:
        Self::F64(id, f64::from(sample.0))
        %endif
    }
}
    %endfor

#[derive(Clone, Debug)]
pub struct ${message["struct_ident"]} {
    %for signal in message["signals"]:
    pub ${signal["method_name"]}: ${signal["field_type"]},
    %endfor
}

impl ${message["struct_ident"]} {
    pub const NAME: &'static str = "${message["name"]}";
    pub const ID: u32 = ${message["id"]}u32;
    const LEN: u8 = ${message["len"]}u8;
    pub const SIGNALS: &'static [SignalId] = &[
    %for signal in message["signals"]:
        SignalId::${signal["variant"]},
    %endfor
    ];

    %for signal in message["signals"]:
    pub fn ${signal["method_name"]}_signal(&self) -> ${signal["struct_ident"]} {
        ${signal["struct_ident"]}(self.${signal["method_name"]})
    }
    %endfor
}

impl TryFrom${"<"}&RxFrame> for ${message["struct_ident"]} {
    type Error = FrameDecodeError;

    fn try_from(message: &RxFrame) -> Result<Self, Self::Error> {
        if message.remote || message.error || message.bus != Bus::${rust_pascal(bus)} || message.arbitration_id != Self::ID {
            return Err(FrameDecodeError::MessageType);
        }
        if message.dlc < Self::LEN || message.dlc > 8 {
            return Err(FrameDecodeError::Length);
        }
        %if message["signals"]:
        let mut values = ${message["decoder"]}_Values::default();
        %endif
        // The C codec reads at most eight bytes and writes only this frame's fields.
<%
    fields = message["signals"]
    output_args = "".join(f", &mut values.field{i}" for i in range(len(fields))) if any(f["enum_type"] for f in fields) else (", &mut values" if fields else "")
%>\
        if !unsafe { ${message["decoder"]}(message.data.as_ptr(), message.dlc${output_args}) } {
            return Err(FrameDecodeError::Checksum);
        }
        Ok(Self {
            %for i, signal in enumerate(message["signals"]):
            ${signal["method_name"]}: ${signal["enum_type"] + "::from_raw(values.field" + str(i) + ")" if signal["enum_type"] else "values.field" + str(i)},
            %endfor
        })
    }
}

impl ${message["struct_ident"]} {
    pub fn measurements(&self) -> Vec<SignalMeasurement> {
        let mut out = Vec::new();
        %for signal in message["signals"]:
        out.push(self.${signal["method_name"]}_signal().into());
        %endfor
        out
    }
}

  %endfor
%endfor

static YAMCAN_MESSAGES: &[MessageDescriptor<Bus>] = &[
%for bus in bus_order:
  %for message in bus_messages[bus]:
    MessageDescriptor {
        bus: Bus::${rust_pascal(bus)},
        name: "${message["name"]}",
        id: ${message["id"]}u32,
        len: ${message["len"]}u8,
    },
  %endfor
%endfor
];

static YAMCAN_SIGNALS: &[SignalDescriptor<Bus>] = &[
%for bus in bus_order:
  %for message in bus_messages[bus]:
    %for signal in message["signals"]:
    SignalDescriptor {
        id: ${signal["struct_ident"]}::ID,
        bus: Bus::${rust_pascal(bus)},
        message_name: "${message["name"]}",
        message_id: ${message["id"]}u32,
        signal_name: ${signal["struct_ident"]}::NAME,
        fqid: "${bus}/${message["name"]}/${signal["name"]}",
        unit: ${signal["struct_ident"]}::UNIT,
        kind: ${signal["kind"]},
        enum_name: ${'Some("' + signal["enum_name"] + '")' if signal["enum_name"] else 'None'},
    },
    %endfor
  %endfor
%endfor
];

/// A decoded message configured for this receiving node.
#[derive(Clone, Debug)]
pub enum RxMessage {
%for messages in bus_messages.values():
  %for msg in messages:
    ${msg["struct_ident"]}(${msg["struct_ident"]}, RxFrame),
  %endfor
%endfor
    Unhandled(RxFrame),
}

impl RxMessage {
%for signature in ("frame(&self) -> &RxFrame", "into_frame(self) -> RxFrame"):
    pub fn ${signature} {
        match self {
%for messages in bus_messages.values():
  %for msg in messages:
            Self::${msg["struct_ident"]}(_, frame) => frame,
  %endfor
%endfor
            Self::Unhandled(frame) => frame,
        }
    }

%endfor
    pub fn name(&self) -> Option${"<"}&'static str> {
        match self {
%for messages in bus_messages.values():
  %for msg in messages:
            Self::${msg["struct_ident"]}(..) => Some(${msg["struct_ident"]}::NAME),
  %endfor
%endfor
            Self::Unhandled(_) => None,
        }
    }

    pub fn sender(&self) -> Option${"<"}&'static str> {
        match self {
%for messages in bus_messages.values():
  %for msg in messages:
            Self::${msg["struct_ident"]}(..) => Some("${msg["sender"]}"),
  %endfor
%endfor
            Self::Unhandled(_) => None,
        }
    }

    /// A fault report returns its active signals, including an empty list when all are clear.
    pub fn active_faults(&self) -> Option<Vec<SignalMeasurement>> {
        match self {
%for messages in bus_messages.values():
  %for msg in messages:
    %if msg["fault_message"] and msg["signals"]:
            Self::${msg["struct_ident"]}(message, _) => {
                let mut faults = Vec::new();
      %for signal in msg["signals"]:
                if message.${signal["method_name"]} == Some(FaultStatus::FAULT) {
                    faults.push(message.${signal["method_name"]}_signal().into());
                }
      %endfor
                Some(faults)
            }
    %elif msg["fault_message"]:
            Self::${msg["struct_ident"]}(..) => Some(Vec::new()),
    %endif
  %endfor
%endfor
            _ => None,
        }
    }

    pub fn measurements(&self) -> Vec<SignalMeasurement> {
        match self {
%for messages in bus_messages.values():
  %for msg in messages:
            Self::${msg["struct_ident"]}(message, _) => message.measurements(),
  %endfor
%endfor
            Self::Unhandled(_) => Vec::new(),
        }
    }
}

impl From<RxFrame> for RxMessage {
    fn from(frame: RxFrame) -> Self {
        match (frame.bus, frame.arbitration_id) {
%for bus, messages in bus_messages.items():
  %for msg in messages:
            (Bus::${rust_pascal(bus)}, ${msg["struct_ident"]}::ID) =>
                match ${msg["struct_ident"]}::try_from(&frame) {
                    Ok(values) => Self::${msg["struct_ident"]}(values, frame),
                    Err(_) => Self::Unhandled(frame),
                },
  %endfor
%endfor
            _ => Self::Unhandled(frame),
        }
    }
}

impl Network {
    /// Signals configured for this frame on the receiving node, before decoding.
    pub fn signals_for(frame: &RxFrame) -> &'static [SignalId] {
        match (frame.bus, frame.arbitration_id) {
%for bus, messages in bus_messages.items():
  %for msg in messages:
            (Bus::${rust_pascal(bus)}, ${msg["struct_ident"]}::ID) => ${msg["struct_ident"]}::SIGNALS,
  %endfor
%endfor
            _ => &[],
        }
    }
}

/// Complete caller-owned transmit values. Each encoder returns the wire ID,
/// DLC and bytes, and can be used independently of the firmware scheduler.
pub mod tx {
    use super::*;
    use crate::yamcan::CanFrame;

%for bus, messages in tx_bus_messages.items():
  %for msg in messages:
    %if not msg["forwarded"]:
<%
    fields = msg["signals"]
    has_enum = any(f["enum_type"] for f in fields)
    ty = rust_pascal(bus + "_" + msg["name"])
    symbol = msg["encode"] + ("_rust" if has_enum else "")
    ffi = ([f"v{i}: " + ("i32" if f["enum_type"] else f["field_type"]) for i, f in enumerate(fields)] if has_enum
           else ([f"values: *const {ty}"] if fields else []))
    args = (["self." + f["member"] + (".as_raw()" if f["enum_type"] else "") for f in fields] if has_enum
            else (["self"] if fields else []))
    if msg["counter"]:
        ffi.append("counter: u8")
        args.append("counter")
%>\
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct ${ty} {
      %for f in fields:
        pub ${f["member"]}: ${f["field_type"]},
      %endfor
    }

    impl ${ty} {
        pub const ID: u32 = ${hex(msg["id"])};
        pub const DLC: u8 = ${msg["len"]};

        pub fn encode(&self${", counter: u8" if msg["counter"] else ""}) -> CanFrame {
            unsafe extern "C" {
                fn ${symbol}(${", ".join(ffi + ["frame: *mut CanFrame"])});
            }
            let mut frame = CanFrame::default();
            unsafe { ${symbol}(${", ".join(args + ["&mut frame"])}); }
            frame
        }
    }

    %endif
  %endfor
%endfor
}

#[derive(Clone, Copy, Debug)]
pub struct TxSignalDescriptor {
    pub bus: Bus,
    pub message_name: &'static str,
    pub message_id: u32,
    pub message_len: u8,
    pub signal_name: &'static str,
    pub unit: Option${"<"}&'static str>,
    pub kind: SignalKind,
    pub enum_name: Option${"<"}&'static str>,
    pub start_bit: u8,
    pub bit_width: u8,
    pub scale: f64,
    pub offset: f64,
    pub signed: bool,
    pub min: f64,
    pub max: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct ChecksumDescriptor {
    pub start_bit: u8,
    pub bit_width: u8,
    pub crc: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct MessageCodecDescriptor {
    pub bus: Bus,
    pub name: &'static str,
    pub id: u32,
    pub len: u8,
    pub checksum: Option<ChecksumDescriptor>,
}

static YAMCAN_TX_MESSAGES: &[MessageDescriptor<Bus>] = &[
%for bus in bus_order:
  %for message in tx_bus_messages.get(bus, []):
    MessageDescriptor {
        bus: Bus::${rust_pascal(bus)},
        name: "${message["name"]}",
        id: ${message["id"]}u32,
        len: ${message["len"]}u8,
    },
  %endfor
%endfor
];

static YAMCAN_TX_SIGNALS: &[TxSignalDescriptor] = &[
%for bus in bus_order:
  %for message in tx_bus_messages.get(bus, []):
    %for signal in message["signals"]:
    TxSignalDescriptor {
        bus: Bus::${rust_pascal(bus)},
        message_name: "${message["name"]}",
        message_id: ${message["id"]}u32,
        message_len: ${message["len"]}u8,
        signal_name: "${signal["name"]}",
        unit: ${'None' if signal["unit"] == '' else 'Some("' + signal["unit"] + '")'},
        kind: ${signal["kind"]},
        enum_name: ${'Some("' + signal["enum_name"] + '")' if signal["enum_name"] else 'None'},
        start_bit: ${signal["start_bit"]}u8,
        bit_width: ${signal["bit_width"]}u8,
        scale: ${signal["scale"]}f64,
        offset: ${signal["offset"]}f64,
        signed: ${signal["signed"]},
        min: ${signal["min"]}f64,
        max: ${signal["max"]}f64,
    },
    %endfor
  %endfor
%endfor
];

static YAMCAN_SIGNAL_CODECS: &[TxSignalDescriptor] = &[
%for bus in bus_order:
  %for message in codec_bus_messages[bus]:
    %for signal in message["signals"]:
    TxSignalDescriptor {
        bus: Bus::${rust_pascal(bus)},
        message_name: "${message["name"]}",
        message_id: ${message["id"]}u32,
        message_len: ${message["len"]}u8,
        signal_name: "${signal["name"]}",
        unit: ${'None' if signal["unit"] == '' else 'Some("' + signal["unit"] + '")'},
        kind: ${signal["kind"]},
        enum_name: ${'Some("' + signal["enum_name"] + '")' if signal["enum_name"] else 'None'},
        start_bit: ${signal["start_bit"]}u8,
        bit_width: ${signal["bit_width"]}u8,
        scale: ${signal["scale"]}f64,
        offset: ${signal["offset"]}f64,
        signed: ${signal["signed"]},
        min: ${signal["min"]}f64,
        max: ${signal["max"]}f64,
    },
    %endfor
  %endfor
%endfor
];

static YAMCAN_MESSAGE_CODECS: &[MessageCodecDescriptor] = &[
%for bus in bus_order:
  %for message in codec_bus_messages[bus]:
    MessageCodecDescriptor {
        bus: Bus::${rust_pascal(bus)},
        name: "${message["name"]}",
        id: ${message["id"]}u32,
        len: ${message["len"]}u8,
        checksum: ${"Some(ChecksumDescriptor { start_bit: " + str(message["checksum"]["start_bit"]) + "u8, bit_width: " + str(message["checksum"]["bit_width"]) + "u8, crc: 0x" + format(message["checksum"]["crc"], "x") + "u32 })" if message["checksum"] else "None"},
    },
  %endfor
%endfor
];

static YAMCAN_ENUM_VALUES: &[EnumValueDescriptor] = &[
%for enum_name, enum_data in discrete_enums.items():
  %for label, raw in enum_data["values"]:
    EnumValueDescriptor {
        enum_name: "${enum_name}",
        label: "${label}",
        raw: ${raw},
    },
  %endfor
%endfor
];

fn raw_mask(width: u8) -> u64 {
    if width >= 64 { u64::MAX } else { (1u64 << width) - 1u64 }
}

fn raw_signal_value(desc: &TxSignalDescriptor, data: [u8; 8]) -> u64 {
    (u64::from_le_bytes(data) >> desc.start_bit) & raw_mask(desc.bit_width)
}

fn decode_signal_value(desc: &TxSignalDescriptor, data: [u8; 8]) -> f64 {
    let raw = raw_signal_value(desc, data);
    if desc.signed && desc.bit_width > 0 {
        let sign_bit = 1u64 << (desc.bit_width - 1);
        let signed = if (raw & sign_bit) != 0 {
            (raw | !raw_mask(desc.bit_width)) as i64
        } else {
            raw as i64
        };
        signed as f64 * desc.scale + desc.offset
    } else {
        raw as f64 * desc.scale + desc.offset
    }
}

fn encode_signal_value(desc: &TxSignalDescriptor, data: &mut [u8; 8], value: f64) {
    let clamped = value.max(desc.min).min(desc.max);
    let raw = ((clamped - desc.offset) / desc.scale) as i64;
    write_raw_signal_value(desc.start_bit, desc.bit_width, data, raw as u64);
}

fn write_raw_signal_value(start_bit: u8, bit_width: u8, data: &mut [u8; 8], raw: u64) {
    let raw = raw & raw_mask(bit_width);
    let mask = raw_mask(bit_width) << start_bit;
    let current = u64::from_le_bytes(*data) & !mask;
    *data = (current | (raw << start_bit)).to_le_bytes();
}

fn apply_message_checksum(message: &MessageCodecDescriptor, data: &mut [u8; 8]) {
    let Some(checksum) = message.checksum else {
        return;
    };

    write_raw_signal_value(checksum.start_bit, checksum.bit_width, data, 0);
    let mut calculated = checksum.crc;
    for byte in data.iter().take(message.len as usize) {
        calculated = calculated.wrapping_add(*byte as u32);
    }
    write_raw_signal_value(
        checksum.start_bit,
        checksum.bit_width,
        data,
        calculated as u64,
    );
}

pub fn decode_transmitted_signal(
    bus: Bus,
    message_id: u32,
    data: [u8; 8],
    signal_name: &str,
) -> Option<f64> {
    let desc = YAMCAN_TX_SIGNALS
        .iter()
        .find(|desc| desc.bus == bus && desc.message_id == message_id && desc.signal_name == signal_name)?;
    Some(decode_signal_value(desc, data))
}

pub fn encode_transmitted_signal(
    bus: Bus,
    message_name: &str,
    data: &mut [u8; 8],
    signal_name: &str,
    value: f64,
) -> Option<MessageDescriptor<Bus>> {
    let desc = YAMCAN_SIGNAL_CODECS
        .iter()
        .find(|desc| desc.bus == bus && desc.message_name == message_name && desc.signal_name == signal_name)?;
    encode_signal_value(desc, data, value);
    let message = YAMCAN_MESSAGE_CODECS
        .iter()
        .find(|message| message.bus == bus && message.name == message_name)?;
    apply_message_checksum(message, data);
    Some(MessageDescriptor {
        bus: message.bus,
        name: message.name,
        id: message.id,
        len: message.len,
    })
}

pub struct Network;

impl Network {
    pub fn buses() -> &'static [BusDescriptor<Bus>] {
        YAMCAN_BUSES
    }

    pub fn bus_descriptor_for(bus: Bus) -> Option${"<"}&'static BusDescriptor<Bus>> {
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
%for bus in bus_order:
    BusDescriptor {
        name: Bus::${rust_pascal(bus)},
        interface_type: BusInterfaceType::${"Virtual" if can_bus_defs[bus].interface_type == "virtual" else "Physical"},
    },
%endfor
];
