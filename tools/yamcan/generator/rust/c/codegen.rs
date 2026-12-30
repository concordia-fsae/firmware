//! Build the C artifacts from the shared context and firmware-specific plans.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Number;

use crate::abi_model::{AbiScalar, BusAbi, FrameAbi, StoreGetterAbi, suffix};
use crate::codegen::{Codegen, GenCodegen};
use crate::network_model::{
    Checksum, Frame, FrameId, FrameSubscription, Role, Signal, ValueType, Wire,
};
use crate::wire::unit_names;

pub(crate) struct CCodegen {
    pub(crate) schedule: TxSchedule,
    pub(crate) codecs: CDecodeContext,
    pub(crate) store: CStoreContext,
}

impl CCodegen {
    pub(crate) fn new() -> Self {
        Self {
            schedule: TxSchedule::default(),
            codecs: CDecodeContext::default(),
            store: CStoreContext::default(),
        }
    }

    pub(crate) fn encoders<'a>(
        &'a self,
        context: &'a Codegen,
    ) -> impl Iterator<Item = (FrameAbi, &'a Frame, &'a TxMessage)> {
        context
            .buses()
            .zip(&self.schedule.tx_buses)
            .flat_map(move |(bus, plan)| {
                bus.transmitted(context)
                    .zip(&plan.messages)
                    .filter(|(frame, _)| !frame.forwarded)
                    .map(move |(frame, payload)| (bus.encoder(context, frame), frame, payload))
            })
    }
}

impl GenCodegen<Codegen> for CCodegen {
    fn build(mut self, context: &Codegen) -> Self {
        self.schedule = TransmitPlan::new(context).build(context);
        self.codecs = CDecodeContext::from_node(context);
        self.store = CStoreContext::from_node(context);
        self
    }
}

#[derive(Default)]
pub(crate) struct CDecodeContext {
    pub(crate) rx_codec_buses: Vec<CDecodeBus>,
    pub(crate) payload_decoders: CDecodeSupport,
}

impl CDecodeContext {
    fn from_node(context: &Codegen) -> CDecodeContext {
        let mut buses = Vec::new();
        let mut decoders = Decoders::default();
        for bus in context.buses() {
            let upper = bus.name(context).to_ascii_uppercase();
            let mut layout_shapes = BTreeMap::new();
            let mut layouts = Vec::new();
            let mut messages = Vec::new();
            for received in bus.received(context) {
                let frame = context.frame(received.frame);
                let binding = bus.decoder(context, received);
                let name = context.rx_name(frame, &frame.name);
                let members = binding
                    .fields()
                    .iter()
                    .map(|field| {
                        (
                            CValueType::from(field.signal(frame)),
                            field.member().to_owned(),
                        )
                    })
                    .collect::<Vec<_>>();
                let shape = (name.clone(), members);
                let (unpack_name, unpacker) = if binding.fields().is_empty() {
                    ("None".to_owned(), false)
                } else if let Some(previous) = layout_shapes.get(&shape) {
                    (String::clone(previous), false)
                } else {
                    let unpack = if layouts.iter().any(|(existing, _)| existing == &name) {
                        &frame.name
                    } else {
                        &name
                    };
                    layout_shapes.insert(shape.clone(), unpack.clone());
                    layouts.push((unpack.clone(), shape.1));
                    (unpack.clone(), true)
                };
                let values_name = (!binding.fields().is_empty()).then(|| unpack_name.clone());
                let assignments = binding
                    .fields()
                    .iter()
                    .map(|binding| {
                        let field = binding.signal(frame);
                        let decoder =
                            CDecoderSymbol::for_message(&upper, unpack_name.as_str(), field);
                        if unpacker {
                            decoders.add(decoder.clone(), field, CValueType::from(field), true);
                        }
                        CDecodedField {
                            member: binding.member().to_owned(),
                            decoder,
                            start_bit: field.wire.start_bit,
                            checksum: field.role == Role::Checksum,
                            scalar: binding.scalar(),
                        }
                    })
                    .collect();
                let checksum = frame.validator(Role::Checksum).map(|field| CFrameChecksum {
                    decoder: CDecoderSymbol::for_message(&upper, unpack_name.as_str(), field),
                    start_bit: field.wire.start_bit,
                    expected: CChecksum::new(&upper, frame)
                        .expect("checksum role requires a checksum descriptor"),
                });
                messages.push(CDecodeFrame {
                    name: frame.name.clone(),
                    extended: frame.arbitration_id > 0x7ff,
                    shim: binding.adapter_symbol(),
                    decode: binding.native_symbol().to_owned(),
                    values_name,
                    unpacker,
                    assignments,
                    length: frame.payload_length.into(),
                    checksum,
                });
            }
            buses.push(CDecodeBus {
                upper,
                messages,
                layouts,
            });
        }
        CDecodeContext {
            rx_codec_buses: buses,
            payload_decoders: decoders.finish(),
        }
    }
}

