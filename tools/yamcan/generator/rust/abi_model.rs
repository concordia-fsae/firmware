//! Stable codec ABI and descriptor views of the resolved CAN network.

use std::collections::BTreeSet;

use anyhow::{Context, Result};
use yamcan_frame::{BusInterfaceType, SignalKind};

use crate::codegen::Codegen;
use crate::network_model::{
    Bus, Frame, FrameSubscription, Network, Role, Signal, Subscription, ValueType,
};
use crate::wire::unit_names;

pub(crate) fn suffix(name: &str) -> &str {
    name.split_once('_')
        .expect("resolved name must include a node prefix")
        .1
}

/// Target-independent bindings derived from the network for one node.
pub(crate) struct BindingAbi {
    node_index: usize,
    buses: Vec<BusAbi>,
}

impl BindingAbi {
    pub(crate) fn new(network: &Network, key: &str) -> Result<Self> {
        let node_index = network
            .nodes
            .iter()
            .position(|node| node.key == key)
            .with_context(|| format!("unknown node {key}"))?;
        let node = &network.nodes[node_index];
        let buses = node
            .buses
            .iter()
            .map(|name| BusAbi {
                definition: network
                    .buses
                    .iter()
                    .position(|bus| &bus.name == name)
                    .expect("resolved node must have a defined bus"),
                subscription: node
                    .subscriptions
                    .iter()
                    .position(|entry| &entry.bus == name)
                    .expect("resolved node must have a subscription for its connected bus"),
            })
            .collect();
        Ok(Self { node_index, buses })
    }

    pub(crate) fn node_index(&self) -> usize {
        self.node_index
    }

    pub(crate) fn buses(&self) -> impl Iterator<Item = BusAbi> {
        self.buses.iter().copied()
    }
}

#[derive(Clone, Copy)]
pub(crate) struct BusAbi {
    definition: usize,
    subscription: usize,
}

impl BusAbi {
    fn definition(self, context: &Codegen) -> &Bus {
        &context.network().buses[self.definition]
    }

    fn subscription(self, context: &Codegen) -> &Subscription {
        &context.node().subscriptions[self.subscription]
    }

    pub(crate) fn name(self, context: &Codegen) -> &str {
        &self.definition(context).name
    }

    pub(crate) fn interface_type(self, context: &Codegen) -> BusInterfaceType {
        if self.definition(context).interface == "virtual" {
            BusInterfaceType::Virtual
        } else {
            BusInterfaceType::Physical
        }
    }

    pub(crate) fn baudrate(self, context: &Codegen) -> Option<u32> {
        self.definition(context).baudrate
    }

    pub(crate) fn stored_signals(
        self,
        context: &Codegen,
    ) -> impl Iterator<Item = (&Frame, &Signal)> {
        self.subscription(context)
            .signals
            .iter()
            .map(move |subscription| {
                let frame = context.frame(subscription.definition_frame);
                (frame, frame.field(&subscription.name))
            })
    }

    pub(crate) fn store_getter(
        self,
        context: &Codegen,
        frame: &Frame,
        signal: &Signal,
    ) -> StoreGetterAbi {
        let member = context.rx_name(frame, &signal.name);
        StoreGetterAbi {
            symbol: format!(
                "CANRX_{}_get_{member}",
                self.name(context).to_ascii_uppercase()
            ),
            member,
            scalar: AbiScalar::for_signal(signal),
            node_index: context.sender(frame).duplicate_index,
        }
    }

    pub(crate) fn transmitted(self, context: &Codegen) -> impl Iterator<Item = &Frame> {
        context
            .transmitted()
            .filter(move |frame| frame.transmits_on(self.name(context)))
    }

    pub(crate) fn received(self, context: &Codegen) -> &[FrameSubscription] {
        &self.subscription(context).frames
    }

    pub(crate) fn catalog_received(
        self,
        context: &Codegen,
    ) -> impl Iterator<Item = (&FrameSubscription, String)> {
        let mut names = BTreeSet::new();
        self.received(context)
            .iter()
            .filter_map(move |subscription| {
                let frame = context.frame(subscription.frame);
                let name = context.display_name(frame, &frame.name);
                names
                    .insert(name.to_ascii_uppercase())
                    .then_some((subscription, name))
            })
    }

    pub(crate) fn catalog_transmitted(self, context: &Codegen) -> impl Iterator<Item = &Frame> {
        let mut names = BTreeSet::new();
        self.transmitted(context)
            .filter(move |frame| names.insert(frame.name.to_ascii_uppercase()))
    }

    pub(crate) fn encoder(self, context: &Codegen, frame: &Frame) -> FrameAbi {
        FrameAbi::new(
            format!(
                "CANTX_{}_encode_{}",
                self.name(context).to_ascii_uppercase(),
                context.tx_name(frame)
            ),
            frame
                .value_fields()
                .map(|signal| self.field(context, frame, signal)),
            frame.validator(Role::Counter).is_some(),
        )
    }

