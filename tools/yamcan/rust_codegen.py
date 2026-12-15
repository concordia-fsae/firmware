"""Prepare Rust model, descriptor, and C FFI template values."""

from collections.abc import Iterator
from dataclasses import dataclass
from typing import TypedDict

from c_abi import CFrameBinding
from codegen import Artifact, Codegen, FrameAbi
from rust_emit import (
    rust_decode,
    rust_descriptors,
    rust_encode,
    rust_faults,
    rust_model,
    rust_routes,
)
from classes.Can import CanMessage, CanSignal
from classes.Types import Endianess, Signedness


TYPE_MAP = {
    "float32_t": "f32",
    "float64_t": "f64",
    "uint8_t": "u8",
    "uint16_t": "u16",
    "uint32_t": "u32",
    "uint64_t": "u64",
    "int8_t": "i8",
    "int16_t": "i16",
    "int32_t": "i32",
    "int64_t": "i64",
    "bool": "bool",
}


def rust_type_for(signal: CanSignal) -> str:
    if signal.discrete_values:
        return "c_int"
    if signal.is_boolean():
        return "bool"
    return TYPE_MAP[signal.value_type.value]


class RustWireDescriptor(TypedDict):
    start_bit: int
    bit_width: int
    scale: float
    offset: float
    signed: str
    byte_order: str
    min: float
    max: float


class RustTxSignalDescriptor(RustWireDescriptor):
    name: str
    unit_option: str
    enum_option: str
    kind: str


class RustTxField(RustTxSignalDescriptor):
    member: str
    field_type: str


class RustEnumDescriptor(TypedDict):
    type_name: str
    values: list[tuple[str, str, int]]


class RustRxSignalDescriptor(TypedDict):
    name: str
    getter: str
    method_name: str
    struct_ident: str
    variant: str
    enum_type: str | None
    field_type: str
    kind: str
    store_index: str
    store_value: str
    decode_value: str
    unit_option: str
    enum_option: str
    measurement_kind: str


class RustMessageDescriptor(TypedDict):
    ident: str
    name: str
    id: int
    len: int


class RustRxMessage(RustMessageDescriptor):
    decoder: str
    output_args: str
    sender: str
    fault_message: bool
    has_fault_signals: bool
    signals: list[RustRxSignalDescriptor]
    struct_ident: str


class RustTxMessage(RustMessageDescriptor):
    forwarded: bool
    signals: list[RustTxField]


class RustTxType(RustTxMessage):
    rust_type: str
    hex_id: str


class RustMessageCodec(RustMessageDescriptor):
    checksum_expr: str
    signals: list[RustTxSignalDescriptor]


class RustForwardRoute(TypedDict):
    source_variant: str
    dest_variant: str
    policy: str
    bridged_ids: str


def rust_byte_order(endianness: Endianess) -> str:
    return "Big" if endianness == Endianess.big else "Little"


def wire_descriptor(signal: CanSignal) -> RustWireDescriptor:
    wire = signal.wire_field
    return {
        "start_bit": wire.start_bit,
        "bit_width": wire.bit_width,
        "scale": float(wire.scale),
        "offset": float(wire.offset),
        "signed": "true" if wire.signedness == Signedness.signed else "false",
        "byte_order": rust_byte_order(wire.endianness),
        "min": float(wire.minimum),
        "max": float(wire.maximum),
    }


def sanitize_ident(name: str) -> str:
    chars = []
    for ch in name:
        if ch.isalnum():
            chars.append(ch)
        else:
            chars.append("_")

    ident = "".join(chars).strip("_")
    if not ident:
        ident = "value"
    if ident[0].isdigit():
        ident = "_" + ident
    return ident


def rust_pascal(name: str) -> str:
    sanitized = sanitize_ident(name)
    parts = []
    current = ""
    for idx, ch in enumerate(sanitized):
        if ch == "_":
            if current:
                parts.append(current)
                current = ""
            continue
        if (
            current
            and ch.isupper()
            and (
                current[-1].islower()
                or (idx + 1 < len(sanitized) and sanitized[idx + 1].islower())
            )
        ):
            parts.append(current)
            current = ch
            continue
        current += ch

    if current:
        parts.append(current)

    if not parts:
        return "Value"
    return "".join(part[:1].upper() + part[1:] for part in parts)


@dataclass(frozen=True, slots=True)
class RustEncoder:
    rust_type: str
    rust_bus: str
    counter_parameter: str
    counter_value: str
    symbol: str
    args: str
    call: str


