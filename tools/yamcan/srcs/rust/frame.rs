/// Classic CAN message shared with C CAN_frame_S. The ID is the numeric arbitration ID.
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
