use crate::NetworkBus;

pub use crate::rust_decode_generated::{
    forward_route_for_bus, forward_route_for_pair, forward_routes_from_bus,
};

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
