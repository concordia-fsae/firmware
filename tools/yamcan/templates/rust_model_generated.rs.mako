/*
 * rust_model_generated.rs
 * Generated Rust network types and descriptors.
 */
<%!
from rust_codegen import rust_pascal, sanitize_ident
%>\

use crate::SignalMeasurement;
use crate::yamcan::{
    NetworkBus,
    RxFrame,
    SignalDescriptor,
};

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
        Network::signal_descriptors().iter().map(|descriptor| descriptor.id)
    }

    pub fn descriptor(self) -> &'static SignalDescriptor<Bus> {
        &Network::signal_descriptors()[self as usize]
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

/// Complete caller-owned transmit values. Each encoder returns the wire ID,
/// DLC and bytes, and can be used independently of the firmware scheduler.
pub mod tx {
    use super::*;

%for bus, messages in tx_bus_messages.items():
  %for msg in messages:
    %if not msg["forwarded"]:
<%
    fields = msg["signals"]
    ty = rust_pascal(bus + "_" + msg["name"])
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
    }
    %endif
  %endfor
%endfor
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
