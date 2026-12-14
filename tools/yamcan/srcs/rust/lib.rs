use std::collections::HashMap;
use std::os::fd::{AsRawFd, BorrowedFd, FromRawFd, OwnedFd, RawFd};
use std::{fmt, io};

pub mod forward;
mod rust_decode_generated;
pub mod rust_faults_generated;
pub mod rust_model_generated;
mod socketcan;
pub mod store;
pub mod yamcan;

pub use forward::{
    ForwardMessage, ForwardPolicy, ForwardRoute, forward_route_for_bus, forward_route_for_pair,
    forward_routes_from_bus,
};
pub use rust_model_generated::{Bus, Network, SignalId, tx};
pub use socketcan::{ReceiveFilter, SocketBinding, SocketBindings, SocketMode, YamcanSocketcan};
pub use yamcan::{
    BusDescriptor, BusInterfaceType, CanData, CanFrame, FrameDecodeError, Message,
    MessageDescriptor, MessageFrame, NetworkBus, RxFrame, SignalDescriptor, SignalKind,
    SignalMeasurement,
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

/// A frame transport for one generated bus.
pub trait Backend: Send + Sync {
    type Binding
    where
        Self: Sized;

    /// Open one backend for the given bus.
    fn open(bus: Bus, binding: &Self::Binding) -> io::Result<Self>
    where
        Self: Sized;

    fn bus(&self) -> Bus;

    /// Readiness descriptor, or None for a transmit-only backend.
    fn receive_fd(&self) -> Option<BorrowedFd<'_>>;

    /// Receive one frame without blocking.
    fn recv_frame(&self) -> io::Result<RxFrame>;

    /// Send a frame on this backend's bus.
    fn send_frame(&self, frame: &MessageFrame) -> io::Result<()>;
}

#[derive(Debug)]
pub enum RecvError {
    Poll(io::Error),
    Read { bus: Bus, error: io::Error },
}

impl fmt::Display for RecvError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Poll(error) => write!(f, "CAN receive poll failed: {error}"),
            Self::Read { bus, error } => {
                write!(f, "CAN receive on {} failed: {error}", bus.as_str())
            }
        }
    }
}

impl std::error::Error for RecvError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Poll(error) | Self::Read { error, .. } => Some(error),
        }
    }
}

impl From<RecvError> for io::Error {
    fn from(error: RecvError) -> Self {
        match error {
            RecvError::Poll(error) | RecvError::Read { error, .. } => error,
        }
    }
}

#[derive(Debug)]
pub enum SendError {
    UnboundBus(Bus),
    Write { bus: Bus, error: io::Error },
}

impl fmt::Display for SendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnboundBus(bus) => write!(f, "unbound CAN bus {}", bus.as_str()),
            Self::Write { bus, error } => write!(f, "CAN send on {} failed: {error}", bus.as_str()),
        }
    }
}

impl std::error::Error for SendError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::UnboundBus(_) => None,
            Self::Write { error, .. } => Some(error),
        }
    }
}

pub struct Yamcan {
    nonblocking: bool,
    backends: HashMap<Bus, Box<dyn Backend>>,
    // epoll stores an index into this list for each receive backend.
    receive_buses: Vec<Bus>,
    ready: OwnedFd,
}

impl Yamcan {
    pub fn new() -> io::Result<Self> {
        let fd = unsafe { libc::epoll_create1(libc::EPOLL_CLOEXEC) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            nonblocking: false,
            backends: HashMap::new(),
            receive_buses: Vec::new(),
            ready: unsafe { OwnedFd::from_raw_fd(fd) },
        })
    }

    /// Register an opened backend, which may use a different transport.
    pub fn add_backend(mut self, backend: impl Backend + 'static) -> io::Result<Self> {
        let bus = backend.bus();
        if self.backends.contains_key(&bus) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("duplicate CAN bus {}", bus.as_str()),
            ));
        }
        if let Some(receive_fd) = backend.receive_fd() {
            let mut event = libc::epoll_event {
                events: libc::EPOLLIN as u32,
                u64: self.receive_buses.len() as u64,
            };
            if unsafe {
                libc::epoll_ctl(
                    self.ready.as_raw_fd(),
                    libc::EPOLL_CTL_ADD,
                    receive_fd.as_raw_fd(),
                    &mut event,
                )
            } < 0
            {
                return Err(io::Error::last_os_error());
            }
            self.receive_buses.push(bus);
        }
        self.backends.insert(bus, Box::new(backend));
        Ok(self)
    }

    /// Receive a typed message and retain its source frame.
    pub fn recv(&self) -> Result<RxMessage, RecvError> {
        loop {
            let bus = self
                .wait_readable(self.nonblocking)
                .map_err(RecvError::Poll)?;
            match self.backends[&bus].recv_frame() {
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => continue,
                result => {
                    return result
                        .map(RxMessage::from)
                        .map_err(|error| RecvError::Read { bus, error });
                }
            }
        }
    }

    /// Return WouldBlock when the receive queue is empty.
    pub fn set_nonblocking(&mut self, enabled: bool) {
        self.nonblocking = enabled;
    }

    /// Send an outgoing message on its destination bus.
    pub fn send(&self, message: Message) -> Result<(), SendError> {
        let bus = message.bus();
        let backend = self.backends.get(&bus).ok_or(SendError::UnboundBus(bus))?;
        backend
            .send_frame(message.frame())
            .map_err(|error| SendError::Write { bus, error })
    }

    fn wait_readable(&self, nonblocking: bool) -> io::Result<Bus> {
        if self.receive_buses.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "no receive backends configured",
            ));
        }
        loop {
            let mut event = libc::epoll_event { events: 0, u64: 0 };
            let timeout = if nonblocking { 0 } else { -1 };
            let rc = unsafe { libc::epoll_wait(self.ready.as_raw_fd(), &mut event, 1, timeout) };
            if rc < 0 {
                let err = io::Error::last_os_error();
                if err.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(err);
            }
            if rc == 0 {
                return Err(io::ErrorKind::WouldBlock.into());
            }
            if event.events & libc::EPOLLIN as u32 != 0 {
                return Ok(self.receive_buses[event.u64 as usize]);
            }
            return Err(io::Error::other(
                "CAN receive backend reported a hangup or error",
            ));
        }
    }
}

impl AsRawFd for Yamcan {
    fn as_raw_fd(&self) -> RawFd {
        self.ready.as_raw_fd()
    }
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
