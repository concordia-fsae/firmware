use std::thread;
use std::time::Duration;

use clap::Parser;

use can_bridge::{EventProcessor, Filter, Filters, LogOptions, LogOutputs};
use yamcan_generated::{
    Bus, Message, Network, NetworkBus, ReceiveFilter, SocketBinding, SocketBindings, SocketMode,
    Yamcan, YamcanSocketcan, forward_route_for_pair, forward_routes_from_bus,
};

#[derive(Parser, Debug)]
#[command(
    name = "can-bridge",
    about = "Read one CAN interface, decode deterministically with yamcan, and emit raw plus decoded events."
)]
pub struct Args {
    /// Logical bus from the generated Yamcan network.
    #[arg(long, value_name = "BUS")]
    bus: Bus,

    #[arg(long = "id", short = 'i', value_name = "ID|START-END")]
    ids: Vec<String>,

    #[arg(long = "msg", short = 'm', value_name = "SUBSTR")]
    msgs: Vec<String>,

    #[arg(long = "sig", short = 's', value_name = "SUBSTR")]
    sigs: Vec<String>,

    #[arg(value_name = "IFACE")]
    input: String,

    #[arg(long = "forward-iface")]
    forward_iface: Option<String>,

    #[command(flatten)]
    logging: LogOptions,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    let bus = args.bus;

    let routes = forward_routes_from_bus(bus);

    let filters = Filters::from_parts(&args.ids, &args.msgs, &args.sigs)?;
    let status_enabled = args.logging.status_enabled();
    if status_enabled {
        println!("[bridge] listening on {}:{}", args.input, bus.as_str());
        print_filter_summary(&filters);
        if let Some(route) = routes.first() {
            println!(
                "[forward] route {} -> {}",
                route.source_bus.as_str(),
                route.dest_bus.as_str()
            );
        }
    }
    let outputs = LogOutputs::open(&args.logging, bus.as_str())?;

    if routes.len() > 1 && args.forward_iface.is_some() {
        return Err(format!(
            "Multiple forwarding routes are defined for bus '{}'; explicit route selection is not implemented yet",
            bus.as_str()
        )
        .into());
    }

    let mut bindings = SocketBindings::from([(
        bus,
        SocketBinding::new(args.input.as_str()).with_mode(SocketMode::Receive(ReceiveFilter::All)),
    )]);
    let mut forwarding = Vec::new();
    match (routes.first(), args.forward_iface.as_deref()) {
        (Some(route), Some(dest)) => {
            if !Network::bus_descriptor_for(route.dest_bus).is_some_and(|desc| desc.is_virtual()) {
                return Err(format!(
                    "Forward destination {} must be a virtual bus",
                    route.dest_bus.as_str()
                )
                .into());
            }
            forwarding.push(*route);
            let mode = match forward_route_for_pair(route.dest_bus, bus) {
                Some(reverse) => {
                    forwarding.push(*reverse);
                    SocketMode::Receive(ReceiveFilter::All)
                }
                None => SocketMode::TransmitOnly,
            };
            if bindings
                .insert(route.dest_bus, SocketBinding::new(dest).with_mode(mode))
                .is_some()
            {
                return Err(format!("duplicate CAN bus {}", route.dest_bus.as_str()).into());
            }
        }
        (Some(route), None) => {
            if status_enabled {
                eprintln!(
                    "[forward] no --forward-iface supplied for {}",
                    route.dest_bus.as_str()
                );
            }
        }
        (None, Some(dest)) => {
            return Err(format!("No forwarding route from {} to {dest}", bus.as_str()).into());
        }
        (None, None) => {}
    }

    let mut processor = EventProcessor::new(filters, outputs);
    let open_yamcan = || -> std::io::Result<Yamcan> {
        let backends = YamcanSocketcan::open_bindings(&bindings)?;
        backends
            .into_iter()
            .try_fold(Yamcan::new()?, Yamcan::add_backend)
    };
    loop {
        let yamcan = match open_yamcan() {
            Ok(yamcan) => yamcan,
            Err(error) => {
                eprintln!("[bridge] {error}");
                thread::sleep(Duration::from_secs(1));
                continue;
            }
        };
        loop {
            let event = match yamcan.recv() {
                Ok(event) => event,
                Err(error) => {
                    eprintln!("[bridge] receive error: {error}");
                    break;
                }
            };
            if let Some(route) = forwarding
                .iter()
                .find(|route| route.source_bus == event.bus())
            {
                let id = event.arbitration_id();
                if route.forwards_id(id) {
                    if let Err(error) =
                        yamcan.send(Message::from_received(route.dest_bus, event.frame()))
                    {
                        let message_name = route
                            .forwarded_message_for_id(id)
                            .map(|message| message.name)
                            .unwrap_or("unknown");
                        eprintln!(
                            "[forward] failed {} -> {} for {} (0x{:X}): {error}",
                            route.source_bus.as_str(),
                            route.dest_bus.as_str(),
                            message_name,
                            id
                        );
                    }
                }
            }
            processor.handle_event(bindings[&event.bus()].iface(), event);
            processor.tick();
        }
        thread::sleep(Duration::from_secs(1));
    }
}

fn print_filter_summary(filters: &Filters) {
    let configured = filters.filters();
    if configured.is_empty() {
        println!("[filters] none");
        return;
    }

    let ids = configured
        .iter()
        .filter_map(|filter| match filter {
            Filter::IdRange(range) => Some(range.to_string()),
            _ => None,
        })
        .collect::<Vec<_>>();
    if !ids.is_empty() {
        println!("[filters] id: {}", ids.join(", "));
    }

    let messages = configured
        .iter()
        .filter_map(|filter| match filter {
            Filter::Message(message) => Some(message.name),
            _ => None,
        })
        .collect::<Vec<_>>();
    if !messages.is_empty() {
        println!("[filters] msg: {}", messages.join(", "));
    }

    let signals = configured
        .iter()
        .filter_map(|filter| match filter {
            Filter::Signal(signal) => Some(signal.name()),
            _ => None,
        })
        .collect::<Vec<_>>();
    if !signals.is_empty() {
        println!("[filters] sig: {}", signals.join(", "));
    }
}
