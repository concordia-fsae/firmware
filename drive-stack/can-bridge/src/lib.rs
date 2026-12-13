use std::collections::HashMap;
use std::error::Error;
use std::ops::RangeInclusive;
use std::time::{Duration, Instant};

use yamcan_generated::{
    Bus, MessageDescriptor, Network, NetworkBus, RxMessage, SignalId, SignalMeasurement,
};

pub mod log_backends;
pub mod records;
pub use records::{JsonRecord, LineProtocolRecord, LogRecord, TerminalRecord};

pub use log_backends::{LogOptions, LogOutputs};

pub use yamcan_socketcan::{open_socket as open_socketcan, send_can_frame};

pub struct EventProcessor {
    filters: Filters,
    bandwidth_bits: HashMap<Bus, (String, u64)>,
    last_bandwidth_report: Instant,
    outputs: LogOutputs,
}

impl EventProcessor {
    pub fn new(filters: Filters, outputs: LogOutputs) -> Self {
        Self {
            filters,
            bandwidth_bits: HashMap::new(),
            last_bandwidth_report: Instant::now(),
            outputs,
        }
    }

    pub fn tick(&mut self) {
        if !self.outputs.status_enabled() {
            return;
        }
        let elapsed = self.last_bandwidth_report.elapsed();
        if elapsed < Duration::from_secs(60) {
            return;
        }

        for (bus, (iface, bits)) in self.bandwidth_bits.drain() {
            eprintln!(
                "[{}:{}] {:.3} bits/s over {:?}",
                iface,
                bus.as_str(),
                bits as f64 / elapsed.as_secs_f64(),
                elapsed
            );
        }
        self.last_bandwidth_report = Instant::now();
    }

    pub fn handle_event(&mut self, iface: &str, event: RxMessage) {
        let id_bits = if event.is_extended() { 29 } else { 11 };
        let estimated_bits = 43 + id_bits + u64::from(event.dlc()) * 8;
        let (_, bits) = self
            .bandwidth_bits
            .entry(event.bus())
            .or_insert_with(|| (iface.to_owned(), 0));
        *bits = bits.saturating_add(estimated_bits);

        if !self.outputs.is_enabled() {
            return;
        }
        let Some(members) = self.filters.matches(&event) else {
            return;
        };
        self.outputs
            .write(LogRecord::new(iface.to_owned(), event, members));
    }
}

#[derive(Clone)]
pub struct Filters {
    filters: Vec<Filter>,
}

#[derive(Clone)]
pub enum Filter {
    IdRange(IdRange),
    Message(MessageDescriptor<Bus>),
    Signal(SignalId),
}

impl Filters {
    pub fn from_parts(
        ids: &[String],
        msgs: &[String],
        sigs: &[String],
    ) -> Result<Self, Box<dyn Error>> {
        let mut filters = Vec::new();
        for tok in ids {
            let range = IdRange::new(tok).map_err(|()| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    format!("invalid CAN ID range '{tok}'"),
                )
            })?;
            if let Some(range) = range {
                filters.push(Filter::IdRange(range));
            }
        }
        let message_patterns: Vec<_> = msgs.iter().map(|pattern| pattern.to_lowercase()).collect();
        if !message_patterns.is_empty() {
            filters.extend(
                Network::message_descriptors()
                    .iter()
                    .filter(|message| matches_name(message.name, &message_patterns))
                    .map(|message| Filter::Message(*message)),
            );
        }
        let signal_patterns: Vec<_> = sigs.iter().map(|pattern| pattern.to_lowercase()).collect();
        if !signal_patterns.is_empty() {
            filters.extend(
                SignalId::all()
                    .filter(|signal| matches_name(signal.name(), &signal_patterns))
                    .map(Filter::Signal),
            );
        }
        Ok(Self { filters })
    }

    pub fn matches(&self, message: &RxMessage) -> Option<Vec<SignalMeasurement>> {
        if self.filters.is_empty() {
            return Some(message.measurements());
        }

        let has_frame_filter = self
            .filters
            .iter()
            .any(|filter| matches!(filter, Filter::IdRange(_) | Filter::Message(_)));
        if has_frame_filter
            && !self.filters.iter().any(|filter| match filter {
                Filter::IdRange(range) => range.contains(message.arbitration_id()),
                Filter::Message(descriptor) => {
                    descriptor.bus == message.bus() && descriptor.id == message.arbitration_id()
                }
                Filter::Signal(_) => false,
            })
        {
            return None;
        }

        let mut measurements = message.measurements();
        if self
            .filters
            .iter()
            .any(|filter| matches!(filter, Filter::Signal(_)))
        {
            measurements.retain(|measurement| {
                self.filters.iter().any(
                    |filter| matches!(filter, Filter::Signal(signal) if *signal == measurement.signal()),
                )
            });
            if measurements.is_empty() {
                return None;
            }
        }
        Some(measurements)
    }

    pub fn filters(&self) -> &[Filter] {
        &self.filters
    }
}

#[derive(Clone)]
pub struct IdRange(RangeInclusive<u32>);

impl IdRange {
    pub fn new(input: &str) -> Result<Option<Self>, ()> {
        let input = input.trim();
        if input.is_empty() {
            return Ok(None);
        }

        if let Some((start, end)) = input.split_once('-') {
            let start = parse_u32_id(start.trim())?;
            let end = parse_u32_id(end.trim())?;
            let (start, end) = if start <= end {
                (start, end)
            } else {
                (end, start)
            };
            Ok(Some(Self(start..=end)))
        } else {
            let id = parse_u32_id(input)?;
            Ok(Some(Self(id..=id)))
        }
    }

    pub fn contains(&self, x: u32) -> bool {
        self.0.contains(&x)
    }
}

impl std::fmt::Display for IdRange {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let start = self.0.start();
        let end = self.0.end();
        if start == end {
            write!(formatter, "0x{start:X} ({start})")
        } else {
            write!(formatter, "0x{start:X}-0x{end:X} ({start}-{end})")
        }
    }
}

fn parse_u32_id(tok: &str) -> Result<u32, ()> {
    let t = tok.trim().to_lowercase();
    if let Some(hex) = t.strip_prefix("0x") {
        u32::from_str_radix(hex, 16).map_err(|_| ())
    } else if t.chars().any(|c| matches!(c, 'a'..='f')) {
        u32::from_str_radix(&t, 16).map_err(|_| ())
    } else {
        t.parse::<u32>().map_err(|_| ())
    }
}

fn matches_name(name: &str, patterns: &[String]) -> bool {
    if patterns.is_empty() {
        return true;
    }
    let lower = name.to_lowercase();
    patterns.iter().any(|pattern| lower.contains(pattern))
}