#[derive(Default)]
pub(crate) struct CStoreContext {
    pub(crate) rx_store_buses: Vec<CStoreBus>,
    pub(crate) payload_decoders: CDecodeSupport,
    pub(crate) has_received: bool,
    pub(crate) has_snapshot: bool,
}

impl CStoreContext {
    fn from_node(context: &Codegen) -> CStoreContext {
        let mut decoders = Decoders::default();
        let buses: Vec<_> = context
            .buses()
            .map(|bus| Receive::new(context, bus).build(context, bus, &mut decoders))
            .collect();
        CStoreContext {
            payload_decoders: decoders.finish(),
            has_received: buses.iter().any(|bus| !bus.stored.is_empty()),
            has_snapshot: buses
                .iter()
                .flat_map(|bus| &bus.stored)
                .any(|entry| !entry.unused_payload),
            rx_store_buses: buses,
        }
    }
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum CValueType {
    Scalar(ValueType),
    Discrete(String),
}

impl From<&Signal> for CValueType {
    fn from(signal: &Signal) -> Self {
        match &signal.discrete_values {
            Some(name) => Self::Discrete(name.clone()),
            None => Self::Scalar(signal.value_type),
        }
    }
}

pub(crate) struct CDecodeBus {
    pub(crate) upper: String,
    pub(crate) messages: Vec<CDecodeFrame>,
    pub(super) layouts: Vec<(String, Vec<(CValueType, String)>)>,
}

pub(crate) struct CDecodeFrame {
    pub(crate) name: String,
    pub(crate) extended: bool,
    pub(crate) decode: String,
    pub(crate) shim: Option<String>,
    pub(crate) values_name: Option<String>,
    pub(crate) unpacker: bool,
    pub(crate) assignments: Vec<CDecodedField>,
    pub(crate) length: i64,
    pub(crate) checksum: Option<CFrameChecksum>,
}

pub(crate) struct CDecodeMacro {
    pub(crate) name: CDecoderSymbol,
    pub(crate) checksum: bool,
    pub(crate) wire: Wire,
    pub(super) c_type: CValueType,
    pub(crate) value_type: ValueType,
}

#[derive(Clone)]
pub(crate) struct CDecoderSymbol {
    pub(crate) bus: String,
    pub(crate) message: Option<String>,
    pub(crate) signal: String,
}

impl CDecoderSymbol {
    fn new(bus: &str, signal: impl Into<String>) -> Self {
        Self {
            bus: bus.into(),
            message: None,
            signal: signal.into(),
        }
    }

