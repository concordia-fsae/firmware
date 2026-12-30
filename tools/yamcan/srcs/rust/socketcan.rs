use libc::{
    CAN_EFF_FLAG, CAN_EFF_MASK, CAN_ERR_FLAG, CAN_RTR_FLAG, CAN_SFF_MASK, c_void, can_frame, write,
};
use std::collections::{HashMap, HashSet};
use std::io;
use std::mem::{size_of, zeroed};
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd};

use crate::{Backend, Bus, CanFrame, MessageFrame, Network, RxFrame};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReceiveFilter {
    Configured,
    All,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SocketMode {
    Receive(ReceiveFilter),
    TransmitOnly,
}

/// SocketCAN settings for a logical bus.
pub struct SocketBinding {
    iface: String,
    mode: SocketMode,
}

impl SocketBinding {
    /// Receive the generated network's configured message IDs by default.
    pub fn new(iface: impl Into<String>) -> Self {
        Self {
            iface: iface.into(),
            mode: SocketMode::Receive(ReceiveFilter::Configured),
        }
    }

    pub fn iface(&self) -> &str {
        &self.iface
    }

    pub fn with_mode(mut self, mode: SocketMode) -> Self {
        self.mode = mode;
        self
    }
}

/// One SocketCAN binding per generated bus.
pub type SocketBindings = HashMap<Bus, SocketBinding>;

/// A SocketCAN socket bound to one logical bus.
pub struct YamcanSocketcan {
    bus: Bus,
    socket: OwnedFd,
    mode: SocketMode,
}

impl YamcanSocketcan {
    /// Open one SocketCAN backend per binding.
    pub fn open_bindings(bindings: &SocketBindings) -> io::Result<Vec<Self>> {
        let mut interfaces = HashSet::new();
        for binding in bindings.values() {
            let iface = binding.iface();
            if !interfaces.insert(iface) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("duplicate CAN interface {iface}"),
                ));
            }
        }
        bindings
            .iter()
            .map(|(&bus, binding)| Self::open(bus, binding))
            .collect()
    }
}

impl Backend for YamcanSocketcan {
    type Binding = SocketBinding;

    fn open(bus: Bus, binding: &Self::Binding) -> io::Result<Self> {
        let ids = match binding.mode {
            SocketMode::Receive(ReceiveFilter::Configured) => Some(
                Network::message_descriptors()
                    .iter()
                    .filter(|desc| desc.bus == bus)
                    .map(|desc| desc.id)
                    .collect::<Vec<_>>(),
            ),
            SocketMode::Receive(ReceiveFilter::All) => None,
            SocketMode::TransmitOnly => Some(Vec::new()),
        };
        let iface = binding.iface();
        let socket = open_socket(iface, ids.as_deref()).map_err(|err| {
            io::Error::new(err.kind(), format!("opening CAN interface {iface}: {err}"))
        })?;
        Ok(Self {
            bus,
            socket,
            mode: binding.mode,
        })
    }

    fn bus(&self) -> Bus {
        self.bus
    }

    fn receive_fd(&self) -> Option<BorrowedFd<'_>> {
        match self.mode {
            SocketMode::Receive(_) => Some(self.socket.as_fd()),
            SocketMode::TransmitOnly => None,
        }
    }

    fn recv_frame(&self) -> io::Result<RxFrame> {
        if self.receive_fd().is_none() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "transmit-only CAN socket",
            ));
        }
        try_recv_frame(&self.socket, self.bus)
    }

    fn send_frame(&self, frame: &MessageFrame) -> io::Result<()> {
        match frame {
            MessageFrame::Encoded(frame) => send_can_frame(&self.socket, frame),
            MessageFrame::Received(frame) => {
                let raw = raw_can_frame(frame.raw_id, frame.dlc, frame.data);
                send_raw_can_frame(&self.socket, &raw)
            }
        }
    }
}

