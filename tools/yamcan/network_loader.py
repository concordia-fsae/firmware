"""Load YAML definitions and validate the network before code generation."""

from pathlib import Path
from typing import Dict
import copy

from schema import Schema, Or, Optional
import yaml

from classes.Can import CanBus, CanMessage, CanNode, CanSignal, DiscreteValues
from classes.Types import DiscreteValue, Endianess, Units, ValidationRole
from can_network import ResolvedNetwork


NODE_FILE = "{name}.yaml"
MESSAGE_FILE = "{name}-message.yaml"
RX_FILE = "{name}-rx.yaml"
SIG_FILE = "{name}-signals.yaml"

ACCEPTED_YAML_FILES = [
    NODE_FILE,
    MESSAGE_FILE,
    RX_FILE,
    SIG_FILE,
]

BUS_SCHEMA = Schema(
    {
        "name": str,
        "description": str,
        "defaultEndianness": str,
        Optional("interfaceType"): Or("physical", "virtual"),
        Optional("baudrate"): Or(1000000, 500000),
    }
)

NODE_SCHEMA = Schema(
    {
        "description": str,
        "onBuses": Or(str, list[str]),
        Optional("duplicateNode"): int,
        Optional("baseId"): int,
    }
)

SIGNAL_SCHEMA = Schema(
    {
        Optional("description"): str,
        Optional("unit"): str,
        Optional("nativeRepresentation"): dict,
        Optional("discreteValues"): str,
        Optional("continuous"): bool,
        Optional("validationRole"): str,
        Optional("template"): str,
    }
)

MESSAGE_SCHEMA = Schema(
    {
        Optional("description"): str,
        Optional("cycleTimeMs"): int,
        Optional("timeoutPeriodMs"): int,
        Optional("id"): int,
        Optional("idOffset"): int,
        Optional("lengthBytes"): int,
        Optional("messageType"): str,
        Optional("sourceBuses"): Or(str, list[str]),
        Optional("signals"): Or(dict, None),
        Optional("unscheduled"): bool,
        Optional("template"): str,
    }
)

RX_FILE_SCHEMA = Schema(
    {
        "messages": Or(dict, None),
        "signals": Or(dict, None),
        Optional("receiveAllMessagesOnBuses"): Or(str, list[str]),
        Optional("forwarding"): Or(list, None),
    }
)

RX_ITEM_SCHEMA = Schema(
    {
        Optional("sourceBuses"): Or(str, list[str]),
        Optional("unrecorded"): bool,
        Optional("node"): Or(int, list[int]),
    }
)

FORWARDING_ITEM_SCHEMA = Schema(
    {
        Optional("sourceBus"): str,
        "destBus": str,
        Optional("policy"): Or("all", "bridged", "injected"),
        Optional("bridgedMessages"): Or(list[str], None),
        Optional("injectedMessages"): Or(list[str], None),
    }
)


# if this gets set during the build, we will fail at the end
class UniqueKeyLoader(yaml.SafeLoader):
    def construct_mapping(self, node, deep=False):
        mapping = set()
        for key_node, value_node in node.value:
            key = self.construct_object(key_node, deep=deep)
            if key in mapping:
                raise ValueError(f"Duplicate {key!r} key found in YAML.")
            mapping.add(key)
        return super().construct_mapping(node, deep)


def safe_load(file):
    return yaml.load(file, Loader=UniqueKeyLoader)