    fn for_message(bus: &str, message: impl Into<String>, signal: &Signal) -> Self {
        Self {
            bus: bus.into(),
            message: Some(message.into()),
            signal: suffix(&signal.name).into(),
        }
    }
}

pub(crate) struct CDecodedField {
    pub(crate) member: String,
    pub(crate) decoder: CDecoderSymbol,
    pub(crate) start_bit: u8,
    pub(crate) checksum: bool,
    pub(crate) scalar: AbiScalar,
}

pub(crate) struct CFrameChecksum {
    pub(crate) decoder: CDecoderSymbol,
    pub(crate) start_bit: u8,
    pub(crate) expected: CChecksum,
}

pub(crate) struct CChecksum {
    pub(crate) bus: String,
    pub(crate) frame: String,
    pub(crate) descriptor: Checksum,
}

impl CChecksum {
    fn new(upper: &str, frame: &Frame) -> Option<Self> {
        frame.checksum.clone().map(|descriptor| Self {
            bus: upper.into(),
            frame: frame.name.clone(),
            descriptor,
        })
    }
}

#[derive(Default)]
pub(crate) struct CDecodeSupport {
    pub(crate) macros: Vec<CDecodeMacro>,
    pub(crate) read_le: bool,
    pub(crate) read_le_lazy: bool,
    pub(crate) read_be: bool,
    pub(crate) read_be_lazy: bool,
    pub(crate) sign_extend: bool,
    pub(crate) sign_extend_lazy: bool,
}

#[derive(Clone)]
pub(crate) struct CEntry {
    pub(crate) name: String,
    pub(crate) duplicate: bool,
    pub(crate) timeout: i64,
}

impl CEntry {
    fn new(name: String, duplicate: bool, frame: &Frame) -> Self {
        Self {
            name,
            duplicate,
            timeout: frame.timeout_ms.into(),
        }
    }
}

#[derive(Clone)]
pub(crate) struct CPayloadRead {
    pub(crate) retained_raw: bool,
    pub(crate) offset: PayloadOffset,
    pub(crate) length: i64,
    pub(crate) seen: bool,
}

#[derive(Clone, Copy)]
pub(crate) enum PayloadOffset {
    Start,
    Byte(u8),
    SignalBit,
}

pub(crate) struct CReceivedFrame {
    pub(crate) name: String,
    pub(crate) store: String,
    pub(crate) length: i64,
    pub(crate) duplicate_index: Option<u32>,
    pub(crate) raw: bool,
    pub(crate) bridged: bool,
}

pub(crate) struct CSharedReader {
    pub(crate) member: String,
    pub(super) c_type: CValueType,
    pub(crate) read: CPayloadRead,
    pub(crate) decoder: CDecoderSymbol,
}

pub(crate) struct CSignalGetter {
    pub(crate) abi: StoreGetterAbi,
    pub(super) c_type: CValueType,
    pub(crate) unit: String,
    pub(crate) description: Option<String>,
    pub(crate) duplicate_count: Option<u32>,
    pub(crate) deferred: bool,
    pub(crate) reader: Option<String>,
    pub(crate) start_bit: u8,
    pub(crate) decode_shift: u8,
    pub(crate) read: CPayloadRead,
    pub(crate) decoder: CDecoderSymbol,
    pub(crate) location: CEntry,
}

pub(crate) struct CStoreBus {
    pub(crate) name: String,
    pub(crate) upper: String,
    pub(crate) stored: Vec<CStoredMessage>,
    pub(crate) frames: Vec<CReceivedFrame>,
    pub(crate) getters: Vec<CSignalGetter>,
}

pub(crate) struct CStoreField {
    pub(crate) member: String,
    pub(crate) decoder: CDecoderSymbol,
    pub(super) c_type: CValueType,
    pub(crate) bit: i64,
    pub(crate) mask: u64,
}

pub(crate) struct CStoredMessage {
    pub(crate) name: String,
    pub(crate) duplicate: bool,
    pub(crate) raw: bool,
    pub(crate) bridged: bool,
    pub(crate) read: CPayloadRead,
    pub(crate) readers: Vec<CSharedReader>,
    pub(crate) length: i64,
    pub(crate) has_fields: bool,
    pub(crate) has_getter: bool,
    pub(crate) members: Vec<String>,
    pub(crate) unused_payload: bool,
    pub(crate) counter: Option<CStoreField>,
    pub(crate) checksum: Option<CStoreField>,
    pub(crate) validate: bool,
    pub(crate) expected_checksum: Option<CChecksum>,
    pub(crate) multi_source: Vec<CStoreField>,
    pub(crate) duplicate_count: Option<u32>,
    pub(crate) location: CEntry,
}

#[derive(Default)]
struct Decoders {
    macros: Vec<CDecodeMacro>,
    wire_orders: BTreeSet<u8>,
    eager_orders: BTreeSet<u8>,
    signed: bool,
    signed_eager: bool,
}

impl Decoders {
    fn add(&mut self, name: CDecoderSymbol, field: &Signal, c_type: CValueType, eager: bool) {
        let wire = &field.wire;
        self.wire_orders.insert(wire.endianness);
        let signed = wire.is_signed();
        self.signed |= signed;
        if eager {
            self.eager_orders.insert(wire.endianness);
            self.signed_eager |= signed;
        }
        self.macros.push(CDecodeMacro {
            name,
            checksum: field.role == Role::Checksum,
            wire: wire.clone(),
            c_type,
            value_type: field.value_type,
        });
    }

