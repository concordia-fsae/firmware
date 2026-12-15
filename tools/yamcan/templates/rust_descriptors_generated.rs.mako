/*
 * rust_descriptors_generated.rs
 * Generated Rust bus, message, signal, and enum descriptors.
 */
use super::*;
use crate::yamcan::{
    BusDescriptor, BusInterfaceType, EnumValueDescriptor, MessageDescriptor, SignalKind,
};

static YAMCAN_MESSAGES: &[MessageDescriptor<Bus>] = &[
%for bus in bus_order:
  %for message in bus_messages[bus]:
    MessageDescriptor {
        bus: Bus::${bus_variants[bus]},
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
        bus: Bus::${bus_variants[bus]},
        message_name: "${message["name"]}",
        message_id: ${message["id"]}u32,
        signal_name: ${signal["struct_ident"]}::NAME,
        fqid: "${bus}/${message["name"]}/${signal["name"]}",
        unit: ${signal["struct_ident"]}::UNIT,
        kind: ${signal["kind"]},
        enum_name: ${signal["enum_option"]},
    },
    %endfor
  %endfor
%endfor
];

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
    pub payload_mask: u64,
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
  %for message in tx_bus_messages[bus]:
    MessageDescriptor {
        bus: Bus::${bus_variants[bus]},
        name: "${message["name"]}",
        id: ${message["id"]}u32,
        len: ${message["len"]}u8,
    },
  %endfor
%endfor
];

static YAMCAN_TX_SIGNALS: &[TxSignalDescriptor] = &[
%for bus in bus_order:
  %for message in tx_bus_messages[bus]:
    %for signal in message["signals"]:
    TxSignalDescriptor {
        bus: Bus::${bus_variants[bus]},
        message_name: "${message["name"]}",
        message_id: ${message["id"]}u32,
        message_len: ${message["len"]}u8,
        signal_name: "${signal["name"]}",
        unit: ${signal["unit_option"]},
        kind: ${signal["kind"]},
        enum_name: ${signal["enum_option"]},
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

pub(super) static YAMCAN_SIGNAL_CODECS: &[TxSignalDescriptor] = &[
%for bus in bus_order:
  %for message in codec_bus_messages[bus]:
    %for signal in message["signals"]:
    TxSignalDescriptor {
        bus: Bus::${bus_variants[bus]},
        message_name: "${message["name"]}",
        message_id: ${message["id"]}u32,
        message_len: ${message["len"]}u8,
        signal_name: "${signal["name"]}",
        unit: ${signal["unit_option"]},
        kind: ${signal["kind"]},
        enum_name: ${signal["enum_option"]},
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

pub(super) static YAMCAN_MESSAGE_CODECS: &[MessageCodecDescriptor] = &[
%for bus in bus_order:
  %for message in codec_bus_messages[bus]:
    MessageCodecDescriptor {
        bus: Bus::${bus_variants[bus]},
        name: "${message["name"]}",
        id: ${message["id"]}u32,
        len: ${message["len"]}u8,
        checksum: ${message["checksum_expr"]},
    },
  %endfor
%endfor
];

static YAMCAN_ENUM_VALUES: &[EnumValueDescriptor] = &[
%for enum_name, enum_data in discrete_enums.items():
  %for label, _, raw in enum_data["values"]:
    EnumValueDescriptor {
        enum_name: "${enum_name}",
        label: "${label}",
        raw: ${raw},
    },
  %endfor
%endfor
];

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
        name: Bus::${bus_variants[bus]},
        interface_type: BusInterfaceType::${bus_interfaces[bus]},
    },
%endfor
];

impl Network {
    /// Signals configured for this frame on the receiving node, before decoding.
    pub fn signals_for(frame: &RxFrame) -> &'static [SignalId] {
        match (frame.bus, frame.arbitration_id) {
%for bus, messages in bus_messages.items():
  %for msg in messages:
            (Bus::${bus_variants[bus]}, ${msg["struct_ident"]}::ID) => ${msg["struct_ident"]}::SIGNALS,
  %endfor
%endfor
            _ => &[],
        }
    }
}
