"""Resolve the network data shared by Yamcan's artifact generators."""

from collections.abc import Mapping
from dataclasses import dataclass
from typing import TypedDict

from classes.Can import CanBus, CanMessage, CanNode, CanSignal, DiscreteValues
from can_network import ResolvedNetwork


@dataclass(frozen=True, slots=True)
class Artifact:
    name: str
    text: str


class DbcSignal(TypedDict):
    name: str
    start: int
    width: int
    endian: int
    sign: str
    scale: float
    offset: float
    minimum: float
    maximum: float
    unit: str
    receivers: str


class DbcMessage(TypedDict):
    id: int
    name: str
    length: int
    sender: str
    signals: list[DbcSignal]


class DbcContext(TypedDict):
    nodes: str
    description: str
    messages: list[DbcMessage]
    value_tables: list[tuple[str, str]]
    node_comments: list[tuple[str, str]]
    message_comments: list[tuple[int, str]]
    signal_comments: list[tuple[int, str, str | None]]
    message_count: int
    signal_values: list[tuple[int, str, str]]


@dataclass(frozen=True, slots=True)
class FrameAbi:
    """Frame identity and ordered values without language-specific types."""

    bus: str
    message: CanMessage
    fields: tuple[CanSignal, ...]


@dataclass(frozen=True, slots=True)
class FrameAbis:
    received: Mapping[str, tuple[FrameAbi, ...]]
    transmitted: Mapping[str, tuple[FrameAbi, ...]]


@dataclass(frozen=True, slots=True)
class FaultPositions:
    """Fault names and wire bit positions for one node."""

    sent: tuple[tuple[str, int], ...]
    received: Mapping[str, tuple[tuple[str, int], ...]]

    @classmethod
    def from_node(cls, node: CanNode) -> "FaultPositions":
        sent = []
        received: dict[str, list[tuple[str, int]]] = {}
        for message in node.messages.values():
            if message.fault_message and not message.from_bridge:
                sent.extend(
                    (
                        f"{field.message.sender.name}_{field.get_name_nodeless()}",
                        int(field.start_bit),
                    )
                    for field in message.signal_objs.values()
                )
        for message in node.received_msgs.values():
            if message.fault_message and message.signal_objs:
                received.setdefault(message.sender.name, []).extend(
                    (name, int(field.start_bit))
                    for name, field in message.signal_objs.items()
                )
        return cls(
            tuple(sent), {node: tuple(group) for node, group in received.items()}
        )


class Codegen:
    """Prepare one node's shared model for the C and Rust context builders."""

    def __init__(self, network: ResolvedNetwork, node_name: str):
        node = network.nodes[node_name]
        self.node = node
        self.buses = network.buses
        self.discrete_values = network.discrete_values
        self.rx_subscriptions = network.rx_subscriptions[node_name]
        self.frame_abis = FrameAbis(
            received={
                bus: tuple(
                    FrameAbi(bus, item.message, item.fields)
                    for item in subscriptions.messages.values()
                )
                for bus, subscriptions in self.rx_subscriptions.items()
            },
            transmitted={
                bus: tuple(
                    FrameAbi(bus, message, tuple(message.get_non_val_sigs()))
                    for message in node.messages.values()
                    if bus in message.source_buses
                )
                for bus in node.on_buses
            },
        )
        self.tx_periods: Mapping[int, tuple[CanMessage, ...]] = {
            period: tuple(messages)
            for period, messages in node.messages_by_cycle_time().items()
        }
        self.scheduled_forwarded = tuple(node.scheduled_forwarded_messages())
        self.faults = FaultPositions.from_node(node)
        self.routes = network.routes[node_name]

    @staticmethod
    def dbc_context(bus: CanBus, discrete_values: DiscreteValues) -> DbcContext:
        messages: list[DbcMessage] = []
        for message in bus.messages.values():
            signals: list[DbcSignal] = []
            for signal in message.signal_objs.values():
                rep = signal.wire_field
                start = rep.start_bit
                if rep.endianness.value == 0:
                    start = 7 - (start % 8) + int(start / 7) * 8
                signals.append(
                    DbcSignal(
                        name=signal.name,
                        start=start,
                        width=rep.bit_width,
                        endian=rep.endianness.value,
                        sign=rep.signedness.value,
                        scale=rep.scale,
                        offset=rep.offset,
                        minimum=rep.minimum,
                        maximum=rep.maximum,
                        unit=signal.unit.value,
                        receivers=",".join(
                            receiver.alias.upper() for receiver in signal.receivers
                        )
                        or "Vector__XXX",
                    )
                )
            messages.append(
                DbcMessage(
                    id=message.arbitration_id
                    if message.arbitration_id <= 0x7FF
                    else message.arbitration_id + 0x80000000,
                    name=message.name,
                    length=message.payload_length,
                    sender=message.node_name,
                    signals=signals,
                )
            )

        return DbcContext(
            nodes=" ".join(name.upper() for name in bus.nodes),
            description=bus.description,
            messages=messages,
            value_tables=[
                (value.name, value.repr_for_dbc()) for _, value in discrete_values
            ],
            node_comments=[
                (name.upper(), node.description) for name, node in bus.nodes.items()
            ],
            message_comments=[
                (message.arbitration_id, message.description)
                for message in bus.messages.values()
            ],
            signal_comments=[
                (signal.message.arbitration_id, name, signal.description)
                for name, signal in bus.signals.items()
            ],
            message_count=len(messages),
            signal_values=[
                (
                    signal.message.arbitration_id,
                    name,
                    signal.discrete_values.repr_for_dbc(),
                )
                for name, signal in bus.signals.items()
                if signal.discrete_values is not None
            ],
        )
