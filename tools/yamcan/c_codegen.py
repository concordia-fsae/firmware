"""Prepare C declarations and rendering data from the CAN network model."""

from collections.abc import Iterator
from dataclasses import dataclass
from typing import TypedDict

from c_abi import CFrameBinding
from c_emit import (
    message_pack,
    message_pack_private,
    message_unpack,
    rx_store,
    rx_store_header,
    tx_schedule as emit_tx_schedule,
    yamcan_shared,
    message_pack_header,
    message_unpack_header,
    network_defines,
    network_types,
    rx_types,
    temporary_stubbing,
    tx_schedule_header,
    render_field_writers,
    render_payload,
    render_payload_decoders,
    render_schedule_packers,
)
from codegen import Artifact, Codegen, FrameAbi

from classes.Can import CanMessage, CanSignal
from classes.Types import Endianess, Signedness


class CNetworkBus(TypedDict):
    name: str
    baudrate: str | None
    tx: list[tuple[str, str, str, str]]
    rx: list[tuple[str, str, str]]


class CNetworkContext(TypedDict):
    duplicate_group: str | None
    duplicates: list[str]
    node_offset: int | None
    buses: list[CNetworkBus]
    tx_types: list[tuple[str, list[tuple[str, str]]]]
    discrete_enums: list[tuple[str, list[tuple[str, int]]]]
    faults_sent: list[tuple[str, int]]
    faults_received: list[list[tuple[str, int]]]
    has_faults: bool
    fault_count: int


class CTxFieldWriter(TypedDict):
    name: str
    slot: str
    c_type: str
    word: int
    shift_type: str
    raw_type: str
    boolean: bool
    bit: int
    shift: int
    minimum: str | None
    maximum: str | None
    offset: str
    scale: str
    mask: str | None
    swap: int | None
    swap_shift: str
    padding: int
    padding_mask: str | None


class TxMessage(TypedDict):
    name: str
    prefix: str
    bus: str
    length: int
    id_macro: str
    crc_macro: str
    pack: str
    callback: str
    forward: str | None
    origin: str | None
    injection: str
    injected: bool
    fault: bool
    writers: list[CTxFieldWriter]
    fields: list[tuple[str, str, str]]
    counter: str | None
    checksum: str | None
    checksum_type: str | None


class TxTable(TypedDict):
    name: str
    period: int
    messages: list[TxMessage]
    packers: list[TxMessage]


class TxBus(TypedDict):
    name: str
    messages: list[TxMessage]
    writers: list[list[CTxFieldWriter]]
    tables: list[TxTable]
    retry: list[TxMessage]


class TxSchedule(TypedDict):
    tx_buses: list[TxBus]
    has_injection: bool
    injected: list[TxMessage]
    forwarded: list[tuple[str, str]]


@dataclass(frozen=True, slots=True)
class CDecodeField:
    bus: str
    name: str
    signal: CanSignal
    c_type: str
    checksum: bool
    eager: bool


class CDecodeMacro(TypedDict):
    name: str
    checksum: bool
    raw: str
    value: str


class CDecodeSupport(TypedDict):
    macros: list[CDecodeMacro]
    read_le: bool
    read_le_lazy: bool
    read_be: bool
    read_be_lazy: bool
    sign_extend: bool
    sign_extend_lazy: bool


class CDecodeFrame(TypedDict):
    kind: str
    id_macro: str
    decode: str
    shim: str
    unpack: str
    value_type: str | None
    values_arg: str
    unpacker: bool
    assignments: list[tuple[str, str]]
    length: int
    checksum: str | None
    expected_checksum: str | None
    ignore_payload: bool
    shim_args: str


CValueMembers = tuple[tuple[str, str], ...]


class CDecodeBus(TypedDict):
    prefix: str
    standard_ids: list[str]
    extended_ids: list[str]
    messages: list[CDecodeFrame]
    layouts: list[tuple[str, CValueMembers]]


class CDecodeContext(TypedDict):
    rx_codec_buses: list[CDecodeBus]
    payload_decoders: str


