"""Shared metadata for the generated Rust network and codecs."""

from collections import OrderedDict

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


def rust_type_for(signal):
    if signal.discrete_values:
        return "c_int"
    if signal.is_boolean():
        return "bool"
    return TYPE_MAP.get(signal.datatype.name, "f64")


def sanitize_ident(name):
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


def rust_pascal(name):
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


def rust_model_context(nodes, can_bus_defs):
    bus_order = []
    bus_messages = OrderedDict()
    tx_bus_messages = OrderedDict()
    codec_bus_messages = OrderedDict()
    frame_decoders = OrderedDict()
    extern_getters = OrderedDict()
    discrete_enums = OrderedDict()

    def codec_signal_entries(message):
        signal_entries = []
        for signal in message.signal_objs.values():
            if signal.validation_role.name != "none":
                continue

            if signal.discrete_values:
                enum_type = rust_pascal(signal.discrete_values.name)
                discrete_enums.setdefault(
                    signal.discrete_values.name,
                    {
                        "type_name": enum_type,
                        "values": list(signal.discrete_values.values.items()),
                    },
                )
                signal_kind = "SignalKind::Enum"
            elif signal.is_boolean():
                enum_type = None
                signal_kind = "SignalKind::Boolean"
            else:
                enum_type = None
                signal_kind = "SignalKind::Numeric"

            signal_entries.append(
                {
                    "name": signal.name,
                    "enum_name": signal.discrete_values.name
                    if signal.discrete_values
                    else None,
                    "enum_type": enum_type,
                    "unit": signal.unit.name if signal.unit else "",
                    "kind": signal_kind,
                    "start_bit": signal.start_bit,
                    "bit_width": signal.native_representation.bit_width,
                    "scale": float(signal.scale),
                    "offset": float(signal.offset),
                    "signed": "true"
                    if signal.native_representation.signedness.name == "signed"
                    else "false",
                    "min": float(signal.native_representation.range.min),
                    "max": float(signal.native_representation.range.max),
                }
            )
        return signal_entries

    def codec_message_entry(bus, message_name, message):
        checksum = None
        if message.checksum_sig is not None:
            checksum = {
                "start_bit": message.checksum_sig.start_bit,
                "bit_width": message.checksum_sig.native_representation.bit_width,
                "crc": message.crc32(),
            }
        return {
            "ident": f"{bus}_{message_name}".upper(),
            "name": message_name,
            "id": message.id,
            "len": message.length_bytes,
            "checksum": checksum,
            "signals": codec_signal_entries(message),
        }

    for node in nodes:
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
            for message_name, message in node.received_msgs.items():
                if (bus, message_name) not in node.rx_fields_by_source:
                    continue

                duplicate_msg = message.node_ref.duplicateNode
                msg_alias = message.node_ref.alias if duplicate_msg else None
                msg_suffix = (
                    message.name.split("_", 1)[1] if duplicate_msg else message.name
                )
                msg_display = f"{msg_alias}_{msg_suffix}" if msg_alias else message.name
                msg_ident = f"{bus}_{msg_display}".upper()
                if msg_ident in seen_message_idents:
                    continue

                signal_entries = []
                for signal in node.rx_value_fields(bus, message):
                    signal_name = signal.name
                    sig_suffix = signal_name.split("_", 1)[1]
                    getter_suffix = (
                        signal.name
                        if not duplicate_msg
                        else f"{message.node_ref.name.upper()}_{sig_suffix}"
                    )
                    rust_type = rust_type_for(signal)

                    if signal.discrete_values:
                        enum_type = rust_pascal(signal.discrete_values.name)
                        discrete_enums.setdefault(
                            signal.discrete_values.name,
                            {
                                "type_name": enum_type,
                                "values": list(signal.discrete_values.values.items()),
                            },
                        )
                    else:
                        enum_type = None

                    getter_symbol = f"CANRX_{bus.upper()}_get_{getter_suffix}"
                    getter_key = (getter_symbol, rust_type, duplicate_msg)
                    extern_getters.setdefault(
                        getter_key,
                        {
                            "symbol": getter_symbol,
                            "rust_type": rust_type,
                            "duplicate": duplicate_msg,
                        },
                    )

                    field_type = f"Option<{enum_type}>" if enum_type else rust_type
                    if duplicate_msg:
                        sig_display = f"{message.node_ref.alias}_{sig_suffix}"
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

                    signal_entries.append(
                        {
                            "name": sig_display,
                            "unit": signal.unit.name if signal.unit else "",
                            "getter": getter_symbol,
                            "node_id": message.node_ref.offset
                            if duplicate_msg
                            else None,
                            "method_name": method_name,
                            "struct_ident": signal_struct_ident,
                            "variant": rust_pascal(f"{bus}_{msg_display}_{sig_suffix}"),
                            "enum_type": enum_type,
                            "enum_name": signal.discrete_values.name
                            if signal.discrete_values
                            else None,
                            "field_type": field_type,
                            "kind": signal_kind,
                            "raw_type": rust_type,
                        }
                    )

                message_struct_ident = rust_pascal(f"{bus}_{msg_display}")
                decoder = f"CANRX_{bus.upper()}_decodeFrame_{message.name}"
                if any(field["enum_type"] for field in signal_entries):
                    decoder += "_rust"
                frame_decoders[decoder] = signal_entries
                bus_messages[bus].append(
                    {
                        "decoder": decoder,
                        "ident": msg_ident,
                        "name": msg_display,
                        "sender": message.node_ref.alias,
                        "fault_message": message.fault_message,
                        "id": message.id,
                        "len": message.length_bytes,
                        "signals": signal_entries,
                        "struct_ident": message_struct_ident,
                    }
                )
                seen_message_idents.add(msg_ident)
                if msg_ident not in seen_codec_message_idents:
                    codec_bus_messages[bus].append(
                        codec_message_entry(bus, msg_display, message)
                    )
                    seen_codec_message_idents.add(msg_ident)

            if bus not in tx_bus_messages:
                tx_bus_messages[bus] = []
            for message_name, message in node.messages.items():
                if bus not in message.source_buses:
                    continue

                msg_ident = f"{bus}_{message.name}".upper()
                if msg_ident in seen_tx_message_idents:
                    continue

                signal_entries = []
                for signal in message.signal_objs.values():
                    if signal.validation_role.name != "none":
                        continue

                    if signal.discrete_values:
                        enum_type = rust_pascal(signal.discrete_values.name)
                        discrete_enums.setdefault(
                            signal.discrete_values.name,
                            {
                                "type_name": enum_type,
                                "values": list(signal.discrete_values.values.items()),
                            },
                        )
                        signal_kind = "SignalKind::Enum"
                    elif signal.is_boolean():
                        enum_type = None
                        signal_kind = "SignalKind::Boolean"
                    else:
                        enum_type = None
                        signal_kind = "SignalKind::Numeric"

                    signal_entries.append(
                        {
                            "name": signal.name,
                            "member": message.rx_name(signal.name),
                            "field_type": enum_type or rust_type_for(signal),
                            "enum_name": signal.discrete_values.name
                            if signal.discrete_values
                            else None,
                            "enum_type": enum_type,
                            "unit": signal.unit.name if signal.unit else "",
                            "kind": signal_kind,
                            "start_bit": signal.start_bit,
                            "bit_width": signal.native_representation.bit_width,
                            "scale": float(signal.scale),
                            "offset": float(signal.offset),
                            "signed": "true"
                            if signal.native_representation.signedness.name == "signed"
                            else "false",
                            "min": float(signal.native_representation.range.min),
                            "max": float(signal.native_representation.range.max),
                        }
                    )

                tx_bus_messages[bus].append(
                    {
                        "ident": msg_ident,
                        "encode": f"CANTX_{bus.upper()}_encode_{message.tx_id_name()}",
                        "counter": message.counter_sig is not None,
                        "forwarded": message.from_bridge,
                        "name": message.name,
                        "id": message.id,
                        "len": message.length_bytes,
                        "signals": signal_entries,
                    }
                )
                seen_tx_message_idents.add(msg_ident)
                if msg_ident not in seen_codec_message_idents:
                    codec_bus_messages[bus].append(
                        codec_message_entry(bus, message.name, message)
                    )
                    seen_codec_message_idents.add(msg_ident)
    forward_routes = []
    for node in nodes:
        for route in node.forwarding_routes:
            source = route["source_bus"]
            destination = route["dest_bus"]
            bridged_ids = []
            if route["policy"] == "bridged":
                bridged_ids = sorted(
                    {
                        can_bus_defs[source].messages[name].id
                        for name in route["bridged_messages"]
                    }
                )
            forward_routes.append(
                {
                    "source_variant": rust_pascal(source),
                    "dest_variant": rust_pascal(destination),
                    "policy": route["policy"],
                    "bridged_ids": bridged_ids,
                }
            )
    return {
        "bus_order": bus_order,
        "bus_messages": bus_messages,
        "tx_bus_messages": tx_bus_messages,
        "codec_bus_messages": codec_bus_messages,
        "frame_decoders": frame_decoders,
        "extern_getters": extern_getters,
        "discrete_enums": discrete_enums,
        "forward_routes": forward_routes,
        "can_bus_defs": can_bus_defs,
    }