    fn finish(self) -> CDecodeSupport {
        CDecodeSupport {
            macros: self.macros,
            read_le: !self.wire_orders.is_empty(),
            read_le_lazy: self.eager_orders.is_empty(),
            read_be: self.wire_orders.contains(&0),
            read_be_lazy: !self.eager_orders.contains(&0),
            sign_extend: self.signed,
            sign_extend_lazy: !self.signed_eager,
        }
    }
}

struct Receive {
    upper: String,
    sources: BTreeMap<String, Vec<usize>>,
}

impl Receive {
    fn new(context: &Codegen, bus: BusAbi) -> Self {
        let mut sources: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (index, received) in bus.received(context).iter().enumerate() {
            for name in &received.fields {
                sources.entry(name.clone()).or_default().push(index);
            }
        }
        Self {
            upper: bus.name(context).to_ascii_uppercase(),
            sources,
        }
    }

    fn deferred(&self, field: &Signal) -> bool {
        field.role == Role::None
            && self
                .sources
                .get(&field.name)
                .is_some_and(|frames| frames.len() == 1)
    }

    fn multiple(&self, name: &str) -> bool {
        self.sources
            .get(name)
            .is_some_and(|frames| frames.len() > 1)
    }

    fn decoder_symbol(&self, context: &Codegen, frame: &Frame, field: &Signal) -> CDecoderSymbol {
        if self.multiple(&field.name) {
            CDecoderSymbol::for_message(&self.upper, context.rx_name(frame, &frame.name), field)
        } else {
            CDecoderSymbol::new(&self.upper, context.rx_name(frame, &field.name))
        }
    }

    fn store_field(&self, context: &Codegen, frame: &Frame, field: &Signal) -> CStoreField {
        CStoreField {
            member: context.rx_name(frame, &field.name),
            decoder: self.decoder_symbol(context, frame, field),
            c_type: CValueType::from(field),
            bit: field.wire.start_bit.into(),
            mask: field.wire.raw_mask(),
        }
    }

    fn readers(
        &self,
        context: &Codegen,
        received: &FrameSubscription,
        shared: &mut BTreeMap<String, String>,
    ) -> Vec<CSharedReader> {
        let frame = context.frame(received.frame);
        let mut groups: Vec<Vec<&Signal>> = Vec::new();
        let shape = |signal: &Signal| {
            (
                CValueType::from(signal),
                signal.wire.bit_width,
                signal.wire.signedness,
                signal.wire.scale.as_f64(),
                signal.wire.offset.as_f64(),
                signal.value_type,
            )
        };
        for field in &frame.signals {
            if received.fields.contains(&field.name)
                && self.deferred(field)
                && field.wire.byte_window().length == 1
            {
                let signature = shape(field);
                if let Some(group) = groups.iter_mut().find(|group| shape(group[0]) == signature) {
                    group.push(field);
                } else {
                    groups.push(vec![field]);
                }
            }
        }
        groups
            .into_iter()
            .filter(|group| group.len() >= 3)
            .map(|group| {
                let first = group[0];
                let member = context.rx_name(frame, &first.name);
                for field in group {
                    shared.insert(field.name.clone(), member.clone());
                }
                CSharedReader {
                    member: member.clone(),
                    c_type: CValueType::from(first),
                    read: CPayloadRead {
                        retained_raw: received.retain_raw,
                        offset: PayloadOffset::SignalBit,
                        length: 1,
                        seen: first.wire.has_offset(),
                    },
                    decoder: CDecoderSymbol::new(&self.upper, member),
                }
            })
            .collect()
    }

