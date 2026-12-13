use libc::{
    CAN_EFF_FLAG, CAN_EFF_MASK, CAN_ERR_FLAG, CAN_RTR_FLAG, CAN_SFF_MASK, c_void, can_frame, write,
};
use std::io;
use std::mem::{size_of, zeroed};
use std::os::fd::{AsRawFd, OwnedFd};
use yamcan_frame::CanFrame;

pub fn arbitration_id(raw: &can_frame) -> u32 {
    let mask = if raw.can_id & CAN_EFF_FLAG != 0 {
        CAN_EFF_MASK
    } else {
        CAN_SFF_MASK
    };
    raw.can_id & mask
}

/// Convert a classic SocketCAN data or remote frame to a Yamcan frame.
pub fn parse_can_frame(bus: u8, raw: &can_frame) -> Option<CanFrame> {
    if raw.can_id & CAN_ERR_FLAG != 0 || raw.can_dlc > 8 {
        return None;
    }
    Some(CanFrame {
        bus,
        id: arbitration_id(raw),
        len: raw.can_dlc,
        rtr: raw.can_id & CAN_RTR_FLAG != 0,
        data: raw.data,
    })
}

/// Read the next classic data frame for the network decoder.
pub fn recv_data_frame(fd: &OwnedFd, bus: u8) -> io::Result<CanFrame> {
    loop {
        let mut raw: can_frame = unsafe { zeroed() };
        let n = unsafe {
            libc::read(
                fd.as_raw_fd(),
                (&mut raw as *mut can_frame).cast(),
                size_of::<can_frame>(),
            )
        };
        if n < 0 {
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(err);
        }
        if n as usize != size_of::<can_frame>() {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "short CAN frame read",
            ));
        }
        if let Some(frame) = parse_can_frame(bus, &raw).filter(|frame| !frame.rtr) {
            return Ok(frame);
        }
    }
}

pub fn send_can_frame(fd: &OwnedFd, frame: &CanFrame) -> io::Result<()> {
    if frame.id > CAN_EFF_MASK || frame.len > 8 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid classic CAN frame",
        ));
    }
    let mut raw_frame: can_frame = unsafe { zeroed() };
    raw_frame.can_id = frame.id;
    if frame.id > CAN_SFF_MASK {
        raw_frame.can_id |= CAN_EFF_FLAG;
    }
    if frame.rtr {
        raw_frame.can_id |= CAN_RTR_FLAG;
    }
    raw_frame.can_dlc = frame.len;
    raw_frame.data = frame.data;

    send_raw_can_frame(fd, &raw_frame)
}

/// Forward a received SocketCAN frame with its original wire flags.
pub fn send_raw_can_frame(fd: &OwnedFd, raw_frame: &can_frame) -> io::Result<()> {
    let written = unsafe {
        write(
            fd.as_raw_fd(),
            raw_frame as *const can_frame as *const c_void,
            size_of::<can_frame>(),
        )
    };
    if written < 0 {
        return Err(io::Error::last_os_error());
    }
    if written as usize != size_of::<can_frame>() {
        return Err(io::Error::new(
            io::ErrorKind::WriteZero,
            "short CAN frame write",
        ));
    }
    Ok(())
}