@dataclass(frozen=True, slots=True)
class RustDecoder:
    symbol: str
    fields: tuple[tuple[str, str], ...]
    args: str
    output_args: str

    @classmethod
    def from_frame(cls, frame: FrameAbi) -> "RustDecoder":
        binding = CFrameBinding.decoder(frame)
        symbol = binding.ffi_symbol
        fields = tuple(
            (f"field{index}", rust_type_for(field))
            for index, field in enumerate(frame.fields)
        )
        args = ""
        output_args = ""
        if binding.uses_shim:
            args = ", " + ", ".join(f"{name}: *mut {ty}" for name, ty in fields)
            output_args = "".join(f", &mut values.{name}" for name, _ in fields)
        elif fields:
            args = f", values: *mut {symbol}_Values"
            output_args = ", &mut values"
        return cls(symbol, fields, args, output_args)


@dataclass(frozen=True, slots=True)
class RustGetter:
    symbol: str
    rust_type: str
    node_arg: str


class RustModelContext(TypedDict):
    bus_order: list[str]
    bus_variants: dict[str, str]
    bus_interfaces: dict[str, str]
    rust_tx_types: list[RustTxType]
    frame_accessors: tuple[str, ...]
    bus_messages: dict[str, list[RustRxMessage]]
    tx_bus_messages: dict[str, list[RustTxMessage]]
    codec_bus_messages: dict[str, list[RustMessageCodec]]
    frame_decoders: tuple[RustDecoder, ...]
    extern_getters: tuple[RustGetter, ...]
    discrete_enums: dict[str, RustEnumDescriptor]
    forward_routes: list[RustForwardRoute]


class RustFaultContext(TypedDict):
    faults_sent: list[tuple[str, str, int]]
    faults_received: list[list[tuple[str, int]]]
    fault_count: int


