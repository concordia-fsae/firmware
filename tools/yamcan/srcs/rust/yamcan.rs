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

pub(super) fn raw_mask(width: u8) -> u64 {
    if width >= 64 {
        u64::MAX
    } else {
        (1u64 << width) - 1
    }
}