/// None accepts all data and remote frames. An empty ID list disables reception.
fn open_socket(iface: &str, ids: Option<&[u32]>) -> io::Result<OwnedFd> {
    let name = std::ffi::CString::new(iface)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "invalid CAN interface name"))?;
    let index = unsafe { libc::if_nametoindex(name.as_ptr()) };
    if index == 0 {
        return Err(io::Error::last_os_error());
    }
    let fd = unsafe {
        libc::socket(
            libc::AF_CAN,
            libc::SOCK_RAW | libc::SOCK_CLOEXEC,
            libc::CAN_RAW,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let socket = unsafe { OwnedFd::from_raw_fd(fd) };
    if let Some(ids) = ids {
        let filters: Vec<libc::can_filter> = ids
            .iter()
            .map(|&id| {
                let (can_id, mask) = if id > CAN_SFF_MASK {
                    (id | CAN_EFF_FLAG, CAN_EFF_MASK)
                } else {
                    (id, CAN_SFF_MASK)
                };
                libc::can_filter {
                    can_id,
                    can_mask: mask | CAN_EFF_FLAG | CAN_RTR_FLAG,
                }
            })
            .collect();
        let rc = unsafe {
            libc::setsockopt(
                fd,
                libc::SOL_CAN_RAW,
                libc::CAN_RAW_FILTER,
                filters.as_ptr().cast(),
                size_of_val(filters.as_slice()) as _,
            )
        };
        if rc != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    let flags = libc::SOF_TIMESTAMPING_RX_HARDWARE
        | libc::SOF_TIMESTAMPING_RAW_HARDWARE
        | libc::SOF_TIMESTAMPING_RX_SOFTWARE
        | libc::SOF_TIMESTAMPING_SOFTWARE;
    let rc = unsafe {
        libc::setsockopt(
            fd,
            libc::SOL_SOCKET,
            libc::SO_TIMESTAMPING,
            std::ptr::from_ref(&flags).cast(),
            size_of_val(&flags) as _,
        )
    };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }
    let mut addr: libc::sockaddr_can = unsafe { zeroed() };
    addr.can_family = libc::AF_CAN as _;
    addr.can_ifindex = index as _;
    let rc = unsafe {
        libc::bind(
            fd,
            (&addr as *const libc::sockaddr_can).cast(),
            size_of_val(&addr) as _,
        )
    };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(socket)
}

fn raw_can_frame(can_id: u32, can_dlc: u8, data: [u8; 8]) -> can_frame {
    let mut raw: can_frame = unsafe { zeroed() };
    raw.can_id = can_id;
    raw.can_dlc = can_dlc;
    raw.data = data;
    raw
}

fn arbitration_id(raw: &can_frame) -> u32 {
    let mask = if raw.can_id & CAN_EFF_FLAG != 0 {
        CAN_EFF_MASK
    } else {
        CAN_SFF_MASK
    };
    raw.can_id & mask
}

fn try_recv_frame(fd: &OwnedFd, bus: Bus) -> io::Result<RxFrame> {
    let mut raw: can_frame = unsafe { zeroed() };
    let mut iov = libc::iovec {
        iov_base: (&mut raw as *mut can_frame).cast(),
        iov_len: size_of::<can_frame>(),
    };
    let mut control = [0usize; 32];
    loop {
        let mut msg: libc::msghdr = unsafe { zeroed() };
        msg.msg_iov = &mut iov;
        msg.msg_iovlen = 1;
        msg.msg_control = control.as_mut_ptr().cast();
        msg.msg_controllen = size_of_val(&control);
        let n = unsafe {
            libc::recvmsg(
                fd.as_raw_fd(),
                &mut msg,
                libc::MSG_TRUNC | libc::MSG_DONTWAIT,
            )
        };
        if n < 0 {
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(err);
        }
        if (n as usize) < size_of::<can_frame>() {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "short CAN frame read",
            ));
        }
        if n as usize != size_of::<can_frame>() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "expected a classic CAN frame",
            ));
        }
        return Ok(RxFrame {
            bus,
            raw_id: raw.can_id,
            arbitration_id: arbitration_id(&raw),
            extended: raw.can_id & CAN_EFF_FLAG != 0,
            remote: raw.can_id & CAN_RTR_FLAG != 0,
            error: raw.can_id & CAN_ERR_FLAG != 0,
            dlc: raw.can_dlc,
            data: raw.data,
            timestamp: timestamp(&msg),
        });
    }
}

fn timestamp(msg: &libc::msghdr) -> Option<(u64, u32)> {
    // recvmsg filled the aligned control buffer, which remains live during this walk.
    unsafe {
        let mut header = libc::CMSG_FIRSTHDR(msg);
        while !header.is_null() {
            if (*header).cmsg_level == libc::SOL_SOCKET
                && (*header).cmsg_type == libc::SCM_TIMESTAMPING
                && (*header).cmsg_len
                    >= libc::CMSG_LEN(size_of::<[libc::timespec; 3]>() as u32) as usize
            {
                let stamps = libc::CMSG_DATA(header)
                    .cast::<[libc::timespec; 3]>()
                    .read_unaligned();
                return [stamps[2], stamps[0]]
                    .into_iter()
                    .find(|stamp| stamp.tv_sec != 0 || stamp.tv_nsec != 0)
                    .map(|stamp| (stamp.tv_sec as u64, stamp.tv_nsec as u32));
            }
            header = libc::CMSG_NXTHDR(msg, header);
        }
    }
    None
}

fn send_can_frame(fd: &OwnedFd, frame: &CanFrame) -> io::Result<()> {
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
fn send_raw_can_frame(fd: &OwnedFd, raw_frame: &can_frame) -> io::Result<()> {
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
