/*
 * rust_encode_generated.rs
 * Generated Rust transmit encoders.
 */
<%!
from rust_codegen import rust_pascal
%>\
use super::*;
use super::descriptors::{YAMCAN_MESSAGE_CODECS, YAMCAN_SIGNAL_CODECS};
use super::tx::*;
use crate::yamcan::{CanFrame, Message, MessageDescriptor, raw_mask};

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
    impl ${ty} {
        pub fn encode(&self${", counter: u8" if msg["counter"] else ""}) -> Message {
            Message::from_encoded(Bus::${rust_pascal(bus)}, self.encode_frame(${"counter" if msg["counter"] else ""}))
        }

        pub fn encode_frame(&self${", counter: u8" if msg["counter"] else ""}) -> CanFrame {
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
