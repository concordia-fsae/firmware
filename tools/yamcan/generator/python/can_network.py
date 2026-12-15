"""Validated CAN network and its serialized build artifact."""

from collections.abc import Mapping
from dataclasses import dataclass
from pathlib import Path
import pickle
from tempfile import NamedTemporaryFile
from typing import Literal

from classes.Can import (
    CanBus,
    CanNode,
    DiscreteValues,
    RxBusSubscriptions,
    resolve_message_crcs,
)


@dataclass(frozen=True, slots=True)
class ForwardRoute:
    source: str
    destination: str
    policy: Literal["all", "bridged"]
    bridged_ids: tuple[int, ...]


@dataclass(frozen=True, slots=True)
class ResolvedNetwork:
    buses: Mapping[str, CanBus]
    nodes: Mapping[str, CanNode]
    discrete_values: DiscreteValues
    rx_subscriptions: Mapping[str, Mapping[str, RxBusSubscriptions]]
    routes: Mapping[str, tuple[ForwardRoute, ...]]

    @classmethod
    def resolve(
        cls,
        buses: Mapping[str, CanBus],
        nodes: Mapping[str, CanNode],
        discrete_values: DiscreteValues,
    ) -> "ResolvedNetwork":
        resolve_message_crcs(nodes.values())
        subscriptions = {}
        routes = {}
        for name, node in nodes.items():
            subscriptions[name] = {
                bus: node.rx_subscriptions(bus) for bus in node.on_buses
            }
            compiled_routes = []
            for route in node.forwarding_routes:
                source = route["source_bus"]
                policy = route["policy"]
                ids = ()
                if policy == "bridged":
                    ids = tuple(
                        sorted(
                            {
                                buses[source].messages[message].arbitration_id
                                for message in route["bridged_messages"]
                            }
                        )
                    )
                compiled_routes.append(
                    ForwardRoute(source, route["dest_bus"], policy, ids)
                )
            routes[name] = tuple(compiled_routes)
        return cls(buses, nodes, discrete_values, subscriptions, routes)

    def save(self, cache_dir: Path) -> None:
        cache_dir.mkdir(parents=True, exist_ok=True)
        stream = NamedTemporaryFile(mode="wb", dir=cache_dir, delete=False)
        temporary_path = Path(stream.name)
        try:
            with stream:
                pickle.dump(
                    {
                        "version": 1,
                        "can_bus_defs": self.buses,
                        "can_nodes": self.nodes,
                        "discrete_values": self.discrete_values,
                        "rx_subscriptions": self.rx_subscriptions,
                        "routes": self.routes,
                    },
                    stream,
                )
            temporary_path.replace(cache_dir / "CachedNetwork.pickle")
        finally:
            temporary_path.unlink(missing_ok=True)

    @classmethod
    def load(cls, cache_dir: Path) -> "ResolvedNetwork":
        cache = cache_dir / "CachedNetwork.pickle"
        try:
            with cache.open("rb") as stream:
                data = pickle.load(stream)
            buses = data["can_bus_defs"]
            nodes = data["can_nodes"]
            discrete_values = data["discrete_values"]
            if data.get("version") == 1:
                return cls(
                    buses,
                    nodes,
                    discrete_values,
                    data["rx_subscriptions"],
                    data["routes"],
                )
            if "version" not in data and all(
                hasattr(node, "rx_fields_by_source") for node in nodes.values()
            ):
                return cls.resolve(buses, nodes, discrete_values)
            raise ValueError("Unsupported network cache version")
        except (
            OSError,
            KeyError,
            AttributeError,
            ValueError,
            TypeError,
            EOFError,
            pickle.UnpicklingError,
        ) as exc:
            raise ValueError(
                f"Could not load network cache {cache}. Rebuild the network."
            ) from exc