    fn stored(
        &self,
        context: &Codegen,
        received: &FrameSubscription,
        shared: &mut BTreeMap<String, String>,
    ) -> CStoredMessage {
        let frame = context.frame(received.frame);
        let sender = context.sender(frame);
        let name = context.rx_name(frame, &frame.name);
        let duplicate = sender.duplicate_index.is_some();
        let raw = received.retain_raw;
        let fields: Vec<_> = received.signals(frame).collect();
        let has_fields = !fields.is_empty();
        let counter = frame
            .validator(Role::Counter)
            .map(|field| self.store_field(context, frame, field));
        let checksum = frame
            .validator(Role::Checksum)
            .map(|field| self.store_field(context, frame, field));
        CStoredMessage {
            location: CEntry::new(name.clone(), duplicate, frame),
            name,
            duplicate,
            raw,
            bridged: received.bridged,
            read: CPayloadRead {
                retained_raw: raw,
                offset: PayloadOffset::Start,
                length: frame.payload_length.into(),
                seen: fields.iter().any(|field| field.wire.has_offset()),
            },
            readers: self.readers(context, received, shared),
            length: frame.payload_length.into(),
            has_fields,
            has_getter: has_fields || raw,
            members: fields
                .iter()
                .map(|field| context.rx_name(frame, &field.name))
                .collect(),
            unused_payload: !has_fields && !raw,
            validate: counter.is_some() || checksum.is_some(),
            expected_checksum: CChecksum::new(&self.upper, frame),
            counter,
            checksum,
            multi_source: fields
                .into_iter()
                .filter(|field| field.role == Role::None && self.multiple(&field.name))
                .map(|field| self.store_field(context, frame, field))
                .collect(),
            duplicate_count: sender.duplicate_count,
        }
    }

