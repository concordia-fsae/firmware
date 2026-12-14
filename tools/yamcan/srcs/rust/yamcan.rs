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

#[derive(Clone, Copy, Debug)]
pub struct ForwardMessage {
    pub id: u32,
    pub name: &'static str,
}

#[derive(Clone, Copy, Debug)]
pub enum ForwardPolicy {
    All,
    Bridged,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BusInterfaceType {
    Physical,
    Virtual,
}

pub trait NetworkBus: Copy + Eq + Hash {
    fn as_str(self) -> &'static str;
}

#[derive(Clone, Copy, Debug)]
pub struct ForwardRoute<B: NetworkBus> {
    pub source_bus: B,
    pub dest_bus: B,
    pub policy: ForwardPolicy,
    pub forwarded_messages: &'static [ForwardMessage],
}

impl<B: NetworkBus> ForwardRoute<B> {
    pub fn forwards_id(&self, id: u32) -> bool {
        match self.policy {
            ForwardPolicy::All => true,
            ForwardPolicy::Bridged => self
                .forwarded_messages
                .iter()
                .any(|message| message.id == id),
        }
    }

    pub fn forwarded_message_for_id(&self, id: u32) -> Option<&'static ForwardMessage> {
        self.forwarded_messages
            .iter()
            .find(|message| message.id == id)
    }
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
