/*
 * rust_decode_generated.rs
 * Generated Rust receive decoders and store accessors.
 */
<%!
from rust_codegen import rust_pascal
%>\
use core::ffi::c_int;

use super::*;
use crate::yamcan::{FrameDecodeError, raw_mask};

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


%for bus, messages in bus_messages.items():
  %for message in messages:
    %for signal in message["signals"]:
impl ${signal["struct_ident"]} {
    pub fn from_store() -> Self {
        let mut raw = Default::default();
        unsafe { ${signal["getter"]}(&mut raw${', ' + str(signal["node_id"]) + 'u8' if signal["node_id"] is not None else ''}); }
        Self(${signal["enum_type"] + "::from_raw(raw)" if signal["enum_type"] else "raw"})
    }
}
    %endfor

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
  %endfor
%endfor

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

pub fn decode_transmitted_signal(
    bus: Bus,
    message_id: u32,
    data: [u8; 8],
    signal_name: &str,
) -> Option<f64> {
    let desc = Network::tx_signal_descriptors()
        .iter()
        .find(|desc| desc.bus == bus && desc.message_id == message_id && desc.signal_name == signal_name)?;
    Some(decode_signal_value(desc, data))
}
