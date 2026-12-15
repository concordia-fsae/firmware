mod descriptor;

pub use descriptor::{BusDescriptor, BusInterfaceType, ByteOrder, SignalKind, raw_mask};

/// C-compatible `CAN_frame_S` used by TX encoders and the embedded RX store.
/// Both the bus and arbitration ID are numeric. Rust reception uses [`RxFrame`]
/// to retain the typed bus, frame flags, and receive timestamp.
#[repr(C, align(8))]
#[derive(Clone, Copy, Debug, Default)]
pub struct CanFrame {
    pub data: [u8; 8],
    pub id: u32,
    pub len: u8,
    pub rtr: bool,
    pub bus: u8,
}

impl CanFrame {
    pub fn data_frame(bus: u8, id: u32, len: u8, data: [u8; 8]) -> Self {
        Self {
            data,
            bus,
            id,
            len,
            rtr: false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct RxFrame<B> {
    pub bus: B,
    pub raw_id: u32,
    pub arbitration_id: u32,
    pub extended: bool,
    pub remote: bool,
    pub error: bool,
    pub dlc: u8,
    pub data: [u8; 8],
    pub timestamp: Option<(u64, u32)>,
}

impl<B> RxFrame<B> {
    pub fn raw_id(&self) -> u32 {
        self.raw_id
    }
    pub fn arbitration_id(&self) -> u32 {
        self.arbitration_id
    }
    pub fn is_extended(&self) -> bool {
        self.extended
    }
    pub fn is_remote(&self) -> bool {
        self.remote
    }
    pub fn is_error(&self) -> bool {
        self.error
    }
    pub fn dlc(&self) -> u8 {
        self.dlc
    }
    pub fn payload(&self) -> &[u8] {
        let len = if self.remote {
            0
        } else {
            usize::from(self.dlc).min(self.data.len())
        };
        &self.data[..len]
    }
    pub fn timestamp(&self) -> Option<(u64, u32)> {
        self.timestamp
    }
}
