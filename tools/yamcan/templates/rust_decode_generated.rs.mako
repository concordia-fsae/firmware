/*
 * rust_decode_generated.rs
 * Generated Rust receive decoders and store accessors.
 */
use core::ffi::c_int;

use super::*;
use crate::yamcan::{FrameDecodeError, raw_mask};

unsafe extern "C" {
%for decoder in frame_decoders:
    fn ${decoder.symbol}(payload: *const u8, len: u8${decoder.args}) -> bool;
%endfor
%for getter in extern_getters:
    fn ${getter.symbol}(val: *mut ${getter.rust_type}${getter.node_arg}) -> c_int;
%endfor
}

%for decoder in frame_decoders:
  %if decoder.fields:
#[repr(C)]
#[derive(Default)]
struct ${decoder.symbol}_Values {
    %for name, ty in decoder.fields:
    ${name}: ${ty},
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
        unsafe { ${signal["getter"]}(&mut raw${signal["store_index"]}); }
        Self(${signal["store_value"]})
    }
}
    %endfor

impl TryFrom${"<"}&RxFrame> for ${message["struct_ident"]} {
    type Error = FrameDecodeError;

    fn try_from(message: &RxFrame) -> Result<Self, Self::Error> {
        if message.remote || message.error || message.bus != Bus::${bus_variants[bus]} || message.arbitration_id != Self::ID {
            return Err(FrameDecodeError::MessageType);
        }
        if message.dlc < Self::LEN || message.dlc > 8 {
            return Err(FrameDecodeError::Length);
        }
        %if message["signals"]:
        let mut values = ${message["decoder"]}_Values::default();
        %endif
        // The C codec reads at most eight bytes and writes only this frame's fields.
        if !unsafe { ${message["decoder"]}(message.data.as_ptr(), message.dlc${message["output_args"]}) } {
            return Err(FrameDecodeError::Checksum);
        }
        Ok(Self {
            %for signal in message["signals"]:
            ${signal["method_name"]}: ${signal["decode_value"]},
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
            (Bus::${bus_variants[bus]}, ${msg["struct_ident"]}::ID) =>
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
