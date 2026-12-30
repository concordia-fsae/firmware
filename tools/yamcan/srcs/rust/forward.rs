use std::collections::HashSet;

use crate::rust_model_generated::{Bus, Network, RxMessage};
use crate::yamcan::Message;

#[path = "rust_routes_generated.rs"]
mod routes;

#[derive(Clone, Copy, Debug)]
pub enum ForwardPolicy {
    All,
    Bridged,
}

#[derive(Clone, Copy, Debug)]
pub struct ForwardRoute {
    pub source_bus: Bus,
    pub dest_bus: Bus,
    pub policy: ForwardPolicy,
    bridged_ids: &'static [u32],
}

impl ForwardRoute {
    fn forwards_id(&self, id: u32) -> bool {
        match self.policy {
            ForwardPolicy::All => true,
            ForwardPolicy::Bridged => self.bridged_ids.binary_search(&id).is_ok(),
        }
    }
}

/// The forwarding routes available to an application.
pub struct Routes {
    routes: Vec<ForwardRoute>,
}

impl Routes {
    /// Keep routes whose source and destination buses are available.
    pub fn for_buses(mut self, buses: impl IntoIterator<Item = Bus>) -> Self {
        let buses: HashSet<_> = buses.into_iter().collect();
        self.routes
            .retain(|route| buses.contains(&route.source_bus) && buses.contains(&route.dest_bus));
        self
    }

    pub fn iter(&self) -> impl Iterator<Item = &ForwardRoute> {
        self.routes.iter()
    }

    /// Return outgoing messages for all matching routes, or None when none match.
    pub fn get_routed_messages(&self, received: &RxMessage) -> Option<Vec<Message>> {
        let frame = received.frame();
        let messages: Vec<_> = self
            .routes
            .iter()
            .filter(|route| {
                route.source_bus == frame.bus && route.forwards_id(frame.arbitration_id())
            })
            .map(|route| Message::from_received(route.dest_bus, frame))
            .collect();
        (!messages.is_empty()).then_some(messages)
    }
}

impl Network {
    /// Forwarding routes declared for this generated node.
    pub fn get_routes() -> Routes {
        Routes {
            routes: routes::ROUTES.to_vec(),
        }
    }
}
