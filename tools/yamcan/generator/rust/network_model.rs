//! Version 1 resolved network format shared with the Python compiler.

use serde::{Deserialize, Serialize};
use serde_json::Number;

pub(crate) type FrameId = usize;

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Network {
    pub(crate) version: u32,
    pub(crate) buses: Vec<Bus>,
    pub(crate) nodes: Vec<Node>,
    pub(crate) frames: Vec<Frame>,
    pub(crate) discrete_values: Vec<DiscreteValues>,
}

impl Network {
    /// Number frames in first-reference order in the portable network format.
    pub(crate) fn number_frames(&mut self) {
        let mut order = Vec::with_capacity(self.frames.len());
        let mut numbered = vec![None; self.frames.len()];
        let mut number = |id: &mut FrameId| {
            *id = *numbered[*id].get_or_insert_with(|| {
                order.push(*id);
                order.len() - 1
            });
        };
        for node in &mut self.nodes {
            node.transmitted_frames.iter_mut().for_each(&mut number);
            node.received_frames.iter_mut().for_each(&mut number);
            for subscription in &mut node.subscriptions {
                for frame in &mut subscription.frames {
                    number(&mut frame.frame);
                }
                for signal in &mut subscription.signals {
                    number(&mut signal.definition_frame);
                    signal.source_frames.iter_mut().for_each(&mut number);
                }
            }
        }
        for bus in &mut self.buses {
            bus.frames.iter_mut().for_each(&mut number);
            for signal in &mut bus.signals {
                number(&mut signal.frame);
            }
        }
        let mut frames: Vec<_> = self.frames.drain(..).map(Some).collect();
        let mut next = 0;
        while let Some(&id) = order.get(next) {
            let mut frame = frames[id].take().expect("frame must be numbered once");
            frame.key = next;
            for signal in &mut frame.signals {
                let id = &mut signal.definition_frame;
                *id = *numbered[*id].get_or_insert_with(|| {
                    order.push(*id);
                    order.len() - 1
                });
            }
            self.frames.push(frame);
            next += 1;
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Bus {
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) interface: String,
    pub(crate) baudrate: Option<u32>,
    pub(crate) nodes: Vec<String>,
    pub(crate) frames: Vec<FrameId>,
    pub(crate) signals: Vec<SignalBinding>,
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct SignalBinding {
    pub(crate) name: String,
    pub(crate) frame: FrameId,
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Node {
    pub(crate) key: String,
    pub(crate) name: String,
    pub(crate) alias: String,
    pub(crate) description: String,
    pub(crate) duplicate_index: Option<u32>,
    pub(crate) duplicate_count: Option<u32>,
    pub(crate) buses: Vec<String>,
    pub(crate) transmitted_frames: Vec<FrameId>,
    pub(crate) received_frames: Vec<FrameId>,
    pub(crate) subscriptions: Vec<Subscription>,
    pub(crate) forward_routes: Vec<Route>,
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Subscription {
    pub(crate) bus: String,
    pub(crate) frames: Vec<FrameSubscription>,
    pub(crate) signals: Vec<SignalSubscription>,
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct FrameSubscription {
    pub(crate) frame: FrameId,
    pub(crate) fields: Vec<String>,
    pub(crate) retain_raw: bool,
    pub(crate) bridged: bool,
}

impl FrameSubscription {
    pub(crate) fn signals<'a>(&'a self, frame: &'a Frame) -> impl Iterator<Item = &'a Signal> {
        self.fields.iter().map(|name| frame.field(name))
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct SignalSubscription {
    pub(crate) name: String,
    pub(crate) definition_frame: FrameId,
    pub(crate) source_frames: Vec<FrameId>,
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Route {
    pub(crate) source: String,
    pub(crate) destination: String,
    pub(crate) policy: String,
    pub(crate) bridged_ids: Vec<u32>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Frame {
    pub(crate) key: FrameId,
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) arbitration_id: u32,
    pub(crate) payload_length: u8,
    pub(crate) sender: String,
    pub(crate) source_buses: Vec<String>,
    pub(crate) period_ms: Option<u32>,
    pub(crate) timeout_ms: u32,
    pub(crate) unscheduled: bool,
    pub(crate) fault_message: bool,
    pub(crate) forwarded: bool,
    pub(crate) injected: bool,
    pub(crate) origin_bus: Option<String>,
    pub(crate) wire_crc: i64,
    pub(crate) checksum: Option<Checksum>,
    pub(crate) signals: Vec<Signal>,
}

impl Frame {
    pub(crate) fn field(&self, name: &str) -> &Signal {
        &self.signals[self.field_index(name)]
    }

    pub(crate) fn field_index(&self, name: &str) -> usize {
        self.signals
            .iter()
            .position(|signal| signal.name == name)
            .unwrap_or_else(|| {
                panic!(
                    "resolved frame {} must contain its selected signal {name}",
                    self.name
                )
            })
    }

    pub(crate) fn value_fields(&self) -> impl Iterator<Item = &Signal> {
        self.signals
            .iter()
            .filter(|signal| signal.role == Role::None)
    }

    pub(crate) fn validator(&self, role: Role) -> Option<&Signal> {
        self.signals.iter().find(|signal| signal.role == role)
    }

    pub(crate) fn transmits_on(&self, bus: &str) -> bool {
        self.source_buses.iter().any(|source| source == bus)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Checksum {
    pub(crate) field: Wire,
    pub(crate) seed: i64,
    pub(crate) payload_mask: u64,
    pub(crate) payload_length: u8,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Signal {
    pub(crate) name: String,
    pub(crate) description: Option<String>,
    pub(crate) definition_frame: FrameId,
    pub(crate) unit: String,
    pub(crate) value_type: ValueType,
    pub(crate) discrete_values: Option<String>,
    pub(crate) role: Role,
    pub(crate) clamp: bool,
    pub(crate) receivers: Vec<String>,
    pub(crate) wire: Wire,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Role {
    #[default]
    None,
    Counter,
    Checksum,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Wire {
    pub(crate) start_bit: u8,
    pub(crate) bit_width: u8,
    pub(crate) endianness: u8,
    pub(crate) signedness: char,
    pub(crate) scale: Number,
    pub(crate) offset: Number,
    pub(crate) minimum: Number,
    pub(crate) maximum: Number,
}

impl Wire {
    pub(crate) fn byte_window(&self) -> ByteWindow {
        let shift = self.start_bit % 8;
        ByteWindow {
            offset: self.start_bit / 8,
            shift,
            length: (shift + self.bit_width).div_ceil(8),
        }
    }

    pub(crate) fn raw_mask(&self) -> u64 {
        yamcan_frame::raw_mask(self.bit_width)
    }

    pub(crate) fn has_offset(&self) -> bool {
        self.offset.as_f64() != Some(0.0)
    }

    pub(crate) fn is_signed(&self) -> bool {
        self.signedness == '-'
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct DiscreteValues {
    pub(crate) name: String,
    pub(crate) values: Vec<(String, i64)>,
}

/// Application-side type, serialized using the existing portable network spelling.
macro_rules! value_types {
    ($($variant:ident => $name:literal),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
        pub(crate) enum ValueType {
            $(#[serde(rename = $name)] $variant),+
        }

        impl ValueType {
            pub(crate) fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => $name),+
                }
            }
        }
    };
}

value_types! {
    Boolean => "bool",
    U8 => "uint8_t", U16 => "uint16_t", U32 => "uint32_t", U64 => "uint64_t",
    I8 => "int8_t", I16 => "int16_t", I32 => "int32_t", I64 => "int64_t",
    F32 => "float32_t", F64 => "float64_t",
}

impl ValueType {
    pub(crate) fn is_float(self) -> bool {
        matches!(self, Self::F32 | Self::F64)
    }
}

pub(crate) struct ByteWindow {
    pub(crate) offset: u8,
    pub(crate) shift: u8,
    pub(crate) length: u8,
}
