use core::ffi::{c_char, c_int};
use std::error::Error;
use std::ffi::CString;
use std::io;
use std::os::fd::{AsRawFd, RawFd};

mod rust_decode_generated;
pub mod rust_faults_generated;
pub mod rust_model_generated;
pub mod yamcan;

pub use rust_decode_generated::{
    forward_route_for_bus, forward_route_for_pair, forward_routes_from_bus, rx_store,
};
pub use rust_model_generated::{Bus, Network, SignalId, tx};
pub use yamcan::{
    BusDescriptor, BusInterfaceType, CanData, CanFrame, ForwardMessage, ForwardPolicy,
    ForwardRoute, FrameDecodeError, MessageDescriptor, NetworkBus, RxFrame, SignalDescriptor,
    SignalKind, SignalMeasurement,
};

pub use rust_model_generated::RxMessage;

impl RxMessage {
    pub fn bus(&self) -> Bus {
        self.frame().bus
    }
    pub fn arbitration_id(&self) -> u32 {
        self.frame().arbitration_id()
    }
    pub fn raw_id(&self) -> u32 {
        self.frame().raw_id()
    }
    pub fn is_extended(&self) -> bool {
        self.frame().is_extended()
    }
    pub fn is_remote(&self) -> bool {
        self.frame().is_remote()
    }
    pub fn is_error(&self) -> bool {
        self.frame().is_error()
    }
    pub fn dlc(&self) -> u8 {
        self.frame().dlc()
    }
    pub fn payload(&self) -> &[u8] {
        self.frame().payload()
    }
    pub fn timestamp(&self) -> Option<(u64, u32)> {
        self.frame().timestamp()
    }
}

pub use yamcan_socketcan::{ReceiveFilter, SocketMode};

pub trait Backend {
    fn recv_frame(&self, nonblocking: bool) -> io::Result<RxFrame>;
    fn forward(&self, bus: Bus, frame: &RxFrame) -> io::Result<()>;
}

pub struct Yamcan<B: Backend = YamcanSocketcan> {
    nonblocking: bool,
    backend: B,
}

impl<B: Backend> Yamcan<B> {
    pub fn new(backend: B) -> Self {
        Self {
            nonblocking: false,
            backend,
        }
    }

    /// Receive a typed message and retain the original frame for logging or forwarding.
    pub fn recv(&self) -> io::Result<RxMessage> {
        self.backend
            .recv_frame(self.nonblocking)
            .map(RxMessage::from)
    }

    /// Return WouldBlock when the receive queue is empty.
    pub fn set_nonblocking(&mut self, enabled: bool) {
        self.nonblocking = enabled;
    }

    /// Forward the original frame on the selected interface.
    pub fn forward(&self, bus: Bus, frame: &RxFrame) -> io::Result<()> {
        self.backend.forward(bus, frame)
    }
}

impl<B: Backend + AsRawFd> AsRawFd for Yamcan<B> {
    fn as_raw_fd(&self) -> RawFd {
        self.backend.as_raw_fd()
    }
}

/// SocketCAN settings for a logical bus.
pub struct SocketBinding {
    pub iface: String,
    pub mode: SocketMode,
}

impl SocketBinding {
    /// Receive the generated network's configured message IDs by default.
    pub fn new(iface: impl Into<String>) -> Self {
        Self {
            iface: iface.into(),
            mode: SocketMode::Receive(ReceiveFilter::Configured),
        }
    }

    pub fn with_mode(mut self, mode: SocketMode) -> Self {
        self.mode = mode;
        self
    }
}

/// One SocketCAN binding per generated bus.
pub type SocketBindings = std::collections::HashMap<Bus, SocketBinding>;

pub struct YamcanSocketcan {
    sockets: yamcan_socketcan::SocketCan,
    bindings: Vec<Bus>,
}

impl YamcanSocketcan {
    pub fn open(bindings: &SocketBindings) -> io::Result<Self> {
        Self::with_opener(bindings, yamcan_socketcan::open_socket)
    }

    /// Open one SocketCAN-compatible socket per binding using the supplied opener.
    pub fn with_opener(
        config: &SocketBindings,
        mut open_socket: impl FnMut(&str, Option<&[u32]>) -> io::Result<std::os::fd::OwnedFd>,
    ) -> io::Result<Self> {
        let mut interfaces = std::collections::HashSet::new();
        let mut bindings = Vec::with_capacity(config.len());
        let mut sockets = Vec::with_capacity(config.len());
        for (&bus, binding) in config {
            let iface = binding.iface.as_str();
            let mode = binding.mode;
            if !interfaces.insert(iface) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("duplicate CAN interface {iface}"),
                ));
            }
            let ids = match mode {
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
            let fd = open_socket(iface, ids.as_deref()).map_err(|err| {
                io::Error::new(err.kind(), format!("opening CAN interface {iface}: {err}"))
            })?;
            sockets.push((fd, mode));
            bindings.push(bus);
        }
        Ok(Self {
            sockets: yamcan_socketcan::SocketCan::new(sockets)?,
            bindings,
        })
    }
}

impl Backend for YamcanSocketcan {
    fn recv_frame(&self, nonblocking: bool) -> io::Result<RxFrame> {
        loop {
            let index = self.sockets.wait_readable(nonblocking)?;
            let bus = self.bindings[index];
            match yamcan_socketcan::try_recv_frame(self.sockets.socket(index), bus) {
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => continue,
                result => return result,
            }
        }
    }

    fn forward(&self, bus: Bus, frame: &RxFrame) -> io::Result<()> {
        let index = self
            .bindings
            .iter()
            .position(|bound| *bound == bus)
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    format!("unbound CAN bus {}", bus.as_str()),
                )
            })?;
        let raw = yamcan_socketcan::raw_can_frame(frame.raw_id, frame.dlc, frame.data);
        yamcan_socketcan::send_raw_can_frame(self.sockets.socket(index), &raw)
    }
}

impl AsRawFd for YamcanSocketcan {
    fn as_raw_fd(&self) -> RawFd {
        self.sockets.as_raw_fd()
    }
}

impl Yamcan<YamcanSocketcan> {
    pub fn socketcan(bindings: &SocketBindings) -> io::Result<Self> {
        Ok(Self::new(YamcanSocketcan::open(bindings)?))
    }
}

unsafe extern "C" {
    fn YAMCAN_shared_init_static();
    fn YAMCAN_shared_init_shm(name: *const c_char) -> c_int;
}

pub fn init_static() {
    unsafe { YAMCAN_shared_init_static() };
}

pub fn init_shmem(name: &str) -> Result<(), Box<dyn Error>> {
    let c_name = CString::new(name)?;
    let rc = unsafe { YAMCAN_shared_init_shm(c_name.as_ptr()) };
    if rc != 0 {
        return Err(format!("YAMCAN_shared_init_shm failed for '{name}'").into());
    }
    Ok(())
}

impl std::str::FromStr for Bus {
    type Err = String;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        let buses = Network::buses();
        buses
            .iter()
            .map(|descriptor| descriptor.name)
            .find(|bus| bus.as_str() == name)
            .ok_or_else(|| {
                let names: Vec<_> = buses
                    .iter()
                    .map(|descriptor| descriptor.name.as_str())
                    .collect();
                format!("unknown bus '{name}' (expected {})", names.join(", "))
            })
    }
}
