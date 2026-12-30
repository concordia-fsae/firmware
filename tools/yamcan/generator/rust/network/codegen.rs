//! Prepare network-wide artifacts from the resolved network.

use std::collections::BTreeMap;
use std::ops::Range;
use std::path::Path;

use anyhow::{Result, bail, ensure};

use crate::codegen::GenCodegen;
use crate::network_model::{Bus, Frame, Network, Signal};

pub(crate) struct NetworkReports {
    pub(super) stats: Range<usize>,
    pub(super) dbc: Range<usize>,
}

impl NetworkReports {
    pub(crate) fn new(network: &Network, dbc: bool, stats: bool) -> Result<Self> {
        if !stats {
            for bus in &network.buses {
                validate_bus_name(bus)?;
            }
        }
        let bus_count = network.buses.len();
        Ok(Self {
            stats: 0..if stats { bus_count } else { 0 },
            dbc: 0..if dbc { bus_count } else { 0 },
        })
    }
}

fn validate_bus_name(bus: &Bus) -> Result<()> {
    ensure!(
        Path::new(&bus.name)
            .file_name()
            .is_some_and(|name| name == bus.name.as_str()),
        "invalid bus name {:?}",
        bus.name
    );
    Ok(())
}

pub(crate) struct DbcCodegen {
    bus_index: usize,
    pub(crate) node_ids: BTreeMap<String, usize>,
}

impl DbcCodegen {
    pub(super) fn new(bus_index: usize) -> Self {
        Self {
            bus_index,
            node_ids: BTreeMap::new(),
        }
    }

    pub(super) fn bus<'a>(&self, network: &'a Network) -> &'a Bus {
        &network.buses[self.bus_index]
    }

    pub(super) fn signals<'a>(
        &self,
        network: &'a Network,
    ) -> impl Iterator<Item = (u32, &'a Signal)> + use<'a> {
        self.bus(network).signals.iter().map(move |binding| {
            let frame = &network.frames[binding.frame];
            (frame.arbitration_id, frame.field(&binding.name))
        })
    }
}

impl GenCodegen<Network> for DbcCodegen {
    fn build(mut self, network: &Network) -> Self {
        self.node_ids = network
            .nodes
            .iter()
            .enumerate()
            .map(|(index, node)| (node.key.clone(), index))
            .collect();
        self
    }
}

pub(crate) struct StatsCodegen {
    bus_index: usize,
    pub(super) bus_name: String,
    pub(super) baudrate: Option<u32>,
    pub(super) node_count: usize,
    pub(crate) bits_per_second: f64,
    pub(crate) frames_per_second: f64,
    pub(crate) unscheduled_bits: u32,
    pub(crate) unscheduled_frames: usize,
    pub(crate) scheduled_frames: usize,
}

impl StatsCodegen {
    pub(super) fn new(network: &Network, bus_index: usize) -> Result<Self> {
        let bus = &network.buses[bus_index];
        validate_bus_name(bus)?;
        for frame in bus.frames.iter().map(|&id| &network.frames[id]) {
            if !frame.unscheduled && frame.source_buses.contains(&bus.name) {
                ensure!(
                    frame.period_ms.is_some_and(|period| period != 0),
                    "{} has a zero transmission period",
                    frame.name
                );
            }
        }
        Ok(Self {
            bus_index,
            bus_name: bus.name.clone(),
            baudrate: bus.baudrate,
            node_count: bus.nodes.len(),
            bits_per_second: 0.0,
            frames_per_second: 0.0,
            unscheduled_bits: 0,
            unscheduled_frames: 0,
            scheduled_frames: 0,
        })
    }

    pub(crate) fn usage(&self) -> f64 {
        self.baudrate
            .map_or(0.0, |rate| self.bits_per_second / f64::from(rate))
    }
}