    fn build(self, context: &Codegen, bus: BusAbi, decoders: &mut Decoders) -> CStoreBus {
        let mut frames = Vec::new();
        let mut stored = Vec::new();
        let mut shared = BTreeMap::new();
        for received in bus.received(context) {
            let frame = context.frame(received.frame);
            let sender = context.sender(frame);
            let name = context.rx_name(frame, &frame.name);
            frames.push(CReceivedFrame {
                name: frame.name.clone(),
                store: name.clone(),
                length: frame.payload_length.into(),
                duplicate_index: sender.duplicate_index,
                raw: received.retain_raw,
                bridged: received.bridged,
            });
            if sender.duplicate_index.is_none_or(|index| index == 0) {
                stored.push(self.stored(context, received, &mut shared));
            }
        }
        let mut getters = Vec::new();
        for (definition, signal) in bus.stored_signals(context) {
            let name = &signal.name;
            let sender = context.sender(definition);
            let abi = bus.store_getter(context, definition, signal);
            let sources = &self.sources[name.as_str()];
            let first = &bus.received(context)[sources[0]];
            let source_field = context.frame(first.frame).field(name);
            let deferred = self.deferred(source_field);
            let ty = CValueType::from(signal);
            let window = source_field.wire.byte_window();
            let decoder = CDecoderSymbol::new(&self.upper, abi.member());
            for &index in sources {
                let frame = context.frame(bus.received(context)[index].frame);
                let field = frame.field(name);
                let decoder = self.decoder_symbol(context, frame, field);
                decoders.add(decoder, field, ty.clone(), !deferred);
            }
            getters.push(CSignalGetter {
                location: CEntry::new(
                    context.rx_name(definition, &definition.name),
                    abi.has_node_id(),
                    definition,
                ),
                abi,
                c_type: ty,
                unit: unit_names(&signal.unit).unwrap().into(),
                description: signal.description.clone(),
                duplicate_count: sender.duplicate_count,
                deferred,
                reader: shared.get(name).cloned(),
                start_bit: source_field.wire.start_bit,
                decode_shift: window.shift,
                read: CPayloadRead {
                    length: window.length.into(),
                    seen: source_field.wire.has_offset(),
                    retained_raw: first.retain_raw,
                    offset: PayloadOffset::Byte(window.offset),
                },
                decoder,
            });
        }
        CStoreBus {
            name: bus.name(context).into(),
            upper: self.upper,
            stored,
            frames,
            getters,
        }
    }
}

#[derive(Default)]
pub(crate) struct TxSchedule {
    pub(crate) tx_buses: Vec<TxBus>,
    pub(crate) has_injection: bool,
    pub(crate) forwarded: Vec<(String, String)>,
}

pub(crate) struct TxBus {
    pub(crate) name: String,
    pub(crate) messages: Vec<TxMessage>,
    pub(crate) writers: Vec<CTxMessageWriters>,
    pub(crate) tables: Vec<TxTable>,
    pub(crate) retry: Vec<usize>,
}

pub(crate) struct TxMessage {
    pub(crate) name: String,
    pub(crate) bus: String,
    pub(crate) id_name: String,
    pub(crate) length: i64,
    pub(crate) origin: Option<String>,
    pub(crate) injected: bool,
    pub(crate) fault: bool,
    pub(crate) fields: Vec<(String, String)>,
    pub(crate) counter: Option<String>,
    pub(super) checksum: Option<TxChecksum>,
}

impl TxMessage {
    pub(crate) fn from_frame(context: &Codegen, upper: &str, frame: &Frame) -> TxMessage {
        let name = &frame.name;
        let origin = frame
            .origin_bus
            .as_ref()
            .filter(|_| frame.forwarded)
            .map(|bus| bus.to_ascii_uppercase());
        TxMessage {
            name: name.clone(),
            bus: upper.into(),
            length: frame.payload_length.into(),
            id_name: context.tx_name(frame),
            origin,
            injected: frame.injected,
            fault: frame.fault_message,
            fields: frame
                .value_fields()
                .map(|field| {
                    (
                        suffix(&field.name).into(),
                        context.rx_name(frame, &field.name),
                    )
                })
                .collect(),
            counter: frame
                .validator(Role::Counter)
                .map(|field| suffix(&field.name).into()),
            checksum: frame.validator(Role::Checksum).map(|field| TxChecksum {
                signal: suffix(&field.name).into(),
                value_type: CValueType::from(field),
            }),
        }
    }
}

pub(super) struct TxChecksum {
    pub(super) signal: String,
    pub(super) value_type: CValueType,
}

pub(crate) struct TxTable {
    pub(crate) period: i64,
    pub(crate) messages: Vec<usize>,
}

pub(crate) struct CTxMessageWriters {
    pub(crate) message: String,
    pub(crate) fields: Vec<CTxFieldWriter>,
}

pub(crate) struct CTxFieldWriter {
    pub(crate) signal: String,
    pub(crate) word_index: u8,
    pub(super) c_type: CValueType,
    pub(crate) word: i64,
    pub(crate) signed: bool,
    pub(crate) floating: bool,
    pub(crate) boolean: bool,
    pub(crate) bit: i64,
    pub(crate) shift: i64,
    pub(crate) minimum: Option<Number>,
    pub(crate) maximum: Option<Number>,
    pub(crate) offset: Number,
    pub(crate) scale: Number,
    pub(crate) mask: Option<u64>,
    pub(crate) swap: Option<i64>,
    pub(crate) swap_shift: u8,
    pub(crate) padding: i64,
    pub(crate) padding_mask: Option<u64>,
}

impl CTxFieldWriter {
    fn from_signal(field: &Signal) -> CTxFieldWriter {
        let Wire {
            start_bit: start,
            bit_width: width,
            endianness,
            signedness,
            ..
        } = field.wire;
        let word = [8, 16, 32, 64]
            .into_iter()
            .find(|&word| start / word == (start + width - 1) / word)
            .unwrap();
        let floating = field.value_type.is_float();
        let swap = [16, 32, 64]
            .into_iter()
            .find(|&width_max| endianness == 0 && width > 8 && width <= width_max);
        let padding = if swap.is_some() {
            (8 - (width % 8)) % 8
        } else {
            0
        };
        let swap_shift = swap.map_or(0, |swap| swap - width - padding);
        CTxFieldWriter {
            signal: suffix(&field.name).into(),
            word_index: start / word,
            c_type: CValueType::from(field),
            word: word.into(),
            signed: signedness == '-',
            floating,
            boolean: field.value_type == ValueType::Boolean,
            bit: (start % 8).into(),
            shift: (start % word).into(),
            minimum: (field.clamp
                && (floating || field.wire.minimum.as_f64().unwrap().trunc() != 0.0))
                .then(|| field.wire.minimum.clone()),
            maximum: field.clamp.then(|| field.wire.maximum.clone()),
            offset: field.wire.offset.clone(),
            scale: field.wire.scale.clone(),
            mask: (width < word).then(|| field.wire.raw_mask()),
            swap: swap.map(i64::from),
            swap_shift,
            padding: padding.into(),
            padding_mask: (padding > 0).then(|| yamcan_frame::raw_mask(width % 8)),
        }
    }
}

struct TransmitPlan {
    periods: BTreeMap<u32, Vec<FrameId>>,
    forwarded: Vec<FrameId>,
    has_injection: bool,
}

impl TransmitPlan {
    fn new(context: &Codegen) -> Self {
        let mut periods = BTreeMap::<u32, Vec<_>>::new();
        let mut forwarded = Vec::new();
        let mut has_injection = false;
        let network_frames = &context.network().frames;
        for &id in &context.node().transmitted_frames {
            let frame = &network_frames[id];
            if !frame.unscheduled {
                periods
                    .entry(frame.period_ms.expect("scheduled frame must have a period"))
                    .or_default()
                    .push(id);
                if frame.forwarded {
                    forwarded.push(id);
                }
            }
            has_injection |= frame.injected;
        }
        for group in periods.values_mut() {
            group.sort_by_key(|&id| network_frames[id].arbitration_id);
        }
        Self {
            periods,
            forwarded,
            has_injection,
        }
    }

