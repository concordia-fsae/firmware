use libc::{CAN_EFF_FLAG, CAN_EFF_MASK, CAN_RTR_FLAG, CAN_SFF_MASK, c_void, can_frame, write};
use std::io;
use std::mem::{size_of, zeroed};
use std::os::fd::{AsRawFd, OwnedFd};
use yamcan_frame::CanFrame;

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
