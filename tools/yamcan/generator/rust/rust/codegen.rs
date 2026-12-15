//! Select the Rust bindings and prepare their ABI and fault metadata.

use std::collections::BTreeSet;

use crate::abi_model::{AbiLayout, AbiScalar, BusAbi, StoreGetterAbi};
use crate::codegen::{Codegen, GenCodegen};
use crate::network_model::{Frame, FrameSubscription};

pub(crate) struct RustCodegen {
    pub(crate) encoders: Vec<Encoder>,
    pub(crate) decoders: Vec<Decoder>,
    pub(crate) store_getters: Vec<StoreGetterAbi>,
    pub(crate) sent_faults: Vec<(String, i64)>,
    pub(crate) received_faults: Vec<(String, i64)>,
    pub(crate) fault_count: i64,
}

impl RustCodegen {
    pub(crate) fn new() -> Self {
        Self {
            encoders: Vec::new(),
            decoders: Vec::new(),
            store_getters: Vec::new(),
            sent_faults: Vec::new(),
            received_faults: Vec::new(),
            fault_count: 0,
        }
    }
}

impl GenCodegen<Codegen> for RustCodegen {
    fn build(mut self, context: &Codegen) -> Self {
        self.encoders = encoder_frames(context)
            .map(|(bus, frame)| Encoder::new(context, bus, frame))
            .collect();
        self.decoders = received_frames(context)
            .map(|(bus, received, _)| Decoder::new(context, bus, received))
            .collect();
        self.store_getters = store_getters(context);
        self.sent_faults = context.sent_faults().collect();
        self.fault_count = self
            .sent_faults
            .iter()
            .map(|(_, index)| index + 1)
            .max()
            .unwrap_or(0);
        self.received_faults = context
            .received_faults()
            .into_iter()
            .flat_map(|(_, faults)| faults)
            .map(|(name, index)| (name.to_owned(), index))
            .collect();
        self
    }
}

pub(crate) struct Encoder {
    pub(super) bus: String,
    pub(super) message: String,
    pub(super) counter: bool,
    pub(super) symbol: String,
    pub(super) layout: AbiLayout,
    pub(super) fields: Vec<(String, AbiScalar)>,
}

impl Encoder {
    fn new(context: &Codegen, bus: BusAbi, frame: &Frame) -> Self {
        let abi = bus.encoder(context, frame);
        Self {
            bus: bus.name(context).into(),
            message: frame.name.clone(),
            counter: abi.has_counter(),
            symbol: abi.ffi_symbol(),
            layout: abi.layout(),
            fields: abi
                .fields()
                .iter()
                .map(|field| (field.member().to_owned(), field.scalar()))
                .collect(),
        }
    }
}

pub(crate) struct Decoder {
    pub(super) symbol: String,
    pub(super) fields: Vec<AbiScalar>,
    pub(super) layout: AbiLayout,
}

impl Decoder {
    fn new(context: &Codegen, bus: BusAbi, received: &FrameSubscription) -> Self {
        let abi = bus.decoder(context, received);
        Self {
            symbol: abi.ffi_symbol(),
            fields: abi.fields().iter().map(|field| field.scalar()).collect(),
            layout: abi.layout(),
        }
    }
}

fn store_getters(context: &Codegen) -> Vec<StoreGetterAbi> {
    let mut seen = BTreeSet::new();
    let mut getters = Vec::new();
    for (bus, received, _) in received_frames(context) {
        let frame = context.frame(received.frame);
        for signal in received.signals(frame) {
            let getter = bus.store_getter(context, frame, signal);
            if seen.insert((
                getter.symbol().to_owned(),
                getter.has_node_id(),
                getter.scalar(),
            )) {
                getters.push(getter);
            }
        }
    }
    getters
}

pub(crate) fn catalog_codecs(
    context: &Codegen,
    bus: BusAbi,
) -> impl Iterator<Item = (&Frame, String)> {
    let mut names = BTreeSet::new();
    bus.catalog_received(context)
        .map(move |(received, name)| (context.frame(received.frame), name))
        .chain(
            bus.catalog_transmitted(context)
                .map(|frame| (frame, frame.name.clone())),
        )
        .filter(move |(_, name)| names.insert(name.to_ascii_uppercase()))
}

pub(crate) fn encoder_frames(context: &Codegen) -> impl Iterator<Item = (BusAbi, &Frame)> {
    context.buses().flat_map(move |bus| {
        bus.catalog_transmitted(context)
            .filter(|frame| !frame.forwarded)
            .map(move |frame| (bus, frame))
    })
}

pub(crate) fn received_frames(
    context: &Codegen,
) -> impl Iterator<Item = (BusAbi, &FrameSubscription, String)> {
    context.buses().flat_map(move |bus| {
        bus.catalog_received(context)
            .map(move |(received, name)| (bus, received, name))
    })
}
