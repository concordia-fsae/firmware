use std::hash::Hash;

use crate::rust_model_generated::{Bus, SignalId};

#[repr(C)]
pub union CanData {
    pub u64: u64,
    pub u32: [u32; 2],
    pub u16: [u16; 4],
    pub u8: [u8; 8],
}

pub use yamcan_frame::CanFrame;

pub type RxFrame = yamcan_frame::RxFrame<Bus>;

/// An outgoing message and its destination bus.
#[derive(Clone, Debug)]
pub struct Message {
    bus: Bus,
    frame: MessageFrame,
}

/// The frame to send on the transport selected by the message's destination.
#[derive(Clone, Debug)]
pub enum MessageFrame {
    Encoded(CanFrame),
    Received(RxFrame),
}

impl Message {
    /// Wrap an encoded frame for the selected bus.
    pub fn from_encoded(bus: Bus, mut frame: CanFrame) -> Self {
        frame.bus = bus as u8;
        Self {
            bus,
            frame: MessageFrame::Encoded(frame),
        }
    }

    /// Resend a received frame to the selected bus with its original bytes and flags.
    pub fn from_received(bus: Bus, frame: &RxFrame) -> Self {
        Self {
            bus,
            frame: MessageFrame::Received(frame.clone()),
        }
    }

    pub fn bus(&self) -> Bus {
        self.bus
    }

    pub fn frame(&self) -> &MessageFrame {
        &self.frame
    }
}

#[derive(Clone, Copy, Debug)]
pub enum SignalMeasurement {
    F64(SignalId, f64),
    I64(SignalId, i64),
    U64(SignalId, u64),
    Bool(SignalId, bool),
    Enum {
        signal: SignalId,
        raw: Option<i32>,
        label: Option<&'static str>,
    },
}

impl SignalMeasurement {
    pub fn signal(self) -> SignalId {
        match self {
            Self::F64(id, _) | Self::I64(id, _) | Self::U64(id, _) | Self::Bool(id, _) => id,
            Self::Enum { signal, .. } => signal,
        }
    }

    pub fn label(self) -> Option<&'static str> {
        match self {
            Self::Enum { label, .. } => label,
            _ => None,
        }
    }

    pub fn as_f64(self) -> f64 {
        match self {
            Self::F64(_, value) => value,
            Self::I64(_, value) => value as f64,
            Self::U64(_, value) => value as f64,
            Self::Bool(_, value) => f64::from(value),
            Self::Enum { raw, .. } => raw.map(f64::from).unwrap_or(f64::NAN),
        }
    }
}

