/*
 * rust_encode_generated.rs
 * Generated Rust transmit encoders.
 */
use super::*;
use super::descriptors::{YAMCAN_MESSAGE_CODECS, YAMCAN_SIGNAL_CODECS};
use super::tx::*;
use crate::yamcan::{CanFrame, Message, MessageDescriptor, raw_mask};

%for encoder in tx_encoders:
    impl ${encoder.rust_type} {
        pub fn encode(&self${encoder.counter_parameter}) -> Message {
            Message::from_encoded(Bus::${encoder.rust_bus}, self.encode_frame(${encoder.counter_value}))
        }

        pub fn encode_frame(&self${encoder.counter_parameter}) -> CanFrame {
            unsafe extern "C" {
                fn ${encoder.symbol}(${encoder.args});
            }
            let mut frame = CanFrame::default();
            unsafe { ${encoder.symbol}(${encoder.call}); }
            frame
        }
    }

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

    let mut calculated = checksum.crc;
    for (byte, mask) in data.iter().zip(checksum.payload_mask.to_le_bytes()) {
        calculated = calculated.wrapping_add((*byte & mask) as u32);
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
