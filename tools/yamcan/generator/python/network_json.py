"""Portable resolved-network snapshot for generator implementations."""

from dataclasses import asdict
import json
from pathlib import Path

from can_network import ResolvedNetwork
from classes.Can import CanMessage

SCHEMA_VERSION = 1


def resolved_network_data(network: ResolvedNetwork) -> dict[str, object]:
    """Project the resolved graph into ordered records with local frame IDs."""
    frame_ids: dict[int, int] = {}
    messages: list[CanMessage] = []
    node_keys = {node.alias: key for key, node in network.nodes.items()}

    def frame_id(message: CanMessage) -> int:
        identity = id(message)
        if identity not in frame_ids:
            frame_ids[identity] = len(messages)
            messages.append(message)
        return frame_ids[identity]

    nodes = [
        {
            "key": key,
            "name": node.name,
            "alias": node.alias,
            "description": node.description,
            "duplicate_index": node.offset if node.duplicateNode else None,
            "duplicate_count": node.total_duplicates if node.duplicateNode else None,
            "buses": node.on_buses,
            "transmitted_frames": [
                frame_id(message) for message in node.messages.values()
            ],
            "received_frames": [
                frame_id(message) for message in node.received_msgs.values()
            ],
            "subscriptions": [
                {
                    "bus": bus,
                    "frames": [
                        {
                            "frame": frame_id(item.message),
                            "fields": [signal.name for signal in item.fields],
                            "retain_raw": item.retain_raw,
                            "bridged": item.bridged,
                        }
                        for item in subscription.messages.values()
                    ],
                    "signals": [
                        {
                            "name": item.name,
                            "definition_frame": frame_id(item.signal.message),
                            "source_frames": [
                                frame_id(source.message)
                                for source in item.sources.entries
                            ],
                        }
                        for item in subscription.signals
                    ],
                }
                for bus, subscription in network.rx_subscriptions[key].items()
            ],
            "forward_routes": [asdict(route) for route in network.routes[key]],
        }
        for key, node in network.nodes.items()
    ]
    buses = [
        {
            "name": bus.name,
            "description": bus.description,
            "interface": bus.interface_type,
            "baudrate": bus.baudrate,
            "nodes": list(bus.nodes),
            "frames": [frame_id(message) for message in bus.messages.values()],
            "signals": [
                {"name": name, "frame": frame_id(signal.message)}
                for name, signal in bus.signals.items()
            ],
        }
        for bus in network.buses.values()
    ]
    frames = []
    for index, message in enumerate(messages):
        # Follow references discovered while walking signals, including
        # originals referenced by bridge copies.
        checksum = message.checksum
        frames.append(
            {
                "key": index,
                "name": message.name,
                "description": message.description,
                "arbitration_id": message.arbitration_id,
                "payload_length": message.payload_length,
                "sender": node_keys[message.sender.alias],
                "source_buses": message.source_buses,
                "period_ms": message.cycle_time_ms,
                "timeout_ms": message.receive_timeout_ms,
                "unscheduled": message.unscheduled,
                "fault_message": message.fault_message,
                "forwarded": message.from_bridge,
                "injected": message.injected_tx,
                "origin_bus": message.origin_bus,
                "wire_crc": message.crc,
                "checksum": asdict(checksum) if checksum else None,
                "signals": [
                    {
                        "name": signal.name,
                        "description": signal.description,
                        "definition_frame": frame_id(signal.message),
                        "unit": signal.unit.value,
                        "value_type": signal.value_type.value,
                        "discrete_values": signal.discrete_values.name
                        if signal.discrete_values
                        else None,
                        "role": signal.validation_role.value,
                        "clamp": signal.should_clamp_pack_input(),
                        "receivers": [
                            node_keys[node.alias] for node in signal.receivers
                        ],
                        "wire": asdict(signal.wire_field),
                    }
                    for signal in message.signal_objs.values()
                ],
            }
        )
    return {
        "version": SCHEMA_VERSION,
        "buses": buses,
        "nodes": nodes,
        "frames": frames,
        "discrete_values": [
            {"name": name, "values": list(values.values.items())}
            for name, values in network.discrete_values
        ],
    }


def _enum_value(value):
    return value.value


def write_json(path: Path, data: object) -> None:
    with path.open("w", encoding="utf-8") as stream:
        json.dump(
            data, stream, default=_enum_value, ensure_ascii=False, allow_nan=False
        )
        stream.write("\n")