    fn build(self, context: &Codegen) -> TxSchedule {
        let network_frames = &context.network().frames;
        let mut tx_buses = Vec::new();
        for bus in context.buses() {
            let upper = bus.name(context).to_ascii_uppercase();
            let frames: Vec<_> = bus.transmitted(context).collect();
            let messages: Vec<_> = frames
                .iter()
                .map(|frame| TxMessage::from_frame(context, &upper, frame))
                .collect();
            let by_name: BTreeMap<_, _> = messages
                .iter()
                .enumerate()
                .map(|(index, message)| (message.name.as_str(), index))
                .collect();
            let tables = self
                .periods
                .iter()
                .map(|(period, group)| {
                    let entries: Vec<_> = group
                        .iter()
                        .filter_map(|&id| by_name.get(network_frames[id].name.as_str()))
                        .copied()
                        .collect();
                    TxTable {
                        period: (*period).into(),
                        messages: entries,
                    }
                })
                .collect();
            let retry = self
                .forwarded
                .iter()
                .filter_map(|&id| by_name.get(network_frames[id].name.as_str()))
                .copied()
                .collect();
            let writers = frames
                .iter()
                .filter(|frame| !frame.forwarded)
                .map(|frame| CTxMessageWriters {
                    message: frame.name.clone(),
                    fields: frame
                        .signals
                        .iter()
                        .map(CTxFieldWriter::from_signal)
                        .collect(),
                })
                .collect();
            tx_buses.push(TxBus {
                name: upper,
                messages,
                writers,
                tables,
                retry,
            });
        }
        let forwarded = self
            .forwarded
            .into_iter()
            .map(|id| {
                let frame = &network_frames[id];
                (
                    frame.origin_bus.as_ref().unwrap().to_ascii_uppercase(),
                    frame.name.clone(),
                )
            })
            .collect();
        TxSchedule {
            tx_buses,
            has_injection: self.has_injection,
            forwarded,
        }
    }
}