    pub(crate) fn decoder(self, context: &Codegen, received: &FrameSubscription) -> FrameAbi {
        let frame = context.frame(received.frame);
        FrameAbi::new(
            format!(
                "CANRX_{}_decodeFrame_{}",
                self.name(context).to_ascii_uppercase(),
                frame.name
            ),
            received
                .signals(frame)
                .map(|signal| self.field(context, frame, signal)),
            false,
        )
    }

    fn field(self, context: &Codegen, frame: &Frame, signal: &Signal) -> AbiField {
        AbiField {
            signal_index: frame.field_index(&signal.name),
            member: context.rx_name(frame, &signal.name),
            scalar: AbiScalar::for_signal(signal),
        }
    }
}

/// Signature identity for a generated C RX store accessor.
pub(crate) struct StoreGetterAbi {
    symbol: String,
    member: String,
    scalar: AbiScalar,
    node_index: Option<u32>,
}

impl StoreGetterAbi {
    pub(crate) fn symbol(&self) -> &str {
        &self.symbol
    }

    pub(crate) fn member(&self) -> &str {
        &self.member
    }

    pub(crate) fn scalar(&self) -> AbiScalar {
        self.scalar
    }

    pub(crate) fn has_node_id(&self) -> bool {
        self.node_index.is_some()
    }

    pub(crate) fn node_index(&self) -> Option<u32> {
        self.node_index
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum AbiScalar {
    Value(ValueType),
    EnumI32,
}

impl AbiScalar {
    fn for_signal(signal: &Signal) -> Self {
        if signal.discrete_values.is_some() {
            Self::EnumI32
        } else {
            Self::Value(signal.value_type)
        }
    }
}

pub(crate) struct AbiField {
    signal_index: usize,
    member: String,
    scalar: AbiScalar,
}

impl AbiField {
    pub(crate) fn signal<'a>(&self, frame: &'a Frame) -> &'a Signal {
        &frame.signals[self.signal_index]
    }

    pub(crate) fn member(&self) -> &str {
        &self.member
    }

    pub(crate) fn scalar(&self) -> AbiScalar {
        self.scalar
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum AbiLayout {
    Empty,
    Struct,
    Scalars,
}

/// Codec symbol, ordered fields, and argument layout at the native boundary.
pub(crate) struct FrameAbi {
    native_symbol: String,
    fields: Vec<AbiField>,
    layout: AbiLayout,
    counter: bool,
}

impl FrameAbi {
    fn new(symbol: String, fields: impl Iterator<Item = AbiField>, counter: bool) -> Self {
        let fields: Vec<_> = fields.collect();
        let layout = if fields.is_empty() {
            AbiLayout::Empty
        } else if fields
            .iter()
            .any(|field| matches!(field.scalar, AbiScalar::EnumI32))
        {
            AbiLayout::Scalars
        } else {
            AbiLayout::Struct
        };
        Self {
            native_symbol: symbol,
            fields,
            layout,
            counter,
        }
    }

    pub(crate) fn native_symbol(&self) -> &str {
        &self.native_symbol
    }

    pub(crate) fn ffi_symbol(&self) -> String {
        self.adapter_symbol()
            .unwrap_or_else(|| self.native_symbol.clone())
    }

    pub(crate) fn adapter_symbol(&self) -> Option<String> {
        (self.layout == AbiLayout::Scalars).then(|| format!("{}_rust", self.native_symbol))
    }

    pub(crate) fn fields(&self) -> &[AbiField] {
        &self.fields
    }

    pub(crate) fn layout(&self) -> AbiLayout {
        self.layout
    }

    pub(crate) fn has_counter(&self) -> bool {
        self.counter
    }
}

/// Signal descriptors shared by the language bindings.
#[derive(Clone)]
pub(crate) struct SignalMetadata {
    pub(crate) name: String,
    pub(crate) unit: String,
    pub(crate) enum_name: Option<String>,
    pub(crate) kind: SignalKind,
}

impl SignalMetadata {
    pub(crate) fn new(signal: &Signal, name: String) -> Self {
        let kind = match AbiScalar::for_signal(signal) {
            AbiScalar::EnumI32 => SignalKind::Enum,
            AbiScalar::Value(ValueType::Boolean) => SignalKind::Boolean,
            AbiScalar::Value(_) => SignalKind::Numeric,
        };
        Self {
            name,
            unit: unit_names(&signal.unit)
                .expect("resolved signal must have a known unit")
                .into(),
            enum_name: signal.discrete_values.clone(),
            kind,
        }
    }
}