class CEntry(TypedDict):
    slot: str
    entry: str
    timeout: int


class CPayloadRead(TypedDict):
    source: str
    length: int
    seen: bool


class CSharedReader(TypedDict):
    name: str
    c_type: str
    read: CPayloadRead
    value: str


class CStoreField(TypedDict):
    slot: str
    decoder: str
    c_type: str
    bit: int
    mask: int


class CStoredMessage(CEntry):
    name: str
    duplicate: bool
    arg: str
    health_arg: str
    raw: bool
    bridged: bool
    read: CPayloadRead
    readers: list[CSharedReader]
    store_slot: str
    values_type: str
    length: int
    has_fields: bool
    values_arg: str
    has_getter: bool
    members: list[str]
    unused_payload: bool
    counter: CStoreField | None
    checksum: CStoreField | None
    validate: bool
    expected_checksum: str | None
    multi_source: list[CStoreField]
    array: str


class CReceivedFrame(TypedDict):
    name: str
    store: str
    id: str
    length: int
    index_arg: str
    slot: str
    raw: bool
    bridged: bool


class CSignalGetter(CEntry):
    member: str
    c_type: str
    unit: str
    description: str | None
    array: str
    deferred: bool
    arg: str
    cache: str
    reader: str | None
    reader_args: str
    read: CPayloadRead
    value: str


class CStoreBus(TypedDict):
    name: str
    upper: str
    prefix: str
    stored: list[CStoredMessage]
    frames: list[CReceivedFrame]
    getters: list[CSignalGetter]
    shared_signals: list[CSignalGetter]


class CStoreContext(TypedDict):
    rx_store_buses: list[CStoreBus]
    payload_decoders: str
    has_received: bool
    has_snapshot: bool


@dataclass(frozen=True, slots=True)
class CEncoder:
    payload: TxMessage
    payload_code: str
    symbol: str
    ffi_symbol: str
    values_type: str
    args: str
    shim_args: str
    shim_initializers: tuple[str, ...]
    shim_counter_arg: str


def rx_value_layouts(
    frames: tuple[FrameAbi, ...],
) -> tuple[dict[str, CValueMembers], dict[str, str]]:
    """Deduplicate C structs with the same receiver name and member layout."""
    layouts: dict[str, CValueMembers] = {}
    by_shape: dict[tuple[str, CValueMembers], str] = {}
    value_types = {}
    for frame in frames:
        if not frame.fields:
            continue
        message = frame.message
        name = message.rx_name()
        members = tuple(
            (field.c_type, message.rx_name(field.name)) for field in frame.fields
        )
        key = name, members
        if key not in by_shape:
            type_name = f"{name}_values_S"
            if type_name in layouts:
                type_name = f"{message.name}_values_S"
            by_shape[key] = type_name
            layouts[type_name] = members
        value_types[message.name] = by_shape[key]

    return layouts, value_types


def checksum_expression(bus: str, message: CanMessage, payload: str) -> str:
    checksum = message.checksum
    if checksum is None:
        raise ValueError(f"{message.name} does not have a checksum field")
    terms = [f"CAN_{bus.upper()}_{message.name}_CRC"]
    for byte, keep in enumerate(checksum.payload_byte_masks):
        if keep:
            value = f"{payload}[{byte}U]"
            terms.append(value if keep == 0xFF else f"({value} & {keep:#04x}U)")
    return f"(({' + '.join(terms)}) & {checksum.field.raw_mask}U)"


