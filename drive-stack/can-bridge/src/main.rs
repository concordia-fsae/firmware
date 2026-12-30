use std::collections::{HashSet, hash_map::Entry};
use std::io::ErrorKind;
use std::str::FromStr;
use std::thread;
use std::time::{Duration, Instant};

use clap::Parser;

use can_bridge::{EventProcessor, Filter, Filters, LogOptions, LogOutputs};
use yamcan_generated::{
    Bus, Network, NetworkBus, ReceiveFilter, RecvError, SocketBinding, SocketBindings, SocketMode,
    Yamcan, YamcanSocketcan,
};

const MAX_FREQUENCY_HZ: u64 = 1_000;

#[derive(Parser, Debug)]
#[command(
    name = "can-bridge",
    about = "Read and log CAN traffic, and forward between configured buses."
)]
pub struct Args {
    /// Bind a logical bus to a SocketCAN interface. Repeat for multiple buses.
    #[arg(long, value_name = "BUS=IFACE", value_delimiter = ',', required = true)]
    bus: Vec<BusInterface>,

    /// Drain pending CAN frames at this frequency.
    #[arg(long, default_value_t = MAX_FREQUENCY_HZ, value_parser = clap::value_parser!(u64).range(1..=MAX_FREQUENCY_HZ))]
    frequency_hz: u64,

    #[arg(long = "id", short = 'i', value_name = "ID|START-END")]
    ids: Vec<String>,

    #[arg(long = "msg", short = 'm', value_name = "SUBSTR")]
    msgs: Vec<String>,

    #[arg(long = "sig", short = 's', value_name = "SUBSTR")]
    sigs: Vec<String>,

    #[command(flatten)]
    logging: LogOptions,
}

#[derive(Clone, Debug)]
struct BusInterface {
    bus: Bus,
    iface: String,
}

impl FromStr for BusInterface {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let (bus, iface) = value
            .split_once('=')
            .filter(|(bus, iface)| !bus.is_empty() && !iface.is_empty() && !iface.contains('='))
            .ok_or_else(|| format!("expected BUS=IFACE, got '{value}'"))?;
        Ok(Self {
            bus: bus.parse()?,
            iface: iface.to_owned(),
        })
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    let period = Duration::from_nanos(1_000_000_000_u64.div_ceil(args.frequency_hz));
    let mut bindings = SocketBindings::new();
    let mut interfaces = HashSet::new();
    for BusInterface { bus, iface } in &args.bus {
        let Entry::Vacant(entry) = bindings.entry(*bus) else {
            return Err(format!("duplicate CAN bus {}", bus.as_str()).into());
        };
        if !interfaces.insert(iface.as_str()) {
            return Err(format!("duplicate CAN interface {iface}").into());
        }
        entry.insert(
            SocketBinding::new(iface.as_str()).with_mode(SocketMode::Receive(ReceiveFilter::All)),
        );
    }

    let filters = Filters::from_parts(&args.ids, &args.msgs, &args.sigs)?;
    let status_enabled = args.logging.status_enabled();
    if status_enabled {
        print_filter_summary(&filters);
    }

    let outputs = LogOutputs::open(&args.logging, args.bus[0].bus.as_str())?;
    let mut processor = EventProcessor::new(filters, outputs);
    let open_yamcan = || -> std::io::Result<Yamcan> {
        let backends = YamcanSocketcan::open_bindings(&bindings)?;
        backends
            .into_iter()
            .try_fold(Yamcan::new()?, Yamcan::add_backend)
    };
    let forwarding = Network::get_routes().for_buses(bindings.keys().copied());
    if status_enabled {
        for BusInterface { bus, iface } in &args.bus {
            println!("[bridge] binding {iface}:{}", bus.as_str());
        }
        for route in forwarding.iter() {
            println!(
                "[forward] route {} -> {}",
                route.source_bus.as_str(),
                route.dest_bus.as_str()
            );
        }
    }
    loop {
        let mut yamcan = match open_yamcan() {
            Ok(yamcan) => yamcan,
            Err(error) => {
                eprintln!("[bridge] {error}");
                thread::sleep(Duration::from_secs(1));
                continue;
            }
        };
        yamcan.set_nonblocking(true);
        let mut next_cycle = Instant::now() + period;
        'cycles: loop {
            let now = Instant::now();
            if now > next_cycle {
                // Skip missed cycles while keeping the original cadence.
                let late = now - next_cycle;
                let cycle_offset =
                    Duration::from_nanos((late.as_nanos() % period.as_nanos()) as u64);
                next_cycle = now + (period - cycle_offset);
            }
            thread::sleep(next_cycle.saturating_duration_since(now));
            next_cycle += period;

            'drain: loop {
                let event = match yamcan.recv() {
                    Ok(event) => event,
                    Err(RecvError::Poll(error)) if error.kind() == ErrorKind::WouldBlock => break 'drain,
                    Err(error) => {
                        eprintln!("[bridge] receive error: {error}");
                        break 'cycles;
                    }
                };
                if let Some(messages) = forwarding.get_routed_messages(&event) {
                    for message in messages {
                        let destination = message.bus();
                        if let Err(error) = yamcan.send(message) {
                            eprintln!(
                                "[forward] failed {} -> {} for {} (0x{:X}): {error}",
                                event.bus().as_str(),
                                destination.as_str(),
                                event.name().unwrap_or("unknown"),
                                event.arbitration_id()
                            );
                        }
                    }
                }
                processor.handle_event(bindings[&event.bus()].iface(), event);
            }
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
