//! Build the resolved network from ordered YAML definitions.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_yaml::{Mapping, Value};

use crate::network_model::*;
use crate::wire::{Endianness, SignalDefinition, frame_crc};

#[derive(Deserialize)]
#[serde(untagged)]
enum List<T> {
    One(T),
    Many(Vec<T>),
}

impl<T> List<T> {
    fn into_vec(self) -> Vec<T> {
        match self {
            Self::One(value) => vec![value],
            Self::Many(values) => values,
        }
    }

    fn iter(&self) -> std::slice::Iter<'_, T> {
        match self {
            Self::One(value) => std::slice::from_ref(value).iter(),
            Self::Many(values) => values.iter(),
        }
    }

    fn contains(&self, value: &T) -> bool
    where
        T: PartialEq,
    {
        match self {
            Self::One(item) => item == value,
            Self::Many(items) => items.contains(value),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BusDef {
    name: String,
    description: String,
    default_endianness: Endianness,
    interface_type: Option<String>,
    baudrate: Option<u32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct NodeDef {
    description: String,
    on_buses: List<String>,
    duplicate_node: Option<u32>,
    base_id: Option<u32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MessageDef {
    #[serde(default)]
    description: String,
    cycle_time_ms: Option<u32>,
    timeout_period_ms: Option<u32>,
    id: Option<u32>,
    id_offset: Option<u32>,
    length_bytes: Option<u8>,
    message_type: Option<String>,
    source_buses: Option<List<String>>,
    signals: Option<Mapping>,
    #[serde(default)]
    unscheduled: bool,
    template: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RxDef {
    messages: Option<Mapping>,
    signals: Option<Mapping>,
    receive_all_messages_on_buses: Option<List<String>>,
    forwarding: Option<Vec<ForwardDef>>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SubscriptionDef {
    source_buses: Option<List<String>>,
    #[serde(default)]
    unrecorded: bool,
    node: Option<List<u32>>,
}

#[derive(Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum ForwardPolicy {
    #[default]
    All,
    Bridged,
    Injected,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ForwardDef {
    source_bus: Option<String>,
    dest_bus: String,
    #[serde(default)]
    policy: ForwardPolicy,
    bridged_messages: Option<Vec<String>>,
    injected_messages: Option<Vec<String>>,
}

struct NodeInput {
    node: Node,
    directory: PathBuf,
    base_id: Option<u32>,
    rx: RxDef,
    bridge_sources: BTreeSet<(String, FrameId)>,
    signal_order: Vec<(String, FrameId, usize)>,
}

fn yaml<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let file = File::open(path).with_context(|| format!("reading {}", path.display()))?;
    let value: Value =
        serde_yaml::from_reader(file).with_context(|| format!("parsing {}", path.display()))?;
    serde_yaml::from_value(value).with_context(|| format!("validating {}", path.display()))
}

fn key(value: &Value) -> Result<&str> {
    value.as_str().context("expected a string name")
}

fn mapping(value: Value) -> Result<Mapping> {
    match value {
        Value::Null => Ok(Mapping::new()),
        Value::Mapping(map) => Ok(map),
        _ => bail!("expected a YAML mapping"),
    }
}

fn definitions(path: &Path, name: &str) -> Result<Mapping> {
    let mut root = mapping(yaml(path)?)?;
    mapping(root.remove(name).unwrap_or(Value::Null))
}

fn enum_tables(directory: &Path) -> Result<Vec<DiscreteValues>> {
    let definitions: Mapping = yaml(&directory.join("discrete_values.yaml"))?;
    definitions
        .into_iter()
        .map(|(name, values)| {
            let name = key(&name)?.to_owned();
            let mut seen = BTreeSet::new();
            let values = mapping(values)?
                .into_iter()
                .map(|(label, value)| {
                    let label = key(&label)?.to_owned();
                    ensure!(
                        !label.is_empty()
                            && label
                                .chars()
                                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_'),
                        "invalid enum label {name}.{label}"
                    );
                    let value = value.as_i64().context("enum value must be an integer")?;
                    ensure!(seen.insert(value), "duplicate enum value {name}={value}");
                    Ok((label, value))
                })
                .collect::<Result<Vec<_>>>()?;
            ensure!(!values.is_empty(), "discrete table {name} is empty");
            Ok(DiscreteValues { name, values })
        })
        .collect()
}

fn buses(directory: &Path) -> Result<Vec<Bus>> {
    let mut buses = Vec::<Bus>::new();
    for entry in fs::read_dir(directory.join("buses"))? {
        let file = entry?.path();
        if file.extension().is_none_or(|ext| ext != "yaml") {
            continue;
        }
        let def: BusDef = yaml(&file)?;
        let _ = def.default_endianness;
        let interface = def.interface_type.unwrap_or_else(|| "physical".into());
        ensure!(!def.name.is_empty(), "empty bus name");
        ensure!(
            !buses.iter().any(|b| b.name == def.name),
            "duplicate bus {}",
            def.name
        );
        ensure!(
            match (interface.as_str(), def.baudrate) {
                ("physical", Some(500_000 | 1_000_000)) | ("virtual", None) => true,
                _ => false,
            },
            "invalid baudrate or interface type for bus {}",
            def.name
        );
        buses.push(Bus {
            name: def.name,
            description: def.description,
            interface,
            baudrate: def.baudrate,
            nodes: vec![],
            frames: vec![],
            signals: vec![],
        });
    }
    Ok(buses)
}

fn nodes(directory: &Path, buses: &[Bus]) -> Result<Vec<NodeInput>> {
    let mut nodes = Vec::new();
    for entry in fs::read_dir(directory.join("data/components"))? {
        let directory = entry?.path();
        if !directory.is_dir() {
            continue;
        }
        let name = directory
            .file_name()
            .and_then(|n| n.to_str())
            .context("invalid node name")?;
        for kind in ["message", "signals"] {
            ensure!(
                directory.join(format!("{name}-{kind}.yaml")).is_file(),
                "missing {kind} definition for {name}"
            );
        }
        let file = directory.join(format!("{name}.yaml"));
        if !file.is_file() {
            continue;
        }
        let def: NodeDef = yaml(&file)?;
        let on_buses = def.on_buses.into_vec();
        for name in &on_buses {
            ensure!(
                buses.iter().any(|bus| &bus.name == name),
                "undefined bus {name}"
            );
        }
        for index in 0..def.duplicate_node.unwrap_or(1) {
            let duplicate_index = def.duplicate_node.map(|_| index);
            let (key, alias) = if duplicate_index.is_some() {
                (format!("{name}_{index}"), format!("{name}{index}"))
            } else {
                (name.into(), name.into())
            };
            let rx_file = directory.join(format!("{name}-rx.yaml"));
            nodes.push(NodeInput {
                node: Node {
                    key,
                    alias,
                    name: name.into(),
                    description: def.description.clone(),
                    duplicate_index,
                    duplicate_count: def.duplicate_node,
                    buses: on_buses.clone(),
                    transmitted_frames: vec![],
                    received_frames: vec![],
                    subscriptions: vec![],
                    forward_routes: vec![],
                },
                directory: directory.clone(),
                base_id: def.base_id,
                rx: if rx_file.is_file() {
                    yaml(&rx_file)?
                } else {
                    RxDef::default()
                },
                bridge_sources: BTreeSet::new(),
                signal_order: vec![],
            });
        }
    }
    Ok(nodes)
}

fn resolve_signals(
    input: &mut NodeInput,
    frames: &mut Vec<Frame>,
    templates: &Mapping,
    message_templates: &Mapping,
    discrete: &[DiscreteValues],
    ids: &mut BTreeSet<u32>,
) -> Result<()> {
    let component = &input.node.name;
    let prefix = input.node.alias.to_ascii_uppercase();
    let local_defs = definitions(
        &input.directory.join(format!("{component}-signals.yaml")),
        "signals",
    )?;
    let mut signal_defs = BTreeMap::new();
    for (name, def) in local_defs {
        let mut def = mapping(def)?;
        if let Some(template) = def.get("template").cloned() {
            let defaults = templates
                .get(&template)
                .with_context(|| format!("unknown signal template {template:?}"))?;
            def.extend(mapping(defaults.clone())?);
        }
        let name = key(&name)?;
        ensure!(
            name.chars().all(char::is_alphanumeric) && !name.is_empty(),
            "invalid signal name {name:?}"
        );
        signal_defs.insert(name.to_owned(), def);
    }
    let mut shared_signals = Vec::<Signal>::new();
    let mut locals = BTreeMap::<String, usize>::new();
    let mut message_signals = Vec::<(usize, Vec<usize>)>::new();
    let message_defs = definitions(
        &input.directory.join(format!("{component}-message.yaml")),
        "messages",
    )?;
    for (name, def) in message_defs {
        let name = key(&name)?;
        ensure!(
            name.chars().all(char::is_alphanumeric) && !name.is_empty(),
            "invalid message name {name:?}"
        );
        let full_name = format!("{prefix}_{name}");
        let mut def = mapping(def)?;
        if let Some(template) = def.get("template").cloned() {
            let defaults = message_templates
                .get(&template)
                .with_context(|| format!("unknown message template {template:?}"))?;
            def.extend(mapping(defaults.clone())?);
        }
        ensure!(
            def.contains_key("signals"),
            "{full_name} does not define its signals"
        );
        let def: MessageDef = serde_yaml::from_value(Value::Mapping(def))
            .with_context(|| format!("validating {full_name}"))?;
        let _ = def.template;
        let offset = input.node.duplicate_index.unwrap_or(0);
        let id = match (def.id, def.id_offset) {
            (Some(id), None) => id.checked_add(offset),
            (None, Some(id_offset)) => input
                .base_id
                .context("message id offset has no base id")?
                .checked_add(id_offset)
                .and_then(|id| id.checked_add(offset)),
            _ => bail!("{full_name} must define an id or idOffset"),
        }
        .context("CAN id overflow")?;
        ensure!(
            id <= 0x1fff_ffff && ids.insert(id),
            "invalid or duplicate CAN id 0x{id:x}"
        );
        let period = def.cycle_time_ms;
        let timeout = match (def.unscheduled, def.timeout_period_ms, period) {
            (true, timeout, _) => timeout.filter(|&n| n != 0).unwrap_or(1000),
            (false, timeout, Some(period)) => {
                let timeout = timeout
                    .filter(|&n| n != 0)
                    .unwrap_or(period.saturating_mul(10));
                ensure!(
                    period <= timeout,
                    "timeout shorter than period on {full_name}"
                );
                timeout
            }
            _ => bail!("scheduled message {full_name} has no period"),
        };
        let frame_id = frames.len();
        let fault_message = def.message_type.as_deref() == Some("faults");
        let mut assigned = Vec::new();
        let mut end_bit = 0u8;
        let mut roles = Vec::new();
        for (signal_name, attributes) in def.signals.unwrap_or_default() {
            let name = key(&signal_name)?;
            let attrs = mapping(attributes)?;
            let signal_index = if let Some(template) = attrs.get("template") {
                for forbidden in [
                    "unit",
                    "nativeRepresentation",
                    "validationRole",
                    "discreteValues",
                ] {
                    ensure!(
                        !attrs.contains_key(forbidden),
                        "signal {name} overrides template {forbidden}"
                    );
                }
                let mut spec = mapping(
                    templates
                        .get(template)
                        .with_context(|| format!("unknown signal template {template:?}"))?
                        .clone(),
                )?;
                spec.extend(attrs.clone());
                spec.remove("startBit");
                let signal: SignalDefinition = serde_yaml::from_value(Value::Mapping(spec))?;
                let signal = signal.resolve(format!("{prefix}_{name}"), frame_id, discrete)?;
                shared_signals.push(signal);
                shared_signals.len() - 1
            } else if let Some(index) = locals.get(name) {
                *index
            } else {
                let spec = signal_defs
                    .get(name)
                    .with_context(|| format!("undefined signal {prefix}_{name}"))?;
                let signal: SignalDefinition =
                    serde_yaml::from_value(Value::Mapping(spec.clone()))?;
                let signal = signal.resolve(format!("{prefix}_{name}"), frame_id, discrete)?;
                shared_signals.push(signal);
                let index = shared_signals.len() - 1;
                locals.insert(name.to_owned(), index);
                index
            };
            let signal = &mut shared_signals[signal_index];
            let start = attrs
                .get("startBit")
                .map(|value| serde_yaml::from_value::<u8>(value.clone()))
                .transpose()?
                .unwrap_or(0);
            signal.wire.start_bit = if start == 0 { end_bit } else { start };
            signal.definition_frame = frame_id;
            end_bit = signal
                .wire
                .start_bit
                .checked_add(signal.wire.bit_width)
                .context("signal placement overflow")?;
            ensure!(
                end_bit <= 64,
                "signal {} does not fit within a CAN frame",
                signal.name
            );
            ensure!(
                !fault_message || signal.discrete_values.as_deref() == Some("faultStatus"),
                "fault messages require faultStatus values"
            );
            if signal.role != Role::None {
                ensure!(
                    !roles.contains(&signal.role),
                    "duplicate validation role on {full_name}"
                );
                roles.push(signal.role);
            }
            assigned.push(signal_index);
        }
        let length = def.length_bytes.unwrap_or(end_bit.div_ceil(8));
        ensure!(
            length <= 8 && def.length_bytes.is_none_or(|n| n != 0) && end_bit.div_ceil(8) <= length,
            "invalid length for {full_name}"
        );
        frames.push(Frame {
            key: frame_id,
            name: full_name,
            description: def.description,
            arbitration_id: id,
            payload_length: length,
            sender: input.node.key.clone(),
            source_buses: def
                .source_buses
                .map(List::into_vec)
                .filter(|buses| !buses.is_empty())
                .unwrap_or_else(|| input.node.buses.clone()),
            period_ms: period,
            timeout_ms: timeout,
            unscheduled: def.unscheduled,
            fault_message,
            forwarded: false,
            injected: false,
            origin_bus: None,
            wire_crc: -1,
            checksum: None,
            signals: vec![],
        });
        message_signals.push((frame_id, assigned));
        input.node.transmitted_frames.push(frame_id);
    }
    for (frame, assigned) in message_signals {
        for index in assigned {
            let signal = &shared_signals[index];
            upsert_signal(
                &mut input.signal_order,
                &signal.name,
                signal.definition_frame,
                index,
            );
            frames[frame].signals.push(signal.clone());
        }
    }
    for name in signal_defs.keys() {
        ensure!(
            input
                .signal_order
                .iter()
                .any(|entry| entry.0 == format!("{prefix}_{name}")),
            "signal {prefix}_{name} is not used by a message"
        );
    }
    Ok(())
}

fn upsert_signal(
    entries: &mut Vec<(String, usize, usize)>,
    name: &str,
    frame: usize,
    index: usize,
) {
    if let Some(entry) = entries.iter_mut().find(|entry| entry.0 == name) {
        *entry = (name.to_owned(), frame, index);
    } else {
        entries.push((name.to_owned(), frame, index));
    }
}

fn clone_frame(frames: &mut Vec<Frame>, source: FrameId) -> FrameId {
    fn clone_with_refs(
        frames: &mut Vec<Frame>,
        source: FrameId,
        copies: &mut BTreeMap<FrameId, FrameId>,
    ) -> FrameId {
        if let Some(&copy) = copies.get(&source) {
            return copy;
        }
        let mut frame = frames[source].clone();
        let copy = frames.len();
        copies.insert(source, copy);
        frame.key = copy;
        frames.push(frame);
        let definitions: Vec<_> = frames[copy]
            .signals
            .iter()
            .map(|signal| signal.definition_frame)
            .collect();
        for (index, definition) in definitions.into_iter().enumerate() {
            let target = clone_with_refs(frames, definition, copies);
            frames[copy].signals[index].definition_frame = target;
        }
        copy
    }
    clone_with_refs(frames, source, &mut BTreeMap::new())
}

fn routes(nodes: &mut [NodeInput], buses: &mut [Bus], frames: &mut Vec<Frame>) -> Result<()> {
    let mut bridged = Vec::new();
    for (index, input) in nodes.iter_mut().enumerate() {
        let node = &mut input.node;
        let mut seen = BTreeSet::new();
        for route in input.rx.forwarding.as_deref().unwrap_or_default() {
            ensure!(
                node.buses.contains(&route.dest_bus),
                "{} cannot forward to {}",
                node.alias,
                route.dest_bus
            );
            let destination = buses
                .iter()
                .position(|bus| bus.name == route.dest_bus)
                .context("undefined forwarding destination")?;
            let names = route.bridged_messages.as_deref().unwrap_or_default();
            let injected = route.injected_messages.as_deref().unwrap_or_default();
            if route.policy == ForwardPolicy::Injected {
                ensure!(
                    route.source_bus.is_none() && names.is_empty() && !injected.is_empty(),
                    "invalid injected route for {}",
                    node.alias
                );
                for name in injected {
                    let source = bus_frame(&buses[destination], frames, name)?;
                    if node
                        .transmitted_frames
                        .iter()
                        .any(|&id| frames[id].name == *name)
                    {
                        continue;
                    }
                    let id = clone_frame(frames, source);
                    let frame = &mut frames[id];
                    frame.injected = true;
                    frame.sender = node.key.clone();
                    frame.source_buses = vec![route.dest_bus.clone()];
                    node.transmitted_frames.push(id);
                }
                continue;
            }
            let source = route
                .source_bus
                .as_ref()
                .context("forwarding source required")?;
            ensure!(
                source != &route.dest_bus && node.buses.contains(source),
                "invalid forwarding source for {}",
                node.alias
            );
            let source_index = buses
                .iter()
                .position(|bus| &bus.name == source)
                .context("undefined forwarding source")?;
            ensure!(
                seen.insert((source, &route.dest_bus)),
                "duplicate forwarding route for {}",
                node.alias
            );
            ensure!(
                (route.policy == ForwardPolicy::All) == names.is_empty(),
                "invalid bridged message list"
            );
            let ids = names
                .iter()
                .map(|name| {
                    let id = bus_frame(&buses[source_index], frames, name)?;
                    Ok(frames[id].arbitration_id)
                })
                .collect::<Result<BTreeSet<_>>>()?;
            node.forward_routes.push(Route {
                source: source.clone(),
                destination: route.dest_bus.clone(),
                policy: if route.policy == ForwardPolicy::All {
                    "all"
                } else {
                    "bridged"
                }
                .into(),
                bridged_ids: ids.into_iter().collect(),
            });
            bridged.push((
                index,
                source_index,
                destination,
                route.policy,
                names.to_vec(),
            ));
        }
    }

    for (node, source, destination, policy, names) in bridged {
        let sources = if policy == ForwardPolicy::All {
            buses[source]
                .frames
                .iter()
                .copied()
                .filter(|&id| frames[id].source_buses.contains(&buses[source].name))
                .collect()
        } else {
            names
                .iter()
                .map(|name| bus_frame(&buses[source], frames, name))
                .collect::<Result<Vec<_>>>()?
        };
        for source_id in sources {
            let node = &mut nodes[node];
            node.bridge_sources
                .insert((buses[source].name.clone(), source_id));
            if node
                .node
                .transmitted_frames
                .iter()
                .any(|&id| frames[id].name == frames[source_id].name)
            {
                continue;
            }
            let id = clone_frame(frames, source_id);
            let frame = &mut frames[id];
            frame.forwarded = true;
            frame.source_buses = vec![buses[destination].name.clone()];
            frame.origin_bus = Some(buses[source].name.clone());
            node.node.transmitted_frames.push(id);
            let bus = &mut buses[destination];
            let frame = &frames[id];
            if !bus
                .frames
                .iter()
                .any(|&existing| frames[existing].name == frame.name)
            {
                bus.frames.push(id);
                for signal in &frame.signals {
                    put_binding(&mut bus.signals, &signal.name, signal.definition_frame);
                }
            }
        }
    }
    Ok(())
}

fn bus_frame(bus: &Bus, frames: &[Frame], name: &str) -> Result<FrameId> {
    bus.frames
        .iter()
        .copied()
        .find(|&id| frames[id].name == name)
        .with_context(|| format!("message '{name}' is absent on bus '{}'", bus.name))
}

fn put_binding(bindings: &mut Vec<SignalBinding>, name: &str, frame: FrameId) {
    if let Some(binding) = bindings.iter_mut().find(|binding| binding.name == name) {
        binding.frame = frame;
    } else {
        bindings.push(SignalBinding {
            name: name.to_owned(),
            frame,
        });
    }
}

type SignalReceivers = BTreeMap<(FrameId, String), Vec<String>>;

#[derive(Default)]
struct Receives {
    frames: Vec<FrameId>,
    selected: BTreeMap<(usize, FrameId), BTreeSet<String>>,
    signals: Vec<(String, FrameId)>,
}

impl Receives {
    fn add(
        &mut self,
        bus: usize,
        frame: &Frame,
        signal_names: impl IntoIterator<Item = String>,
        receiver: &str,
        receivers: &mut SignalReceivers,
    ) {
        if !self.frames.contains(&frame.key) {
            self.frames.push(frame.key);
        }
        let selected = self.selected.entry((bus, frame.key)).or_default();
        for name in signal_names.into_iter().chain(
            frame
                .signals
                .iter()
                .filter(|signal| signal.role != Role::None)
                .map(|signal| signal.name.clone()),
        ) {
            if !selected.insert(name.clone()) {
                continue;
            }
            if let Some(signal) = frame.signals.iter().find(|signal| signal.name == name) {
                if !self.signals.iter().any(|(existing, _)| existing == &name) {
                    self.signals.push((name.clone(), signal.definition_frame));
                }
                let signal_receivers = receivers
                    .entry((signal.definition_frame, name))
                    .or_default();
                if !signal_receivers.iter().any(|item| item == receiver) {
                    signal_receivers.push(receiver.to_owned());
                }
            }
        }
    }
}

fn eligible(def: &SubscriptionDef, current: &Bus, node: &Node, buses: &[Bus]) -> Result<bool> {
    if let Some(sources) = &def.source_buses {
        for bus in buses.iter().filter(|b| sources.contains(&b.name)) {
            if bus.name == current.name {
                return Ok(true);
            }
        }
        Ok(false)
    } else {
        Ok(node.buses.contains(&current.name))
    }
}

fn subscription_defs(
    def: Option<&Mapping>,
    buses: &[Bus],
) -> Result<Vec<(String, SubscriptionDef)>> {
    def.into_iter()
        .flatten()
        .map(|(name, value)| {
            let def: SubscriptionDef = if value.is_null() {
                SubscriptionDef::default()
            } else {
                serde_yaml::from_value(value.clone())?
            };
            if let Some(sources) = &def.source_buses {
                match sources {
                    List::One(source) => ensure!(
                        buses.iter().any(|bus| &bus.name == source),
                        "undefined source bus {source}"
                    ),
                    List::Many(sources) => {
                        for source in sources {
                            ensure!(
                                buses.iter().any(|bus| &bus.name == source),
                                "undefined source bus {source}"
                            );
                        }
                    }
                }
            }
            Ok((key(name)?.to_owned(), def))
        })
        .collect()
}

fn receive(nodes: &mut [NodeInput], buses: &[Bus], frames: &mut [Frame]) -> Result<()> {
    let mut receivers = SignalReceivers::new();
    let mut subscriptions: Vec<_> = (0..nodes.len()).map(|_| Receives::default()).collect();
    let node_indices: BTreeMap<_, _> = nodes
        .iter()
        .enumerate()
        .map(|(i, input)| (input.node.key.as_str(), i))
        .collect();
    for (bus_index, bus) in buses.iter().enumerate() {
        for key in &bus.nodes {
            let index = node_indices[key.as_str()];
            let input = &nodes[index];
            if let Some(all) = &input.rx.receive_all_messages_on_buses {
                for bus in all.iter() {
                    ensure!(
                        buses.iter().any(|entry| &entry.name == bus),
                        "unknown receive-all bus {bus}"
                    );
                }
            }
            let node = &input.node;
            let state = &mut subscriptions[index];

            for (name, def) in subscription_defs(input.rx.signals.as_ref(), buses)? {
                if !eligible(&def, bus, node, buses)? {
                    continue;
                }
                let binding = bus
                    .signals
                    .iter()
                    .find(|binding| binding.name == name)
                    .with_context(|| {
                        format!(
                            "{} references unknown signal {} on {}",
                            node.alias, name, bus.name
                        )
                    })?;
                state.add(
                    bus_index,
                    &frames[binding.frame],
                    [name],
                    key,
                    &mut receivers,
                );
            }
            for (name, def) in subscription_defs(input.rx.messages.as_ref(), buses)? {
                if !eligible(&def, bus, node, buses)? {
                    continue;
                }
                let frame = &frames[bus_frame(bus, frames, &name)?];
                ensure!(
                    node.buses.contains(&bus.name) && frame.source_buses.contains(&bus.name),
                    "{name} is not present for {} on {}",
                    node.alias,
                    bus.name
                );
                if let Some(offsets) = def.node {
                    if !offsets.contains(&node.duplicate_index.unwrap_or(0)) {
                        continue;
                    }
                }
                let fields = frame
                    .signals
                    .iter()
                    .filter(|_| !def.unrecorded && !frame.fault_message)
                    .map(|signal| signal.name.clone());
                state.add(bus_index, frame, fields, key, &mut receivers);
            }
            if input
                .rx
                .receive_all_messages_on_buses
                .as_ref()
                .is_some_and(|all| all.contains(&bus.name))
            {
                for &id in &bus.frames {
                    let frame = &frames[id];
                    if frame.source_buses.contains(&bus.name) {
                        state.add(
                            bus_index,
                            frame,
                            frame.signals.iter().map(|signal| signal.name.clone()),
                            key,
                            &mut receivers,
                        );
                    }
                }
            }
        }
    }

    for frame in frames.iter_mut() {
        for signal in &mut frame.signals {
            if let Some(receivers) = receivers.get(&(signal.definition_frame, signal.name.clone()))
            {
                signal.receivers.clone_from(receivers);
            }
        }
    }
    let duplicates: BTreeMap<_, _> = nodes
        .iter()
        .map(|input| (input.node.key.clone(), input.node.duplicate_index))
        .collect();
    for (input, state) in nodes.iter_mut().zip(subscriptions) {
        for bus in &input.node.buses {
            let bus_index = buses.iter().position(|b| b.name == *bus).unwrap();
            let messages: Vec<_> = state
                .frames
                .iter()
                .filter_map(|&id| {
                    let selected = state.selected.get(&(bus_index, id))?;
                    let frame = &frames[id];
                    let bridged = input.bridge_sources.contains(&(bus.clone(), id));
                    Some(FrameSubscription {
                        frame: id,
                        fields: frame
                            .signals
                            .iter()
                            .filter(|signal| selected.contains(&signal.name))
                            .map(|signal| signal.name.clone())
                            .collect(),
                        retain_raw: frame.fault_message || bridged,
                        bridged,
                    })
                })
                .collect();
            let signals = state
                .signals
                .iter()
                .filter_map(|(name, frame)| {
                    if duplicates
                        .get(&frames[*frame].sender)
                        .copied()
                        .flatten()
                        .is_some_and(|index| index > 0)
                    {
                        return None;
                    }
                    let sources: Vec<_> = messages
                        .iter()
                        .filter(|message| message.fields.contains(name))
                        .map(|message| message.frame)
                        .collect();
                    let first = *sources.first()?;
                    let definition = if sources.contains(frame) {
                        *frame
                    } else {
                        frames[first]
                            .signals
                            .iter()
                            .find(|signal| &signal.name == name)?
                            .definition_frame
                    };
                    Some(SignalSubscription {
                        name: name.clone(),
                        definition_frame: definition,
                        source_frames: sources,
                    })
                })
                .collect();
            input.node.subscriptions.push(Subscription {
                bus: bus.clone(),
                frames: messages,
                signals,
            });
        }
        input.node.received_frames = state.frames;
    }
    Ok(())
}

fn checksums(nodes: &[NodeInput], frames: &mut [Frame]) -> Result<()> {
    let mut seeds = BTreeMap::new();
    for input in nodes {
        let node = &input.node;
        if node.duplicate_index.is_some_and(|index| index != 0) {
            continue;
        }
        for &id in &node.transmitted_frames {
            let frame = &frames[id];
            if !frame.forwarded && !frame.injected {
                seeds.insert(
                    (
                        node.name.clone(),
                        frame.name.split_once('_').unwrap().1.to_owned(),
                    ),
                    i64::from(frame_crc(frame)),
                );
            }
        }
    }
    let mut seeds_by_id = BTreeMap::new();
    for input in nodes {
        for &id in &input.node.transmitted_frames {
            let frame = &mut frames[id];
            if !frame.forwarded && !frame.injected {
                frame.wire_crc = seeds[&(
                    input.node.name.clone(),
                    frame.name.split_once('_').unwrap().1.to_owned(),
                )];
                seeds_by_id.insert(frame.arbitration_id, frame.wire_crc);
            }
        }
    }
    for frame in frames {
        if frame.forwarded || frame.injected {
            frame.wire_crc = *seeds_by_id
                .get(&frame.arbitration_id)
                .context("copied frame has no wire checksum seed")?;
        }
        if let Some(signal) = frame.validator(Role::Checksum) {
            let wire = &signal.wire;
            frame.checksum = Some(Checksum {
                field: wire.clone(),
                seed: frame.wire_crc,
                payload_mask: yamcan_frame::raw_mask(8 * frame.payload_length)
                    & !(wire.raw_mask() << wire.start_bit),
                payload_length: frame.payload_length,
            });
        }
    }
    Ok(())
}

pub(crate) fn build(directory: &Path) -> Result<Network> {
    let mut buses = buses(directory)?;
    let mut nodes = nodes(directory, &buses)?;
    let discrete_values = enum_tables(directory)?;
    let signal_templates = definitions(&directory.join("data/templates/signals.yaml"), "signals")?;
    let message_templates =
        definitions(&directory.join("data/templates/messages.yaml"), "messages")?;
    for (name, template) in &signal_templates {
        let _: SignalDefinition = serde_yaml::from_value(template.clone())
            .with_context(|| format!("invalid signal template {name:?}"))?;
    }
    for (name, template) in &message_templates {
        let template = mapping(template.clone())?;
        ensure!(
            template.contains_key("signals")
                && !template.contains_key("id")
                && !template.contains_key("sourceBuses"),
            "message template {name:?} must define signals and leave the ID and source buses to the message"
        );
        let _: MessageDef = serde_yaml::from_value(Value::Mapping(template))
            .with_context(|| format!("invalid message template {name:?}"))?;
    }
    let mut frames = Vec::new();
    let mut ids = BTreeSet::new();
    for input in &mut nodes {
        resolve_signals(
            input,
            &mut frames,
            &signal_templates,
            &message_templates,
            &discrete_values,
            &mut ids,
        )
        .with_context(|| format!("resolving node {}", input.node.key))?;
        for &frame in &input.node.transmitted_frames {
            for bus in &frames[frame].source_buses {
                ensure!(
                    input.node.buses.contains(bus),
                    "{} transmits on disconnected bus {bus}",
                    frames[frame].name
                );
            }
        }
        for bus in buses
            .iter_mut()
            .filter(|bus| input.node.buses.contains(&bus.name))
        {
            bus.nodes.push(input.node.key.clone());
            bus.frames.extend(&input.node.transmitted_frames);
            for (name, frame, _) in &input.signal_order {
                put_binding(&mut bus.signals, name, *frame);
            }
        }
    }
    routes(&mut nodes, &mut buses, &mut frames)?;
    receive(&mut nodes, &buses, &mut frames)?;
    checksums(&nodes, &mut frames)?;
    let mut network = Network {
        version: 1,
        buses,
        nodes: nodes.into_iter().map(|input| input.node).collect(),
        frames,
        discrete_values,
    };
    network.number_frames();
    Ok(network)
}