def rx_decode_macro(entry: CDecodeField) -> CDecodeMacro:
    field = entry.signal
    c_type = entry.c_type
    checksum = entry.checksum
    rep = field.wire_field
    width = rep.bit_width
    order = "be" if rep.endianness == Endianess.big else "le"
    raw = f"YAMCAN_read_u{order}((payload), (bit), {width}U)"
    signed = rep.signedness == Signedness.signed
    if signed:
        raw = f"YAMCAN_signExtend({raw}, {width}U)"
    floating = field.value_type.is_float
    scale = 1 if field.is_boolean() else field.scale
    bias = 0 if field.is_boolean() else field.offset
    scale = f"{float(scale)}f" if floating else str(int(scale))
    bias = f"{float(bias)}f" if floating else str(int(bias))
    bits = next(n for n in (8, 16, 32, 64) if width <= n)
    wire_type = f"{'int' if signed else 'uint'}{bits}_t"
    decoded = f"({wire_type})(raw)" if checksum else f"(({wire_type}){raw})"
    if c_type in ("float32_t", "float64_t"):
        decoded = f"({c_type})({decoded})"
    if scale != "1":
        decoded = f"{decoded} * ({scale})"
    if bias != "0":
        decoded = f"{decoded} + ({bias})"
    return CDecodeMacro(
        name=f"CANRX_{entry.bus.upper()}_decode_{entry.name}",
        checksum=checksum,
        raw=f"(({wire_type}){raw})",
        value=f"(({c_type})({decoded}))",
    )


def rx_decoders(entries: list[CDecodeField]) -> CDecodeSupport:
    macros = []
    wire_orders, wire_signs = set(), set()
    eager_orders, eager_signs = set(), set()
    for entry in entries:
        macros.append(rx_decode_macro(entry))
        rep = entry.signal.wire_field
        wire_orders.add(rep.endianness)
        wire_signs.add(rep.signedness)
        if entry.eager:
            eager_orders.add(rep.endianness)
            eager_signs.add(rep.signedness)
    return CDecodeSupport(
        macros=macros,
        read_le=bool(wire_orders),
        read_le_lazy=not eager_orders,
        read_be=Endianess.big in wire_orders,
        read_be_lazy=Endianess.big not in eager_orders,
        sign_extend=Signedness.signed in wire_signs,
        sign_extend_lazy=Signedness.signed not in eager_signs,
    )


def rx_store_decoder_name(message: CanMessage, field: CanSignal, multiple: bool) -> str:
    if multiple:
        return f"{message.rx_name()}_{field.get_name_nodeless()}"
    return message.rx_name(field.name)


def rx_store_decoders(context: Codegen) -> CDecodeSupport:
    entries = []
    for bus, subscriptions in context.rx_subscriptions.items():
        for subscription in subscriptions.signals:
            for source in subscription.sources.entries:
                entries.append(
                    CDecodeField(
                        bus=bus,
                        name=rx_store_decoder_name(
                            source.message, source.field, subscription.sources.multiple
                        ),
                        signal=source.field,
                        c_type=subscription.signal.c_type,
                        checksum=source.field is source.message.checksum_sig,
                        eager=subscription.sources.multiple or source.is_validator,
                    )
                )
    return rx_decoders(entries)