impl std::fmt::Display for SignalMeasurement {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::I64(_, value) => write!(f, "{value}"),
            Self::U64(_, value) => write!(f, "{value}"),
            _ => write!(f, "{}", self.as_f64()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignalKind {
    Numeric,
    Boolean,
    Enum,
}

#[derive(Clone, Copy, Debug)]
pub struct MessageDescriptor<B: NetworkBus> {
    pub bus: B,
    pub name: &'static str,
    pub id: u32,
    pub len: u8,
}

#[derive(Clone, Copy, Debug)]
pub struct SignalDescriptor<B: NetworkBus> {
    pub id: SignalId,
    pub bus: B,
    pub message_name: &'static str,
    pub message_id: u32,
    pub signal_name: &'static str,
    pub fqid: &'static str,
    pub unit: Option<&'static str>,
    pub kind: SignalKind,
    pub enum_name: Option<&'static str>,
}

#[derive(Clone, Copy, Debug)]
pub struct EnumValueDescriptor {
    pub enum_name: &'static str,
    pub label: &'static str,
    pub raw: i32,
}

#[derive(Clone, Copy)]
pub struct BusDescriptor<B: NetworkBus> {
    pub name: B,
    pub interface_type: BusInterfaceType,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BusInterfaceType {
    Physical,
    Virtual,
}

pub trait NetworkBus: Copy + Eq + Hash {
    fn as_str(self) -> &'static str;
}

impl<B: NetworkBus> BusDescriptor<B> {
    pub fn is_virtual(&self) -> bool {
        self.interface_type == BusInterfaceType::Virtual
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameDecodeError {
    MessageType,
    Length,
    Checksum,
}

fn raw_mask(width: u8) -> u64 {
    if width >= 64 {
        u64::MAX
    } else {
        (1u64 << width) - 1
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ByteOrder {
    Little,
    Big,
}

#[derive(Clone, Copy, Debug)]
pub struct TxSignalDescriptor<B: NetworkBus> {
    pub bus: B,
    pub message_name: &'static str,
    pub message_id: u32,
    pub message_len: u8,
    pub signal_name: &'static str,
    pub unit: Option<&'static str>,
    pub kind: SignalKind,
    pub enum_name: Option<&'static str>,
    pub start_bit: u8,
    pub bit_width: u8,
    pub scale: f64,
    pub offset: f64,
    pub signed: bool,
    pub byte_order: ByteOrder,
    pub min: f64,
    pub max: f64,
}

impl<B: NetworkBus> TxSignalDescriptor<B> {
    fn wire_bits(&self) -> WireBits {
        WireBits {
            start: self.start_bit,
            width: self.bit_width,
            order: self.byte_order,
        }
    }

    pub(super) fn encode(&self, data: &mut [u8; 8], value: f64) {
        let clamped = value.max(self.min).min(self.max);
        let scaled = (clamped - self.offset) / self.scale;
        let raw = if self.signed {
            scaled as i64 as u64
        } else {
            scaled as u64
        };
        self.wire_bits().write(data, raw);
    }

    pub(super) fn decode(&self, data: [u8; 8]) -> f64 {
        let raw = self.wire_bits().read(data);
        let value = if self.signed {
            let shift = 64 - self.bit_width;
            (((raw << shift) as i64) >> shift) as f64
        } else {
            raw as f64
        };
        value * self.scale + self.offset
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ChecksumDescriptor {
    pub start_bit: u8,
    pub bit_width: u8,
    pub crc: u32,
    pub payload_mask: u64,
    pub byte_order: ByteOrder,
}

#[derive(Clone, Copy, Debug)]
pub struct MessageCodecDescriptor<B: NetworkBus> {
    pub bus: B,
    pub name: &'static str,
    pub id: u32,
    pub len: u8,
    pub checksum: Option<ChecksumDescriptor>,
}

impl<B: NetworkBus> MessageCodecDescriptor<B> {
    pub(super) fn apply_checksum(&self, data: &mut [u8; 8]) {
        let Some(checksum) = self.checksum else {
            return;
        };
        let calculated = data
            .iter()
            .zip(checksum.payload_mask.to_le_bytes())
            .fold(checksum.crc, |sum, (&byte, mask)| {
                sum.wrapping_add(u32::from(byte & mask))
            });
        WireBits {
            start: checksum.start_bit,
            width: checksum.bit_width,
            order: checksum.byte_order,
        }
        .write(data, u64::from(calculated));
    }
}

pub(super) fn encode_transmitted_signal<B: NetworkBus>(
    signals: &[TxSignalDescriptor<B>],
    messages: &[MessageCodecDescriptor<B>],
    bus: B,
    message_name: &str,
    data: &mut [u8; 8],
    signal_name: &str,
    value: f64,
) -> Option<MessageDescriptor<B>> {
    let signal = signals.iter().find(|signal| {
        signal.bus == bus
            && signal.message_name == message_name
            && signal.signal_name == signal_name
    })?;
    let message = messages
        .iter()
        .find(|message| message.bus == bus && message.name == message_name)?;
    signal.encode(data, value);
    message.apply_checksum(data);
    Some(MessageDescriptor {
        bus: message.bus,
        name: message.name,
        id: message.id,
        len: message.len,
    })
}

pub(super) fn decode_transmitted_signal<B: NetworkBus>(
    signals: &[TxSignalDescriptor<B>],
    bus: B,
    message_id: u32,
    data: [u8; 8],
    signal_name: &str,
) -> Option<f64> {
    let signal = signals.iter().find(|signal| {
        signal.bus == bus && signal.message_id == message_id && signal.signal_name == signal_name
    })?;
    Some(signal.decode(data))
}

struct WireBits {
    start: u8,
    width: u8,
    order: ByteOrder,
}

impl WireBits {
    fn read(&self, data: [u8; 8]) -> u64 {
        let mut value = (u64::from_le_bytes(data) >> self.start) & raw_mask(self.width);
        if self.order == ByteOrder::Big && self.width > 8 {
            let partial = self.width % 8;
            if partial != 0 {
                let mask = raw_mask(partial);
                value = ((value & !mask) << (8 - partial)) | (value & mask);
            }
            value = self.reverse_bytes(value);
        }
        value
    }

    fn write(&self, data: &mut [u8; 8], value: u64) {
        let mask = raw_mask(self.width);
        let mut value = value & mask;
        if self.order == ByteOrder::Big && self.width > 8 {
            value = self.reverse_bytes(value);
            let partial = self.width % 8;
            if partial != 0 {
                value = ((value & !0xff) >> (8 - partial)) | (value & raw_mask(partial));
            }
        }
        let current = u64::from_le_bytes(*data) & !(mask << self.start);
        *data = (current | (value << self.start)).to_le_bytes();
    }

    fn reverse_bytes(&self, value: u64) -> u64 {
        value.swap_bytes() >> (64 - self.width.div_ceil(8) * 8)
    }
}