class NetworkLoader:
    def __init__(self):
        self.buses: dict[str, CanBus] = {}
        self.nodes: dict[str, CanNode] = {}
        self.discrete_values = DiscreteValues()
        self.templates: dict[str, dict] = {}
        self.failed = False

    @classmethod
    def load(cls, definition_dir: Path) -> ResolvedNetwork:
        return cls()._load(definition_dir)

    def _load(self, definition_dir: Path) -> ResolvedNetwork:
        self.generate_discrete_values(definition_dir)
        self.generate_templates(definition_dir / "data/templates")
        self.generate_can_buses(definition_dir)
        self.generate_can_nodes(definition_dir)

        for node in self.nodes.values():
            self.process_node(node)
        for node in self.nodes.values():
            self.process_forwarding(node)
        for node in self.nodes.values():
            self.process_bridges(node)
        for bus in self.buses.values():
            for node in bus.nodes.values():
                if not node.processed:
                    self.process_receivers(bus, node)

        if self.failed:
            raise ValueError("Network validation failed. See previous errors in output")
        return ResolvedNetwork.resolve(self.buses, self.nodes, self.discrete_values)

    def generate_discrete_values(self, definition_dir: Path) -> None:
        """Load discrete values from discrete-values.yaml"""
        error = False

        with open(definition_dir.joinpath("discrete_values.yaml"), "r") as fd:
            dvs: Dict[str, Dict[str, int]] = safe_load(fd)

        for name, val in dvs.items():
            try:
                discrete_value = DiscreteValue(name, val)
                for vals, _ in val.items():
                    if any(c for c in vals if c.islower()):
                        print(
                            f"Discrete Value '{name}' cannot contain lower case in enum '{vals}'"
                        )
                        error = True
                        continue
                    if any(c for c in vals if not c.isalnum() and c != "_"):
                        print(
                            f"Discrete Value '{name}' may only contain capital letters, numbers, or underscores in enum '{vals}'"
                        )
                        error = True
                        continue
                setattr(self.discrete_values, name, discrete_value)
            except ValueError as e:
                print(e)
                self.failed = True
        if error:
            self.failed = True
            raise Exception(
                "Error generating discrete values, review previous errors..."
            )

    def generate_templates(self, definition_dir: Path) -> None:
        """Load discrete values from signals.yaml"""
        error = False

        with open(definition_dir.joinpath("signals.yaml"), "r") as fd:
            self.templates["signals"] = safe_load(fd)["signals"]
            for sig, definition in self.templates["signals"].items():
                try:
                    SIGNAL_SCHEMA.validate(definition)
                except Exception as e:
                    print(f"Error generating template signal '{sig}': {e}")
                    error = True
                    continue
        with open(definition_dir.joinpath("messages.yaml"), "r") as fd:
            messages = safe_load(fd)["messages"]
            self.templates["messages"] = {}
            for message, definition in messages.items():
                try:
                    MESSAGE_SCHEMA.validate(definition)
                except Exception as e:
                    print(f"Error generating template message '{message}': {e}")
                    error = True
                    continue
                if "sourceBuses" in definition:
                    self.failed = True
                    print(
                        f"Template message '{message}' cannot define the source buses of a message"
                    )
                    break
                elif "id" in definition:
                    self.failed = True
                    print(
                        f"Template message '{message}' cannot define the id of a message"
                    )
                    break
                elif "signals" not in definition:
                    self.failed = True
                    print(
                        f"Template message '{message}' must define the signals of a message"
                    )
                    break
                else:
                    self.templates["messages"][message] = definition
        if error:
            self.failed = True
            raise Exception("Error processing templates, see previous errors...")

    def generate_can_buses(self, definition_dir: Path) -> None:
        """Generate CAN buses based on yaml files"""
        error = False
        can_buses = definition_dir.joinpath("buses").glob("*.yaml")
        for bus_file_path in can_buses:
            with open(bus_file_path, "r") as bus_file:
                can_bus_def = safe_load(bus_file)
            try:
                BUS_SCHEMA.validate(can_bus_def)
                interface_type = can_bus_def.get("interfaceType", "physical")
                if interface_type == "virtual":
                    if "baudrate" in can_bus_def:
                        raise Exception("Virtual buses must not define a baudrate.")
                elif "baudrate" not in can_bus_def:
                    raise Exception("Physical buses must define a baudrate.")
                try:
                    Endianess[can_bus_def["defaultEndianness"]]
                except:
                    raise Exception(
                        f"Endianness '{can_bus_def['defaultEndianness']}' is not valid. Endianness can be { [ e.name for e in Endianess ] }."
                    )
            except Exception as e:
                print(f"CANbus configuration file '{bus_file_path}' is invalid.")
                print(f"CAN Bus Schema Error: {e}")
                error = True
                continue

            try:
                self.buses[can_bus_def["name"]] = CanBus(can_bus_def)
            except Exception as e:
                # FIXME: except the specific exception we're expecting here
                raise e

        if error:
            self.failed = True
            raise Exception("Error generating CAN bus', review previous errors...")

    def generate_can_nodes(self, definition_dir: Path) -> None:
        """
        Generate CAN nodes based on yaml files
        """
        error = False

        nodes = [
            dir
            for dir in definition_dir.joinpath("data/components").iterdir()
            if dir.is_dir()
        ]

        for node in nodes:
            if node.name in self.nodes:
                print(
                    f"Duplicate node definition detected! Node '{node.name}' already defined"
                )
                self.failed = True
                continue

            node_dict = {"name": node.name, "def_files": {}}
            node_files = node.glob("*.yaml")

            for file in node_files:
                if not file.name in [
                    fn.format(name=node.name) for fn in ACCEPTED_YAML_FILES
                ]:
                    print(
                        f"Warning: Unexpected file in node dir '{node.name}': {file.name}"
                    )
                else:
                    node_dict["def_files"][file.name] = file

            if not f"{node.name}.yaml" in node_dict["def_files"]:
                print(f"Missing node config file {node.name}.yaml")
                node_dict["skip"] = True
                # self.failed = True

            message_file = f"{node.name}-message.yaml" in node_dict["def_files"]
            signals_file = f"{node.name}-signals.yaml" in node_dict["def_files"]

            if not message_file or not signals_file:
                print(
                    f"Missing node transmit definition files for '{node.name}'. "
                    f"Expected both '{node.name}-message.yaml' and '{node.name}-signals.yaml'."
                )
                self.failed = True

            if "skip" in node_dict:
                continue

            with open(node_dict["def_files"][f"{node.name}.yaml"], "r") as fd:
                node_def = safe_load(fd)
                node_dict.update(node_def)

            try:
                NODE_SCHEMA.validate(node_def)
                if type(node_def["onBuses"]) is list:
                    for bus in node_def["onBuses"]:
                        if bus not in self.buses:
                            raise Exception(
                                f"Node '{node.name}' is on bus '{bus}' but that bus is not defined."
                            )
                else:
                    if node_def["onBuses"] not in self.buses:
                        raise Exception(
                            f"Node '{node.name}' is on bus '{node_def['onBuses']}' but that bus is not defined."
                        )
            except Exception as e:
                print(f"CAN node configuration file for node '{node.name}' is invalid.")
                print(f"CAN Node Error: {e}")
                error = True
                continue

            if "duplicateNode" in node_dict:
                for i in range(0, node_def["duplicateNode"]):
                    # create one object and add it to all buses so that each bus will have the same object
                    # that way if we modify it in one place it will apply to all buses
                    can_node = CanNode(node.name + "_" + str(i), node_dict)
                    can_node.on_buses = node_def["onBuses"]
                    self.nodes[node.name + "_" + str(i)] = can_node
            else:
                # create one object and add it to all buses so that each bus will have the same object
                # that way if we modify it in one place it will apply to all buses
                can_node = CanNode(node.name, node_dict)
                can_node.on_buses = node_def["onBuses"]
                self.nodes[node.name] = can_node

        if error:
            self.failed = True
            raise Exception("Error generating CAN nodes, review previous errors...")

    def process_node(self, node: CanNode):
        """Process the signals and messages associated with a given CAN node"""
        error = False

        sig_file = SIG_FILE.format(name=node.name)
        msg_file = MESSAGE_FILE.format(name=node.name)

        if sig_file not in node.def_files:
            return

        signals_dict = {}
        with open(node.def_files[sig_file], "r") as signals_file:
            try:
                signals_root = safe_load(signals_file) or {}
                signals_dict = signals_root.get("signals", {}) or {}
                for key in signals_dict.keys():
                    if not key.isalnum():
                        raise Exception(
                            f"Signal name '{key}' can contain only alpha-numeric characters."
                        )
            except Exception as e:
                raise Exception(f"Error in signal file {sig_file}: {e}")

        if signals_dict is not None:
            for sig, definition in signals_dict.items():
                try:
                    SIGNAL_SCHEMA.validate(definition)
                    if "template" in definition:
                        if definition["template"] not in self.templates["signals"]:
                            raise Exception(
                                f"Signal '{sig}' has template signal '{definition['template']}' which can not be found in the template signals"
                            )
                        definition.update(
                            self.templates["signals"][definition["template"]]
                        )
                    if (
                        "nativeRepresentation" not in definition
                        and "discreteValues" not in definition
                    ):
                        raise Exception(
                            f"Signal '{sig}' in '{node.name}' has neither a discreteValues or nativeRepresentation."
                        )
                    if "unit" in definition:
                        try:
                            Units(definition["unit"])
                        except:
                            raise Exception(
                                f"Unit '{definition['unit']}' is not an accepted unit."
                            )
                    if "validationRole" in definition:
                        try:
                            ValidationRole(definition["validationRole"])
                        except:
                            raise Exception(
                                f"Validation role '{definition['validationRole']}' is not valid."
                            )
                except Exception as e:
                    print(
                        f"CAN signal definition for '{sig}' in node '{node.name}' is invalid."
                    )
                    print(f"CAN Signal Schema Error: {e}")
                    error = True
                    continue
            if error:
                self.failed = True
                raise Exception("Error processing node signals, see previous errors...")

        signals = {}

        if not signals_dict:
            print(f"Warning: No signals found in signal file for node '{node.name}'")

        if signals_dict is not None:
            for signal in signals_dict:
                if node.duplicateNode:
                    sig_name = f"{node.name.upper()}{node.offset}_{signal}"
                else:
                    sig_name = f"{node.name.upper()}_{signal}"
                try:
                    sig_obj = CanSignal(
                        sig_name, signals_dict[signal], self.discrete_values
                    )
                    signals[sig_obj.name] = sig_obj
                except Exception as e:
                    print(e)
                    error = True
                    continue
        if error:
            self.failed = True
            raise Exception(
                f"Error processing node '{node.name}' signals, see previous errors..."
            )

        with open(node.def_files[msg_file], "r") as messages_file:
            try:
                messages_root = safe_load(messages_file) or {}
                messages_dict = messages_root.get("messages", {}) or {}
                for key in messages_dict.keys():
                    if not key.isalnum():
                        raise Exception(
                            f"Message name '{key}' can contain only alpha-numeric characters."
                        )
            except Exception as e:
                raise Exception(f"Error in message file {msg_file}: {e}")

        if not messages_dict:
            print(f"No messages found in message file for node '{node.name}'")

        for name, definition in messages_dict.items():
            if node.duplicateNode:
                msg_name = f"{node.name.upper()}{node.offset}_{name}"
            else:
                msg_name = f"{node.name.upper()}_{name}"

            if "template" in definition:
                if definition["template"] not in self.templates["messages"]:
                    print(
                        f"Message '{name}' has template message '{definition['template']}' which can not be found in the template messages"
                    )
                    self.failed = True
                    break
                definition.update(self.templates["messages"][definition["template"]])
            try:
                MESSAGE_SCHEMA.validate(definition)
                if "lengthBytes" in definition and (
                    definition["lengthBytes"] < 1 or definition["lengthBytes"] > 8
                ):
                    raise Exception(
                        "Message length must be greater than 0 and less than or equal to 8"
                    )
                if "id" not in definition and "idOffset" not in definition:
                    raise Exception("Message must have a specified 'id' or 'idOffset'")
                elif "id" in definition and "idOffset" in definition:
                    raise Exception(
                        "Message cannot have an 'id' and 'idOffset' at the same time"
                    )
            except Exception as e:
                print(
                    f"CAN message definition for '{name}' in node '{node.name}' is invalid."
                )
                print(f"Message Schema Error: {e}")
                error = True
                continue

            if "idOffset" in definition:
                if node.baseId is None:
                    print(
                        f"Message '{name}' has a 'idOffset' specified and {node.name} does not have a 'baseId' specified"
                    )
                    self.failed = True
                    break
                else:
                    definition["id"] = (
                        definition["idOffset"] + node.baseId + node.offset
                    )
            else:
                definition["id"] = definition["id"] + node.offset

            for existing_node in self.nodes:
                for msg in self.nodes[existing_node].messages:
                    if definition["id"] == self.nodes[existing_node].messages[msg].id:
                        print(f"Message {msg_name} has the same ID as {msg}")
                        self.failed = True
                        break
            msg_obj = CanMessage(node, msg_name, definition)

            if msg_obj.signals is None:
                print(f"No signals were defined for message {msg_obj.name}")
                self.failed = True
                continue

            msg_obj.node_ref = node
            for msg_signal in msg_obj.signals:
                sig = msg_signal.split("_")[1]
                if (
                    definition["signals"][sig] is not None
                    and "template" in definition["signals"][sig]
                ):
                    if "unit" in definition["signals"][sig]:
                        self.failed = True
                        print(
                            f"Templated signal '{msg_signal}' cannot override template unit"
                        )
                        break
                    elif "nativeRepresentation" in definition["signals"][sig]:
                        self.failed = True
                        print(
                            f"Templated signal '{msg_signal}' cannot override template native representation"
                        )
                        break
                    elif "validationRole" in definition["signals"][sig]:
                        self.failed = True
                        print(
                            f"Templated signal '{msg_signal}' cannot override template validation role"
                        )
                        break
                    elif "discreteValues" in definition["signals"][sig]:
                        self.failed = True
                        print(
                            f"Templated signal '{msg_signal}' cannot override template discrete value"
                        )
                        break
                    elif (
                        definition["signals"][sig]["template"]
                        not in self.templates["signals"]
                    ):
                        self.failed = True
                        print(
                            f"Templated signal '{definition['signals'][sig]['template']}' in message '{msg_signal}' cannot be found"
                        )
                        break

                    new_sig = copy.deepcopy(
                        self.templates["signals"][
                            definition["signals"][sig]["template"]
                        ]
                    )
                    new_sig.update(definition["signals"][sig])
                    try:
                        SIGNAL_SCHEMA.validate(new_sig)
                        if (
                            "nativeRepresentation" not in new_sig
                            and "discreteValues" not in new_sig
                        ):
                            raise Exception(
                                f"Signal '{msg_signal}' in '{node.name}' has neither a discreteValues or nativeRepresentation."
                            )
                        if "unit" in definition:
                            try:
                                Units(definition["unit"])
                            except:
                                raise Exception(
                                    f"Unit '{new_sig['unit']}' is not an accepted unit."
                                )
                        if "validationRole" in new_sig:
                            try:
                                ValidationRole(new_sig["validationRole"])
                            except:
                                raise Exception(
                                    f"Validation role '{new_sig['validationRole']}' is not valid."
                                )
                    except Exception as e:
                        print(
                            f"CAN signal definition for '{msg_signal}' in node '{node.name}' is invalid."
                        )
                        print(f"CAN Signal Schema Error: {e}")
                        error = True
                        continue
                    try:
                        sig_obj = CanSignal(msg_signal, new_sig, self.discrete_values)
                    except Exception as e:
                        print(f"Error parsing signal '{msg_signal}': {e}")
                        error = True
                        continue
                    signals[msg_signal] = sig_obj
                if msg_signal in signals:
                    if not signals[msg_signal].is_valid:
                        print(
                            f"Signal '{signals[msg_signal].name}' is invalid. See previous errors"
                        )
                        self.failed = True
                    signals[msg_signal].message_ref = msg_obj
                    msg_obj.add_signal(msg_obj.signals[msg_signal], signals[msg_signal])
                else:
                    print(
                        f"A signal was defined in {node.name}-message.yaml "
                        "but the signal definition was not found in the signals file: "
                        f"{msg_signal}"
                    )
                    self.failed = True
            if error:
                self.failed = True
                raise Exception(
                    f"Error processing node '{node.name}' signals, see previous errors..."
                )
            msg_obj.validate_msg()
            if not msg_obj.is_valid:
                self.failed = True
            node.add_message(msg_obj)
        if error:
            self.failed = True
            raise Exception(
                f"Error processing node '{node.name}' messages, see previous errors..."
            )

        for signal in signals.keys():
            if not signal in node.signals.keys():
                print(
                    f"Signal '{signal}' was defined in {node.name}-signals.yaml but was "
                    "not placed in a message"
                )
                self.failed = True

        for bus in node.on_buses:
            self.buses[bus].add_node(node)

    def process_bridges(self, node: CanNode):
        error = False

        rx_file = RX_FILE.format(name=node.name)
        if rx_file not in node.def_files:
            print(f"Note: rx file not found for node '{node.name}'")
            return
        with open(node.def_files[rx_file], "r") as fd:
            rx_sig_file = safe_load(fd)
            try:
                RX_FILE_SCHEMA.validate(rx_sig_file)
            except Exception as e:
                print(f"CAN rx definition for node '{node.name}' is invalid.")
                print(f"File Schema Error: {e}")
                raise e

        for route in node.forwarding_routes:
            if route["policy"] == "all":
                message_names = [
                    message.name
                    for message in self.buses[route["source_bus"]].messages.values()
                    if route["source_bus"] in message.source_buses
                ]
            else:
                message_names = route.get("bridged_messages", [])

            for msg_name in message_names:
                self.bridge_message_to_bus(
                    node, route["source_bus"], route["dest_bus"], msg_name
                )

    def bridge_message_to_bus(
        self, node: CanNode, source_bus: str, dest_bus: str, msg_name: str
    ):
        source_message = self.buses[source_bus].messages[msg_name]
        node.bridged_rx_messages.add((source_bus, msg_name))

        if msg_name in node.messages:
            return

        message = copy.deepcopy(source_message)
        message.from_bridge = True
        message.source_buses = [dest_bus]
        message.origin_bus = source_bus
        node.add_message(message)
        if msg_name not in self.buses[dest_bus].messages:
            self.buses[dest_bus].messages[message.name] = message
            sigs = {}
            for sig, defn in message.signal_objs.items():
                sigs[sig] = defn
            self.buses[dest_bus].signals.update(sigs)

    def inject_message_to_bus(self, node: CanNode, dest_bus: str, msg_name: str):
        source_message = self.buses[dest_bus].messages[msg_name]

        if msg_name in node.messages:
            return

        message = copy.deepcopy(source_message)
        message.injected_tx = True
        message.source_buses = [dest_bus]
        message.node_ref = node
        node.add_message(message)

    def process_forwarding(self, node: CanNode):
        error = False

        rx_file = RX_FILE.format(name=node.name)
        if rx_file not in node.def_files:
            return

        with open(node.def_files[rx_file], "r") as fd:
            rx_sig_file = safe_load(fd) or {"messages": {}, "signals": {}}
            try:
                RX_FILE_SCHEMA.validate(rx_sig_file)
            except Exception as e:
                print(f"CAN rx definition for node '{node.name}' is invalid.")
                print(f"File Schema Error: {e}")
                raise e

        node.forwarding_routes = []
        forwarding_defs = rx_sig_file.get("forwarding") or []
        seen_routes = set()

        def upsert_route(source_bus: str, dest_bus: str, policy: str):
            for route in node.forwarding_routes:
                if route["source_bus"] == source_bus and route["dest_bus"] == dest_bus:
                    if route["policy"] == "all" or policy == route["policy"]:
                        return
                    if policy == "all":
                        route["policy"] = "all"
                        route["bridged_messages"] = []
                    return
            node.forwarding_routes.append(
                {
                    "source_bus": source_bus,
                    "dest_bus": dest_bus,
                    "policy": policy,
                    "bridged_messages": [],
                }
            )
            seen_routes.add((source_bus, dest_bus))

        for definition in forwarding_defs:
            try:
                FORWARDING_ITEM_SCHEMA.validate(definition)

                policy = definition.get("policy", "all")
                dest_bus = definition["destBus"]
                source_bus = definition.get("sourceBus")
                bridged_messages = definition.get("bridgedMessages") or []
                injected_messages = definition.get("injectedMessages") or []

                if dest_bus not in self.buses:
                    raise Exception(
                        f"Destination bus '{dest_bus}' is not defined in the network."
                    )

                if dest_bus not in node.on_buses:
                    raise Exception(
                        f"Node '{node.alias}' cannot define forwarding to bus '{dest_bus}' because it is not present on that bus."
                    )

                if policy == "injected":
                    if source_bus is not None:
                        raise Exception(
                            f"Node '{node.alias}' defines sourceBus for injected policy; remove it."
                        )
                    if bridged_messages:
                        raise Exception(
                            f"Node '{node.alias}' defines bridgedMessages for injected policy."
                        )
                    if not injected_messages:
                        raise Exception(
                            f"Node '{node.alias}' must define injectedMessages for injected policy."
                        )
                    for msg_name in injected_messages:
                        if msg_name not in self.buses[dest_bus].messages:
                            raise Exception(
                                f"Node '{node.alias}' injects message '{msg_name}' to '{dest_bus}', but that message does not exist."
                            )
                        self.inject_message_to_bus(node, dest_bus, msg_name)
                    continue

                if source_bus is None:
                    raise Exception(
                        f"Node '{node.alias}' must define sourceBus for policy '{policy}'."
                    )
                if source_bus not in self.buses:
                    raise Exception(
                        f"Source bus '{source_bus}' is not defined in the network."
                    )
                if source_bus not in node.on_buses:
                    raise Exception(
                        f"Node '{node.alias}' cannot define forwarding for bus '{source_bus}' because it is not present on that bus."
                    )
                if source_bus == dest_bus:
                    raise Exception(
                        f"Node '{node.alias}' cannot forward bus '{source_bus}' to itself."
                    )
                if policy == "all" and bridged_messages:
                    raise Exception(
                        f"Node '{node.alias}' defines bridgedMessages for '{source_bus}' -> '{dest_bus}' with policy 'all'."
                    )
                if policy == "bridged" and not bridged_messages:
                    raise Exception(
                        f"Node '{node.alias}' must define bridgedMessages for '{source_bus}' -> '{dest_bus}' when policy is 'bridged'."
                    )
                route_key = (source_bus, dest_bus)
                if route_key in seen_routes:
                    raise Exception(
                        f"Node '{node.alias}' defines multiple forwarding routes for '{source_bus}' -> '{dest_bus}'."
                    )

                upsert_route(source_bus, dest_bus, policy)
                route = next(
                    route
                    for route in node.forwarding_routes
                    if route["source_bus"] == source_bus
                    and route["dest_bus"] == dest_bus
                )
                if policy == "bridged":
                    route["bridged_messages"] = bridged_messages
            except Exception as e:
                print(f"CAN forwarding definition for node '{node.name}' is invalid.")
                print(f"CAN Forwarding Error: {e}")
                error = True

        for route in node.forwarding_routes:
            if route["policy"] != "bridged":
                continue
            for msg_name in route["bridged_messages"]:
                if msg_name not in self.buses[route["source_bus"]].messages:
                    print(
                        f"Node '{node.alias}' forwards bridged message '{msg_name}' from "
                        f"'{route['source_bus']}' to '{route['dest_bus']}', but that message "
                        "does not exist on the source bus."
                    )
                    error = True

        if error:
            self.failed = True
            raise Exception("Error processing node forwarding, see previous errors...")

    def process_receivers(self, bus: CanBus, node: CanNode):
        """Process signals received by a node"""
        error = False

        rx_file = RX_FILE.format(name=node.name)
        if rx_file not in node.def_files:
            print(f"Note: rx file not found for node '{node.name}'")
            return
        with open(node.def_files[rx_file], "r") as fd:
            rx_sig_file = safe_load(fd)
            try:
                RX_FILE_SCHEMA.validate(rx_sig_file)
            except Exception as e:
                print(f"CAN rx definition for node '{node.name}' is invalid.")
                print(f"File Schema Error: {e}")
                raise e

        rx_all = rx_sig_file.get("receiveAllMessagesOnBuses")
        rx_all_buses: list[str] = []
        if rx_all is not None:
            rx_all_buses = rx_all if type(rx_all) is list else [rx_all]
            for b in rx_all_buses:
                if b not in self.buses:
                    print(
                        f"Node '{node.alias}' attempted to RX all messages on bus '{b}', but that bus is not defined."
                    )
                    error = True

        def source_buses(definition):
            configured = (definition or {}).get("sourceBuses", node.on_buses)
            return [configured] if isinstance(configured, str) else configured

        def validate_source_buses(definition):
            for source in source_buses(definition):
                if source not in self.buses:
                    raise ValueError(
                        f"Source bus {source} is not defined in the network."
                    )

        rx_sig_dict = rx_sig_file["signals"] or {}
        rx_msg_dict = rx_sig_file["messages"] or {}
        for sig, definition in rx_sig_dict.items():
            if definition is not None:
                try:
                    RX_ITEM_SCHEMA.validate(definition)
                    validate_source_buses(definition)
                    if "bridge" in definition:
                        raise Exception(f"Cannot bridge signals.")
                except Exception as e:
                    print(
                        f"CAN signal reception definition for '{sig}' in node '{node.name}' is invalid."
                    )
                    print(f"CAN RX Signal Error: {e}")
                    error = True
                    continue
        if error:
            self.failed = True
            raise Exception("Error processing node receivers, see previous errors...")

        for msg, definition in rx_msg_dict.items():
            if definition is not None:
                try:
                    RX_ITEM_SCHEMA.validate(definition)
                    validate_source_buses(definition)
                except Exception as e:
                    print(
                        f"CAN message reception definition for '{msg}' in node '{node.name}' is invalid."
                    )
                    print(f"CAN RX Message Error: {e}")
                    error = True
                    continue
        if error:
            self.failed = True
            raise Exception("Error processing node receivers, see previous errors...")

        for sig_name, definition in rx_sig_dict.items():
            if bus.name not in source_buses(definition):
                continue
            if sig_name not in bus.signals:
                print(
                    f"Node '{node.alias}' attempted to RX signal '{sig_name}' "
                    f"on bus {bus.name}, but that signal is not present on that bus"
                )
                self.failed = True
                continue

            rxed_sig = bus.signals[sig_name]
            rxed_msg = rxed_sig.message

            node.subscribe(bus.name, rxed_msg, (rxed_sig,))

        for msg_name, definition in rx_msg_dict.items():
            if bus.name not in source_buses(definition):
                continue
            if bus.name not in node.on_buses:
                print(
                    f"Node '{node.alias}' attempted to RX message '{msg_name}' "
                    f"on bus {bus.name}, but '{node.alias}' is not present on that bus"
                )
                self.failed = True
                continue

            if (
                msg_name not in bus.messages.keys()
                or bus.name not in bus.messages[msg_name].source_buses
            ):
                print(
                    f"Node '{node.alias}' attempted to RX message '{msg_name}' "
                    f"on bus {bus.name}, but that message is not present on that bus"
                )
                self.failed = True
                continue

            if rx_msg_dict[msg_name] is not None:
                if "node" in rx_msg_dict[msg_name]:
                    if node.duplicateNode is False:
                        Exception(
                            f"{msg_name} in file {rx_file} is for node {rx_msg_dict[msg_name]['node']}, however {node.alias} is not a duplicate node."
                        )
                    if rx_msg_dict[msg_name]["node"] is not node.offset:
                        continue

            msg = bus.messages[msg_name]
            unrecorded = (rx_msg_dict[msg_name] or {}).get("unrecorded", False)
            fields = () if unrecorded or msg.fault_message else msg.signal_objs.values()
            node.subscribe(bus.name, msg, fields)

        if bus.name in rx_all_buses:
            if bus.name not in node.on_buses:
                print(
                    f"Node '{node.alias}' attempted to RX all messages on bus '{bus.name}', but '{node.alias}' is not present on that bus"
                )
                self.failed = True
                return
            for msg in bus.messages.values():
                if bus.name not in msg.source_buses:
                    continue
                node.subscribe(bus.name, msg, msg.signal_objs.values())