def tx_field_writer(bus: str, message: CanMessage, signal: CanSignal) -> CTxFieldWriter:
    start = signal.start_bit
    rep = signal.wire_field
    width = rep.bit_width
    word = next(n for n in (8, 16, 32, 64) if start // n == (start + width - 1) // n)
    is_float = signal.value_type.is_float

    def literal(value):
        return f"{float(value)}f" if is_float else str(int(value))

    swap = next(
        (
            n
            for n in (16, 32, 64)
            if width <= n and rep.endianness.value == 0 and width > 8
        ),
        None,
    )
    padding = (-width % 8) if swap else 0
    swap_shift = swap - width - padding if swap else 0
    clamp = signal.should_clamp_pack_input()
    return CTxFieldWriter(
        name=f"write_{bus}_{message.name}_{signal.get_name_nodeless()}",
        slot="m->u64" if word == 64 else f"m->u{word}[{start // word}U]",
        c_type=signal.c_type,
        word=word,
        shift_type="uint64_t" if word == 64 else "uint32_t",
        raw_type=f"{'int' if rep.signedness == Signedness.signed else 'uint'}{word}_t",
        boolean=signal.is_boolean(),
        bit=start % 8,
        shift=start % word,
        minimum=literal(rep.minimum)
        if clamp and (is_float or int(rep.minimum))
        else None,
        maximum=literal(rep.maximum) if clamp else None,
        offset=literal(signal.offset),
        scale=literal(signal.scale),
        mask=hex(rep.raw_mask) if width < word else None,
        swap=swap,
        swap_shift=f" >> {swap_shift}U" if swap_shift else "",
        padding=padding,
        padding_mask=hex((1 << (width % 8)) - 1) if padding else None,
    )


def tx_message_context(frame: FrameAbi) -> TxMessage:
    message = frame.message
    upper = frame.bus.upper()
    name = message.name
    prefix = f"{upper}_{name}"

    def writer(signal):
        return f"write_{prefix}_{signal.get_name_nodeless()}"

    pack = f"pack_{prefix}"
    origin = message.forward_source_bus.upper() if message.from_bridge else None
    forward = f"YAMCAN_forward_{origin}_{name}" if origin else None
    return TxMessage(
        name=name,
        prefix=prefix,
        bus=upper,
        length=message.payload_length,
        id_macro=f"CAN_{upper}_{message.tx_id_name()}_ID",
        crc_macro=f"CAN_{prefix}_CRC",
        pack=pack,
        callback=forward or pack,
        forward=forward,
        origin=origin,
        injection=f"CANTX_inject_{prefix}_state",
        injected=message.injected_tx,
        fault=message.fault_message,
        writers=[
            tx_field_writer(upper, message, signal)
            for signal in message.signal_objs.values()
        ]
        if not message.from_bridge
        else [],
        fields=[
            (writer(signal), signal.get_name_nodeless(), message.rx_name(signal.name))
            for signal in frame.fields
        ],
        counter=writer(message.counter_sig) if message.counter_sig else None,
        checksum=writer(message.checksum_sig) if message.checksum_sig else None,
        checksum_type=message.checksum_sig.c_type if message.checksum_sig else None,
    )


class CCodegen:
    def __init__(self, context: Codegen):
        self.context = context

    def artifacts(self, rust_bindings: bool) -> Iterator[Artifact]:
        messages = {
            bus: {frame.message.name: tx_message_context(frame) for frame in frames}
            for bus, frames in self.context.frame_abis.transmitted.items()
        }
        schedule = self.tx_schedule_context(messages)
        encoders = self.encoders(messages)
        rx_codecs = self.rx_codec_context()
        store = self.rx_store_context()
        network = self.network_context()
        yield Artifact(
            "TxSchedule_generated.c",
            emit_tx_schedule(schedule, render_schedule_packers(schedule)),
        )
        yield Artifact("TxSchedule_generated.h", tx_schedule_header(schedule))
        yield Artifact("MessagePack_generated.c", message_pack(encoders, rust_bindings))
        yield Artifact(
            "MessagePack_private.h",
            message_pack_private(render_field_writers(schedule)),
        )
        yield Artifact("MessagePack_generated.h", message_pack_header(encoders))
        yield Artifact("RxStore_generated.c", rx_store(store))
        yield Artifact(
            "MessageUnpack_generated.c", message_unpack(rx_codecs, rust_bindings)
        )
        yield Artifact("MessageUnpack_generated.h", message_unpack_header(rx_codecs))
        yield Artifact("RxStore_generated.h", rx_store_header(store))
        yield Artifact("YamcanShared.h", yamcan_shared(store))
        yield Artifact("NetworkDefines_generated.h", network_defines(network))
        yield Artifact("RxTypes_generated.h", rx_types(rx_codecs))
        yield Artifact("NetworkTypes_generated.h", network_types(network))
        yield Artifact("TemporaryStubbing.h", temporary_stubbing(schedule))

    def encoders(
        self, payloads: dict[str, dict[str, TxMessage]]
    ) -> tuple[CEncoder, ...]:
        encoders = []
        for frames in self.context.frame_abis.transmitted.values():
            for frame in frames:
                message = frame.message
                if message.from_bridge:
                    continue
                binding = CFrameBinding.encoder(frame)
                values_type = f"CAN_{message.rx_name()}_S"
                args = [f"const {values_type} *values"] if frame.fields else []
                shim_args = []
                initializers = []
                if binding.uses_shim:
                    for field in frame.fields:
                        member = message.rx_name(field.name)
                        if field.discrete_values:
                            shim_args.append(f"int32_t {member}")
                            initializers.append(f".{member} = ({field.c_type}){member}")
                        else:
                            shim_args.append(f"{field.c_type} {member}")
                            initializers.append(f".{member} = {member}")

                counter = message.counter_sig is not None
                if counter:
                    args.append("uint8_t counter")
                    if binding.uses_shim:
                        shim_args.append("uint8_t counter")
                args.append("CAN_frame_S *frame")
                if binding.uses_shim:
                    shim_args.append("CAN_frame_S *frame")

                payload = payloads[frame.bus][message.name]
                encoders.append(
                    CEncoder(
                        payload=payload,
                        payload_code=render_payload(payload),
                        symbol=binding.symbol,
                        ffi_symbol=binding.ffi_symbol,
                        values_type=values_type,
                        args=", ".join(args),
                        shim_args=", ".join(shim_args),
                        shim_initializers=tuple(initializers),
                        shim_counter_arg="counter, " if counter else "",
                    )
                )
        return tuple(encoders)

    def rx_codec_context(self) -> CDecodeContext:
        node = self.context.node
        buses: list[CDecodeBus] = []
        decoder_entries: list[CDecodeField] = []
        for bus in node.on_buses:
            prefix = f"CANRX_{bus.upper()}"
            frames = self.context.frame_abis.received[bus]
            layouts, value_types = rx_value_layouts(frames)
            emitted_unpackers = set()
            messages: list[CDecodeFrame] = []
            standard_ids = []
            extended_ids = []
            for frame in frames:
                message = frame.message
                binding = CFrameBinding.decoder(frame)
                fields = frame.fields
                layout = value_types.get(message.name)
                unpack_name = layout.removesuffix("_values_S") if layout else None
                value_type = f"{prefix}_{layout}" if layout else None
                emit_unpacker = bool(fields and layout not in emitted_unpackers)
                values_arg = f", {value_type} *values" if fields else ""
                id_macro = f"CAN_{bus.upper()}_{message.name}_ID"
                (
                    standard_ids if message.arbitration_id <= 0x7FF else extended_ids
                ).append(id_macro)
                assignments = []
                checksum = None

                for field in fields:
                    name = f"{unpack_name}_{field.get_name_nodeless()}"
                    decoder = f"{prefix}_decode_{name}"
                    checked = field is message.checksum_sig
                    args = f"payload, {field.start_bit}U"
                    if emit_unpacker:
                        decoder_entries.append(
                            CDecodeField(
                                bus=bus,
                                name=name,
                                signal=field,
                                c_type=field.c_type,
                                checksum=checked,
                                eager=True,
                            )
                        )
                    value = f"{decoder}({args})"
                    if checked:
                        value = f"{decoder}_fromRaw({decoder}_raw({args}))"
                    assignments.append((message.rx_name(field.name), value))

                if message.checksum_sig:
                    field = message.checksum_sig
                    decoder = (
                        f"{prefix}_decode_{unpack_name}_{field.get_name_nodeless()}"
                    )
                    checksum = f"{decoder}_raw(payload, {field.start_bit}U)"

                if emit_unpacker and layout is not None:
                    emitted_unpackers.add(layout)

                messages.append(
                    CDecodeFrame(
                        kind=f"{prefix}_FRAME_{message.name}",
                        id_macro=id_macro,
                        decode=binding.symbol,
                        shim=binding.ffi_symbol,
                        unpack=f"{prefix}_unpack_{unpack_name}",
                        value_type=value_type,
                        values_arg=values_arg,
                        unpacker=emit_unpacker,
                        assignments=assignments,
                        length=message.payload_length,
                        checksum=checksum,
                        expected_checksum=checksum_expression(bus, message, "payload")
                        if checksum
                        else None,
                        ignore_payload=not fields and not checksum,
                        shim_args=", ".join(
                            f"{'int32_t' if field.discrete_values else field.c_type} *{message.rx_name(field.name)}"
                            for field in fields
                        )
                        if binding.uses_shim
                        else "",
                    )
                )

            buses.append(
                CDecodeBus(
                    prefix=prefix,
                    standard_ids=standard_ids,
                    extended_ids=extended_ids,
                    messages=messages,
                    layouts=[
                        (f"{prefix}_{name}", members)
                        for name, members in layouts.items()
                    ],
                )
            )
        return CDecodeContext(
            rx_codec_buses=buses,
            payload_decoders=render_payload_decoders(rx_decoders(decoder_entries)),
        )

    def rx_store_context(self) -> CStoreContext:
        buses: list[CStoreBus] = []
        for bus, subscriptions in self.context.rx_subscriptions.items():
            upper = bus.upper()
            prefix = f"CANRX_{upper}"
            stored: list[CStoredMessage] = []
            frames: list[CReceivedFrame] = []
            getters: list[CSignalGetter] = []
            shared_getters: dict[str, str] = {}

            for subscription in subscriptions.messages.values():
                msg = subscription.message
                name = msg.rx_name()
                sender = msg.sender
                duplicate = sender.duplicateNode
                raw = subscription.retain_raw
                bridged = subscription.bridged
                frame_slot = f"{prefix}_messages.{name}"
                if duplicate:
                    frame_slot += f"[{sender.offset}U]"
                frames.append(
                    CReceivedFrame(
                        name=msg.name,
                        store=name,
                        id=f"CAN_{upper}_{msg.name}_ID",
                        length=msg.payload_length,
                        index_arg=f", {sender.offset}" if duplicate else "",
                        slot=frame_slot,
                        raw=raw,
                        bridged=bridged,
                    )
                )
                if duplicate and sender.offset:
                    continue

                fields = subscription.fields
                index = "[nodeId]" if duplicate else ""
                slot = f"{prefix}_messages.{name}{index}"
                entry = f"{prefix}_entry_{name}(nodeId)" if duplicate else f"&{slot}"
                timeout = msg.receive_timeout_ms
                arg = ", uint8_t nodeId" if duplicate else ""
                values_type = f"{prefix}_{name}_values_S"
                store_slot = f"msgrx->{name}{index}"
                read = CPayloadRead(
                    source="entry->raw.u8" if raw else "entry->payload",
                    length=msg.payload_length,
                    seen=any(field.offset for field in fields),
                )
                groups = {}
                for field in msg.signal_objs.values():
                    sources = subscriptions.sources.get(field.name)
                    if (
                        field not in fields
                        or sources is None
                        or not sources.lives_in_message
                    ):
                        continue
                    rep = field.wire_field
                    if rep.byte_window.length == 1:
                        key = (
                            field.c_type,
                            rep.bit_width,
                            rep.signedness,
                            field.scale,
                            field.offset,
                            field.is_boolean(),
                            field.value_type,
                        )
                        groups.setdefault(key, []).append(field)

                readers: list[CSharedReader] = []
                for group in groups.values():
                    if len(group) < 3:
                        continue
                    first = group[0]
                    member = msg.rx_name(first.name)
                    reader = f"{prefix}_readField_{member}"
                    shared_getters.update((field.name, reader) for field in group)
                    expr = f"{prefix}_decode_{member}(&bits, 0U)"
                    readers.append(
                        CSharedReader(
                            name=reader,
                            c_type=first.c_type,
                            read=CPayloadRead(
                                source=f'({read["source"]} + bit / 8U)',
                                length=1,
                                seen=bool(first.offset),
                            ),
                            value=f"seen ? {expr} : 0" if first.offset else expr,
                        )
                    )

                def store_field(field: CanSignal) -> CStoreField:
                    sources = subscriptions.sources.get(field.name)
                    multiple = sources.multiple if sources is not None else False
                    decoder = rx_store_decoder_name(msg, field, multiple)
                    return CStoreField(
                        slot=f"msgrx->signal_{msg.rx_name(field.name)}{index}",
                        decoder=f"{prefix}_decode_{decoder}",
                        c_type=field.c_type,
                        bit=field.start_bit,
                        mask=field.wire_field.raw_mask,
                    )

                stored.append(
                    CStoredMessage(
                        name=name,
                        duplicate=duplicate,
                        arg=arg,
                        timeout=timeout,
                        health_arg="uint8_t nodeId" if duplicate else "void",
                        raw=raw,
                        bridged=bridged,
                        read=read,
                        readers=readers,
                        slot=slot,
                        entry=entry,
                        store_slot=store_slot,
                        values_type=values_type,
                        length=msg.payload_length,
                        has_fields=bool(fields),
                        values_arg=f"{values_type} *val"
                        if fields
                        else f"uint8_t payload[{msg.payload_length}U]",
                        has_getter=bool(fields or raw),
                        members=[msg.rx_name(field.name) for field in fields],
                        unused_payload=not fields and not raw,
                        counter=store_field(msg.counter_sig)
                        if msg.counter_sig
                        else None,
                        checksum=store_field(msg.checksum_sig)
                        if msg.checksum_sig
                        else None,
                        validate=bool(msg.counter_sig or msg.checksum_sig),
                        expected_checksum=checksum_expression(bus, msg, "m->u8")
                        if msg.checksum_sig
                        else None,
                        multi_source=[
                            store_field(field)
                            for field in fields
                            if field not in (msg.counter_sig, msg.checksum_sig)
                            and subscriptions.sources[field.name].multiple
                        ],
                        array=f"[{sender.total_duplicates}U]" if duplicate else "",
                    )
                )

            for subscription in subscriptions.signals:
                name = subscription.name
                signal = subscription.signal
                msg = signal.message
                sender = msg.sender
                duplicate = sender.duplicateNode
                source = subscription.sources.entries[0]
                field = source.field
                member = msg.rx_name(name)
                deferred = subscription.sources.lives_in_message
                index = "[nodeId]" if duplicate else ""
                slot = f"{prefix}_messages.{msg.rx_name()}{index}"
                entry = (
                    f"{prefix}_entry_{msg.rx_name()}(nodeId)"
                    if duplicate
                    else f"&{slot}"
                )
                array = f"[{sender.total_duplicates}U]" if duplicate else ""
                byte, shift, count = field.wire_field.byte_window
                payload = (
                    "entry->raw.u8"
                    if subscriptions.messages[source.message.name].retain_raw
                    else "entry->payload"
                )
                expr = f"{prefix}_decode_{member}(payload, {shift}U)"
                reader = shared_getters.get(name)
                reader_args = (
                    f"val, {field.start_bit}U{', nodeId' if duplicate else ''}"
                )
                getters.append(
                    CSignalGetter(
                        member=member,
                        c_type=signal.c_type,
                        unit=signal.unit.name,
                        description=signal.description,
                        array=array,
                        deferred=deferred,
                        arg=", uint8_t nodeId" if duplicate else "",
                        cache=f"entry->values.{member}"
                        if deferred
                        else f"{prefix}_messages.signal_{member}{index}",
                        slot=slot,
                        entry=entry,
                        timeout=msg.receive_timeout_ms,
                        reader=reader,
                        reader_args=reader_args,
                        read=CPayloadRead(
                            length=count,
                            seen=bool(field.offset),
                            source=f"({payload} + {byte}U)",
                        ),
                        value=f"seen ? {expr} : 0" if field.offset else expr,
                    )
                )

            buses.append(
                CStoreBus(
                    name=bus,
                    upper=upper,
                    prefix=prefix,
                    stored=stored,
                    frames=frames,
                    getters=getters,
                    shared_signals=[
                        getter for getter in getters if not getter["deferred"]
                    ],
                )
            )
        return CStoreContext(
            rx_store_buses=buses,
            payload_decoders=render_payload_decoders(rx_store_decoders(self.context)),
            has_received=any(bus["stored"] for bus in buses),
            has_snapshot=any(
                not msg["unused_payload"] for bus in buses for msg in bus["stored"]
            ),
        )

    def network_context(self) -> CNetworkContext:
        node = self.context.node
        buses = self.context.buses
        faults = self.context.faults
        first_duplicate = next(
            (
                message.sender
                for message in node.received_msgs.values()
                if message.sender.duplicateNode
            ),
            None,
        )
        group = first_duplicate.name.upper() if first_duplicate else None
        duplicates = (
            [f"{group}{index}" for index in range(first_duplicate.total_duplicates)]
            if first_duplicate
            else []
        )
        baudrates = {1000000: "CAN_BAUDRATE_1MBIT", 500000: "CAN_BAUDRATE_500KBIT"}
        bus_records: list[CNetworkBus] = []
        for name in node.on_buses:
            bus = buses[name]
            upper = name.upper()
            baudrate = (
                None
                if bus.interface_type == "virtual"
                else baudrates[bus.physical_baudrate]
            )
            tx = [
                (
                    message.tx_id_name(),
                    message.name,
                    hex(message.arbitration_id),
                    hex(message.crc),
                )
                for message in node.messages.values()
                if name in message.source_buses
            ]
            rx = [
                (message.name, hex(message.arbitration_id), hex(message.crc))
                for message in node.received_msgs.values()
                if name in message.source_buses
            ]
            bus_records.append(CNetworkBus(name=upper, baudrate=baudrate, tx=tx, rx=rx))

        tx_types = []
        for message in node.messages.values():
            fields = message.get_non_val_sigs()
            if fields and not message.from_bridge:
                tx_types.append(
                    (
                        f"CAN_{message.rx_name()}_S",
                        [
                            (field.c_type, message.rx_name(field.name))
                            for field in fields
                        ],
                    )
                )

        has_faults = any(
            message.fault_message and not message.from_bridge
            for message in node.messages.values()
        )
        # Preserve the existing C enum for nodes with an empty fault TX frame.
        last_fault = faults.sent or next(reversed(tuple(faults.received.values())), ())
        return CNetworkContext(
            duplicate_group=group,
            duplicates=duplicates,
            node_offset=node.offset if node.duplicateNode else None,
            buses=bus_records,
            tx_types=tx_types,
            discrete_enums=[
                (
                    name,
                    [
                        (f"CAN_{name.upper()}_{label.upper()}", value)
                        for label, value in dv.values.items()
                    ],
                )
                for name, dv in self.context.discrete_values
            ],
            faults_sent=[(name.upper(), index) for name, index in faults.sent],
            faults_received=[
                [(name.upper(), index) for name, index in group]
                for group in faults.received.values()
            ],
            has_faults=has_faults,
            fault_count=last_fault[-1][1] + 1 if last_fault else 0,
        )

    def tx_schedule_context(
        self, messages_by_bus: dict[str, dict[str, TxMessage]]
    ) -> TxSchedule:
        node = self.context.node
        periods = self.context.tx_periods
        buses: list[TxBus] = []
        injected: list[TxMessage] = []
        for bus in node.on_buses:
            messages = messages_by_bus[bus]
            injected.extend(
                message for message in messages.values() if message["injected"]
            )
            tables: list[TxTable] = []
            for period, group in periods.items():
                entries = [
                    messages[message.name]
                    for message in group
                    if message.name in messages
                ]
                tables.append(
                    TxTable(
                        name=f"{bus.upper()}_packTable_{period}ms",
                        period=period,
                        messages=entries,
                        packers=[entry for entry in entries if not entry["forward"]],
                    )
                )
            retry = [
                messages[message.name]
                for message in self.context.scheduled_forwarded
                if message.name in messages
            ]
            buses.append(
                TxBus(
                    name=bus.upper(),
                    messages=list(messages.values()),
                    writers=[
                        entry["writers"]
                        for entry in messages.values()
                        if not entry["forward"]
                    ],
                    tables=tables,
                    retry=retry,
                )
            )
        forwarded = [
            (message.forward_source_bus.upper(), message.name)
            for message in self.context.scheduled_forwarded
        ]
        return TxSchedule(
            tx_buses=buses,
            has_injection=any(
                message.injected_tx for message in node.messages.values()
            ),
            injected=injected,
            forwarded=forwarded,
        )