impl GenCodegen<Network> for StatsCodegen {
    fn build(mut self, network: &Network) -> Self {
        let bus = &network.buses[self.bus_index];
        let mut bits_per_second = 0.0;
        let mut frames_per_second = 0.0;
        let mut unscheduled_bits = 0;
        let mut unscheduled_frames = 0;
        let mut scheduled_frames = 0;
        for &id in &bus.frames {
            let frame = &network.frames[id];
            if !frame.source_buses.contains(&bus.name) {
                continue;
            }
            let bits = 43
                + u32::from(frame.payload_length) * 8
                + if frame.arbitration_id <= 0x7ff {
                    11
                } else {
                    29
                };
            if frame.unscheduled {
                unscheduled_bits += bits;
                unscheduled_frames += 1;
                continue;
            }
            let period = frame.period_ms.unwrap();
            let rate = 1000.0 / f64::from(period);
            scheduled_frames += 1;
            bits_per_second += f64::from(bits) * rate;
            frames_per_second += rate;
        }

        self.bits_per_second = bits_per_second;
        self.frames_per_second = frames_per_second;
        self.unscheduled_bits = unscheduled_bits;
        self.unscheduled_frames = unscheduled_frames;
        self.scheduled_frames = scheduled_frames;
        self
    }
}

pub(crate) struct Manifest {
    pub(super) nodes: BTreeMap<String, BTreeMap<String, u32>>,
}

impl Manifest {
    pub(crate) fn new(
        network: &Network,
        filters: &[String],
        ignore_nodes: &[String],
    ) -> Result<Self> {
        if filters.is_empty() {
            bail!("No manifest filters specified!");
        }
        let filters: Vec<_> = filters.iter().map(|filter| Filter::parse(filter)).collect();
        let mut nodes = BTreeMap::new();
        for node in &network.nodes {
            if ignore_nodes.contains(&node.key) {
                continue;
            }
            let messages = node
                .transmitted_frames
                .iter()
                .chain(&node.received_frames)
                .map(|&id| {
                    let frame = &network.frames[id];
                    (frame.name.as_str(), frame)
                })
                .collect();
            let mut selected = BTreeMap::new();
            for (index, source) in [Some(node.key.as_str()), Some(node.alias.as_str()), None]
                .into_iter()
                .enumerate()
            {
                if index == 1 && node.key == node.alias {
                    continue;
                }
                for filter in filters
                    .iter()
                    .filter(|filter| filter.node.as_deref() == source)
                {
                    filter.apply(&node.alias, &messages, &mut selected)?;
                }
            }
            if !selected.is_empty() {
                nodes.insert(node.alias.clone(), selected);
            }
        }
        Ok(Self { nodes })
    }
}

struct Filter {
    node: Option<String>,
    needle: String,
    output_name: String,
}

impl Filter {
    fn parse(value: &str) -> Self {
        let (node, filter) = value
            .split_once(':')
            .map_or((None, value), |(node, filter)| (Some(node), filter));
        let (needle, name) = filter.split_once('=').unwrap_or((filter, filter));
        Self {
            node: node.map(str::to_owned),
            needle: needle.to_owned(),
            output_name: if name.is_empty() { needle } else { name }.to_owned(),
        }
    }

    fn ambiguity(&self, alias: &str) -> anyhow::Error {
        anyhow::anyhow!(
            "Signal filter '{}' has multiple matches in node '{alias}'.\nConsider using a 'node:filter=alt' format.",
            self.needle
        )
    }

    fn apply(
        &self,
        alias: &str,
        messages: &BTreeMap<&str, &Frame>,
        selected: &mut BTreeMap<String, u32>,
    ) -> Result<()> {
        let mut matches = messages
            .iter()
            .filter(|(name, _)| name.contains(&self.needle));
        let Some((_, first)) = matches.next() else {
            return Ok(());
        };
        let frame = if matches.next().is_none() {
            first
        } else if let Some(exact) = messages.get(self.needle.as_str()) {
            exact
        } else if self.node.is_some() {
            return Err(self.ambiguity(alias));
        } else {
            return Ok(());
        };
        if let Some(previous) = selected.insert(self.output_name.clone(), frame.arbitration_id) {
            if previous != frame.arbitration_id {
                return Err(self.ambiguity(alias));
            }
        }
        Ok(())
    }
}