class RustCodegen:
    def __init__(self, context: Codegen):
        self.context = context

    def artifacts(self) -> Iterator[Artifact]:
        yield Artifact("rust_faults_generated.rs", rust_faults(self.fault_context()))
        model = self.model_context()
        yield Artifact("rust_model_generated.rs", rust_model(model))
        yield Artifact("rust_descriptors_generated.rs", rust_descriptors(model))
        yield Artifact("rust_decode_generated.rs", rust_decode(model))
        yield Artifact("rust_encode_generated.rs", rust_encode(self.encoders()))
        yield Artifact("rust_routes_generated.rs", rust_routes(model))

    def encoders(self) -> tuple[RustEncoder, ...]:
        encoders = []
        for frames in self.context.frame_abis.transmitted.values():
            for frame in frames:
                message = frame.message
                if message.from_bridge:
                    continue
                binding = CFrameBinding.encoder(frame)
                rust_type = rust_pascal(f"{frame.bus}_{message.name}")
                args = []
                call = []
                if binding.uses_shim:
                    for index, field in enumerate(frame.fields):
                        member = message.rx_name(field.name)
                        if field.discrete_values:
                            args.append(f"v{index}: i32")
                            call.append(f"self.{member}.as_raw()")
                        else:
                            args.append(f"v{index}: {rust_type_for(field)}")
                            call.append(f"self.{member}")
                elif frame.fields:
                    args.append(f"values: *const {rust_type}")
                    call.append("self")

                counter = message.counter_sig is not None
                if counter:
                    args.append("counter: u8")
                    call.append("counter")
                args.append("frame: *mut CanFrame")
                call.append("&mut frame")
                encoders.append(
                    RustEncoder(
                        rust_type=rust_type,
                        rust_bus=rust_pascal(frame.bus),
                        counter_parameter=", counter: u8" if counter else "",
                        counter_value="counter" if counter else "",
                        symbol=binding.ffi_symbol,
                        args=", ".join(args),
                        call=", ".join(call),
                    )
                )
        return tuple(encoders)

    def model_context(self) -> RustModelContext:
        node = self.context.node
        bus_order = []
        bus_messages: dict[str, list[RustRxMessage]] = {}
        tx_bus_messages: dict[str, list[RustTxMessage]] = {}
        codec_bus_messages: dict[str, list[RustMessageCodec]] = {}
        frame_decoders: dict[str, RustDecoder] = {}
        extern_getters: dict[tuple[str, str, bool], RustGetter] = {}
        discrete_enums: dict[str, RustEnumDescriptor] = {}

        def optional_str(value: str | None) -> str:
            return f'Some("{value}")' if value else "None"

        def register_enum(signal: CanSignal) -> str | None:
            values = signal.discrete_values
            if values is None:
                return None
            enum_type = rust_pascal(values.name)
            discrete_enums.setdefault(
                values.name,
                RustEnumDescriptor(
                    type_name=enum_type,
                    values=[
                        (label, rust_pascal(label), raw)
                        for label, raw in values.values.items()
                    ],
                ),
            )
            return enum_type

        def descriptor_signal(
            signal: CanSignal, enum_type: str | None
        ) -> RustTxSignalDescriptor:
            if enum_type:
                kind = "SignalKind::Enum"
            elif signal.is_boolean():
                kind = "SignalKind::Boolean"
            else:
                kind = "SignalKind::Numeric"
            return RustTxSignalDescriptor(
                name=signal.name,
                unit_option=optional_str(signal.unit.name if signal.unit else ""),
                enum_option=optional_str(
                    signal.discrete_values.name if signal.discrete_values else None
                ),
                kind=kind,
                **wire_descriptor(signal),
            )

        def codec_message_entry(
            bus: str,
            name: str,
            message: CanMessage,
            signals: list[RustTxSignalDescriptor],
        ) -> RustMessageCodec:
            checksum = message.checksum
            return RustMessageCodec(
                ident=f"{bus}_{name}".upper(),
                name=name,
                id=message.arbitration_id,
                len=message.payload_length,
                checksum_expr=(
                    f"Some(ChecksumDescriptor {{ start_bit: {checksum.field.start_bit}u8, "
                    f"bit_width: {checksum.field.bit_width}u8, crc: {checksum.seed:#x}u32, "
                    f"payload_mask: {checksum.payload_mask:#x}u64, "
                    f"byte_order: ByteOrder::{rust_byte_order(checksum.field.endianness)} }})"
                    if checksum
                    else "None"
                ),
                signals=signals,
            )

        for bus in node.on_buses:
            if bus not in bus_messages:
                bus_messages[bus] = []
                bus_order.append(bus)
            if bus not in codec_bus_messages:
                codec_bus_messages[bus] = []

            seen_message_idents = {message["ident"] for message in bus_messages[bus]}
            seen_tx_message_idents = {
                message["ident"] for message in tx_bus_messages.get(bus, [])
            }
            seen_codec_message_idents = {
                message["ident"] for message in codec_bus_messages[bus]
            }
            for frame in self.context.frame_abis.received[bus]:
                message = frame.message

                duplicate_msg = message.sender.duplicateNode
                msg_alias = message.sender.alias if duplicate_msg else None
                msg_suffix = (
                    message.name.split("_", 1)[1] if duplicate_msg else message.name
                )
                msg_display = f"{msg_alias}_{msg_suffix}" if msg_alias else message.name
                msg_ident = f"{bus}_{msg_display}".upper()
                if msg_ident in seen_message_idents:
                    continue

                signal_entries: list[RustRxSignalDescriptor] = []
                for index, signal in enumerate(frame.fields):
                    signal_name = signal.name
                    sig_suffix = signal_name.split("_", 1)[1]
                    getter_suffix = (
                        signal.name
                        if not duplicate_msg
                        else f"{message.sender.name.upper()}_{sig_suffix}"
                    )
                    rust_type = rust_type_for(signal)

                    enum_type = register_enum(signal)

                    getter_symbol = f"CANRX_{bus.upper()}_get_{getter_suffix}"
                    getter_key = (getter_symbol, rust_type, duplicate_msg)
                    extern_getters.setdefault(
                        getter_key,
                        RustGetter(
                            getter_symbol,
                            rust_type,
                            ", node_id: u8" if duplicate_msg else "",
                        ),
                    )

                    field_type = f"Option<{enum_type}>" if enum_type else rust_type
                    if duplicate_msg:
                        sig_display = f"{message.sender.alias}_{sig_suffix}"
                        method_source = sig_suffix
                    else:
                        sig_display = signal.name
                        method_source = signal.name

                    method_name = sanitize_ident(method_source)
                    signal_struct_ident = (
                        f"{msg_ident}_{sanitize_ident(sig_display).upper()}_SIGNAL"
                    )
                    if enum_type:
                        signal_kind = "SignalKind::Enum"
                    elif field_type == "bool":
                        signal_kind = "SignalKind::Boolean"
                    else:
                        signal_kind = "SignalKind::Numeric"

                    raw = f"values.field{index}"
                    signal_entries.append(
                        RustRxSignalDescriptor(
                            name=sig_display,
                            getter=getter_symbol,
                            method_name=method_name,
                            struct_ident=signal_struct_ident,
                            variant=rust_pascal(f"{bus}_{msg_display}_{sig_suffix}"),
                            enum_type=enum_type,
                            field_type=field_type,
                            kind=signal_kind,
                            store_index=f", {message.sender.offset}u8"
                            if duplicate_msg
                            else "",
                            store_value=f"{enum_type}::from_raw(raw)"
                            if enum_type
                            else "raw",
                            decode_value=f"{enum_type}::from_raw({raw})"
                            if enum_type
                            else raw,
                            unit_option=optional_str(
                                signal.unit.name if signal.unit else ""
                            ),
                            enum_option=optional_str(
                                signal.discrete_values.name
                                if signal.discrete_values
                                else None
                            ),
                            measurement_kind=(
                                "Boolean"
                                if field_type == "bool"
                                else {"u": "Unsigned", "i": "Signed"}.get(
                                    field_type[0], "Float"
                                )
                            ),
                        )
                    )

                message_struct_ident = rust_pascal(f"{bus}_{msg_display}")
                decoder = RustDecoder.from_frame(frame)
                frame_decoders[decoder.symbol] = decoder
                bus_messages[bus].append(
                    RustRxMessage(
                        decoder=decoder.symbol,
                        output_args=decoder.output_args,
                        ident=msg_ident,
                        name=msg_display,
                        sender=message.sender.alias,
                        fault_message=message.fault_message,
                        has_fault_signals=bool(
                            message.fault_message and signal_entries
                        ),
                        id=message.arbitration_id,
                        len=message.payload_length,
                        signals=signal_entries,
                        struct_ident=message_struct_ident,
                    )
                )
                seen_message_idents.add(msg_ident)
                if msg_ident not in seen_codec_message_idents:
                    codec_bus_messages[bus].append(
                        codec_message_entry(
                            bus,
                            msg_display,
                            message,
                            [
                                descriptor_signal(signal, register_enum(signal))
                                for signal in message.get_non_val_sigs()
                            ],
                        )
                    )
                    seen_codec_message_idents.add(msg_ident)

            if bus not in tx_bus_messages:
                tx_bus_messages[bus] = []
            for frame in self.context.frame_abis.transmitted[bus]:
                message = frame.message

                msg_ident = f"{bus}_{message.name}".upper()
                if msg_ident in seen_tx_message_idents:
                    continue

                tx_fields: list[RustTxField] = []
                for signal in frame.fields:
                    enum_type = register_enum(signal)
                    tx_fields.append(
                        RustTxField(
                            **descriptor_signal(signal, enum_type),
                            member=message.rx_name(signal.name),
                            field_type=enum_type or rust_type_for(signal),
                        )
                    )

                tx_bus_messages[bus].append(
                    RustTxMessage(
                        ident=msg_ident,
                        forwarded=message.from_bridge,
                        name=message.name,
                        id=message.arbitration_id,
                        len=message.payload_length,
                        signals=tx_fields,
                    )
                )
                seen_tx_message_idents.add(msg_ident)
                if msg_ident not in seen_codec_message_idents:
                    codec_bus_messages[bus].append(
                        codec_message_entry(bus, message.name, message, list(tx_fields))
                    )
                    seen_codec_message_idents.add(msg_ident)
        forward_routes = [
            RustForwardRoute(
                source_variant=rust_pascal(route.source),
                dest_variant=rust_pascal(route.destination),
                policy="Bridged" if route.policy == "bridged" else "All",
                bridged_ids=", ".join(str(id) for id in route.bridged_ids),
            )
            for route in self.context.routes
        ]
        bus_variants = {bus: rust_pascal(bus) for bus in bus_order}
        rust_tx_types: list[RustTxType] = []
        for bus in bus_order:
            for message in tx_bus_messages.get(bus, []):
                if not message["forwarded"]:
                    rust_tx_types.append(
                        RustTxType(
                            **message,
                            rust_type=rust_pascal(f'{bus}_{message["name"]}'),
                            hex_id=hex(message["id"]),
                        )
                    )

        return {
            "bus_order": bus_order,
            "bus_variants": bus_variants,
            "bus_interfaces": {
                bus: "Virtual"
                if self.context.buses[bus].interface_type == "virtual"
                else "Physical"
                for bus in bus_order
            },
            "rust_tx_types": rust_tx_types,
            "frame_accessors": (
                "frame(&self) -> &RxFrame",
                "into_frame(self) -> RxFrame",
            ),
            "bus_messages": bus_messages,
            "tx_bus_messages": tx_bus_messages,
            "codec_bus_messages": codec_bus_messages,
            "frame_decoders": tuple(frame_decoders.values()),
            "extern_getters": tuple(extern_getters.values()),
            "discrete_enums": discrete_enums,
            "forward_routes": forward_routes,
        }

    def fault_context(self) -> RustFaultContext:
        faults = self.context.faults
        return RustFaultContext(
            faults_sent=[
                (name, rust_pascal(name), index) for name, index in faults.sent
            ],
            faults_received=[
                [(sanitize_ident(name).upper(), index) for name, index in group]
                for group in faults.received.values()
            ],
            fault_count=max((index for _, index in faults.sent), default=-1) + 1,
        )
