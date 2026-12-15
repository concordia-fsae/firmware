from argparse import ArgumentParser, Namespace
from os import makedirs, path
from pathlib import Path
from typing import Iterator, Tuple
import sys

from mako.lookup import TemplateLookup
import yaml

from classes.Can import CanBus
from c_codegen import CCodegen
from codegen import Codegen
from can_network import ResolvedNetwork
from network_loader import NetworkLoader
from rust_codegen import RustCodegen


def generate_dbcs(
    mako_lookup: TemplateLookup, network: ResolvedNetwork, bus: CanBus, output_dir: Path
):
    dbc_dir = output_dir

    context = Codegen.dbc_context(bus, network.discrete_values)
    dbc = mako_lookup.get_template(context.name).render(**context.values)
    if not isinstance(dbc, str):
        print("Error when trying to render DBCs: Result of rendering was not a string")
        return

    makedirs(dbc_dir, exist_ok=True)
    with open(dbc_dir.joinpath(f"{bus.name}.dbc"), "w") as dbc_handle:
        dbc_handle.write(dbc)


def codegen(
    mako_lookup: TemplateLookup,
    network: ResolvedNetwork,
    nodes: Iterator[Tuple[str, Path]],
    rust_codegen: bool = False,
):
    for node_name, output_dir in nodes:
        if node_name not in network.nodes:
            raise Exception(f"Error: Node not defined for node '{node_name}'")

        context = Codegen(network, node_name)
        templates = list(CCodegen(context).templates(rust_codegen))
        if rust_codegen:
            templates.extend(RustCodegen(context).templates())

        for template in templates:
            rendered = mako_lookup.get_template(template.name).render(**template.values)
            if not isinstance(rendered, str):
                print(
                    f"Error when trying to render '{template.name}': Result of rendering was not a string"
                )
                return

            makedirs(output_dir, exist_ok=True)
            with open(
                output_dir.joinpath(template.name.removesuffix(".mako")), "w"
            ) as fd:
                fd.write(rendered)


def parse_args() -> Namespace:
    parser = ArgumentParser()

    parser.add_argument(
        "--data-dir",
        dest="definition_dir",
        type=Path,
        help="Path to the network definition directory",
    )

    parser.add_argument(
        "--output-dir",
        dest="output_dir",
        type=Path,
        help="Directory where generated DBC files will be placed",
    )

    parser.add_argument(
        "--node",
        "-n",
        dest="node",
        action="append",
        type=str,
        help="Node to generate code for. Must be accompanied by a `--codegen-dir` argument",
    )

    parser.add_argument(
        "--codegen-dir",
        "-c",
        dest="codegen_dir",
        action="append",
        type=Path,
        help="Directory in which to store generated files for the preceding `--node` argument",
    )

    parser.add_argument(
        "--build",
        "-b",
        dest="build",
        action="store_true",
        help="Process YAMCAN files and create network data. Use with a '--cache-dir' argument to cache network for later usage with code generation.",
    )

    parser.add_argument(
        "--gen-dbc",
        dest="dbc",
        action="store_true",
        help="Generate DBC files.",
    )

    parser.add_argument(
        "--gen-stats",
        dest="stats",
        action="store_true",
        help="Generate stats files.",
    )

    parser.add_argument(
        "--cache-dir",
        type=Path,
        dest="cache_dir",
        action="store",
        help="Directory where generated network files will be placed",
    )

    parser.add_argument(
        "--rust-codegen",
        dest="rust_codegen",
        action="store_true",
        help="Generate additional code for can-bridge integration.",
    )

    parser.add_argument(
        "--manifest-output",
        dest="manifest",
        type=str,
        action="store",
        help="Generate network manifest.",
    )

    parser.add_argument(
        "--manifest-bus",
        dest="manifest_bus",
        type=str,
        action="store",
        help="Bus to generate the network manifest for.",
    )

    parser.add_argument(
        "--manifest-filter",
        dest="filters",
        action="append",
        type=str,
        help="Name of a message (or substring of the name) to include in the node manifest.",
    )
    parser.add_argument(
        "--ignore-node",
        dest="ignore_nodes",
        action="append",
        type=str,
        help="Name of the node to ignore from the manifest file.",
    )

    args = parser.parse_args()

    if (args.codegen_dir and not args.node) or (not args.codegen_dir and args.node):
        raise Exception(
            "You must either provide both a node and codegen directory, or neither"
        )
    elif (args.codegen_dir and args.node) and (len(args.codegen_dir) != len(args.node)):
        raise Exception(
            "You must provide the same number of nodes and codegen directories"
        )

    return args


def calculate_bus_load(bus, output_dir):
    total_bits_per_s = 0
    total_messages_per_s = 0
    total_unscheduled_bits = 0
    total_unscheduled_messages = 0
    total_messages = 0

    makedirs(output_dir, exist_ok=True)
    output = [open(str(output_dir) + f"/{bus.name}-stats.txt", "w"), sys.stdout]

    for _, message in bus.messages.items():
        # SOF(1), RTR(1), IDE(1), DLC(4), CRC(15)
        # DEL(1), ACK(1), DEL(1), EOF(7), ITM(11)
        if bus.name not in message.source_buses:
            continue

        bit_length = 43
        bit_length += message.length_bytes * 8
        bit_length += 11 if message.id <= 0x7FF else 29

        if message.unscheduled:
            total_unscheduled_bits += bit_length
            total_unscheduled_messages += 1
            continue
        total_messages += 1
        messages_per_s = 1000 / message.cycle_time_ms

        total_bits_per_s += bit_length * messages_per_s
        total_messages_per_s += messages_per_s

    usage = 0 if bus.interface_type == "virtual" else total_bits_per_s / bus.baudrate
    for out in output:
        if bus.interface_type == "virtual":
            print(
                f"CAN Bus Statistics for '{bus.name.upper()}'; Interface Type: virtual; Usage: n/a",
                file=out,
            )
        else:
            print(
                f"CAN Bus Statistics for '{bus.name.upper()}'; Baudrate: {bus.baudrate}; Usage: {usage * 100}%",
                file=out,
            )
        print(
            f"Total Bits Transmitted/s: {int(total_bits_per_s)}; Total Messages Transmitted/s: {int(total_messages_per_s)}",
            file=out,
        )
        if total_unscheduled_messages > 0:
            print(
                f"Total Bits Unscheduled: {int(total_unscheduled_bits)}; Total Messages Unscheduled: {int(total_unscheduled_messages)}",
                file=out,
            )
        print(
            f"Total Nodes: {len(bus.nodes)}; Count Messages: {total_messages}", file=out
        )

    if bus.interface_type != "virtual" and usage > 0.8:
        print(f"Warning: CANBus '{bus.name.upper()}' has high bus load")
    if bus.interface_type != "virtual" and usage > 1:
        raise Exception(f"CAN Bus '{bus.name.upper()}' has total bus usage of {usage}")


def generate_manifest(
    network: ResolvedNetwork,
    bus: str,
    manifest: str,
    filters: list[str],
    ignore_nodes: list[str],
):
    nodes: dict[str, dict[str, int]] = {}

    # ---- preprocess filters ----
    # specific: "node:filter" or "node:filter=alt"
    # general:  "filter" or "filter=alt"
    specific: dict[str, list[tuple[str, str | None]]] = {}
    general: list[tuple[str, str | None]] = []

    def parse(tok: str) -> tuple[str | None, str, str | None]:
        node = None
        filt = tok
        if ":" in tok:
            node, filt = tok.split(":", 1)
        alt = None
        if "=" in filt:
            filt, alt = filt.split("=", 1)
        return node, filt, alt

    for tok in filters:
        node, filt, alt = parse(tok)
        if node is None:
            general.append((filt, alt))
        else:
            specific.setdefault(node, []).append((filt, alt))

    def add_mapping(node_alias: str, filt: str, out_name: str, msg_id: int):
        if node_alias not in nodes:
            nodes[node_alias] = {}

        # Ignore exact duplicate inserts (can happen when same filter is applied twice)
        if out_name in nodes[node_alias]:
            if nodes[node_alias][out_name] == msg_id:
                return

            print(
                f"Signal filter '{filt}' has multiple matches in node '{node_alias}'."
            )
            print("Consider using a 'node:filter=alt' format.")
            exit(1)

        nodes[node_alias][out_name] = msg_id

    def apply_filter_list(
        node_alias: str,
        messages: dict[str, object],
        flist: list[tuple[str, str | None]],
        *,
        fatal_on_ambiguous: bool,
    ):
        # Apply per-filter so ambiguity can be resolved correctly
        for filt, alt in flist:
            matches = [(msg, defs) for msg, defs in messages.items() if filt in msg]
            if not matches:
                continue

            if len(matches) == 1:
                chosen_msg, chosen_defs = matches[0]
            else:
                # Prefer exact match when multiple substring matches exist
                exact = [(msg, defs) for msg, defs in matches if msg == filt]
                if len(exact) == 1:
                    chosen_msg, chosen_defs = exact[0]
                else:
                    if fatal_on_ambiguous:
                        print(
                            f"Signal filter '{filt}' has multiple matches in node '{node_alias}'."
                        )
                        print("Consider using a 'node:filter=alt' format.")
                        exit(1)
                    # Generic filter is ambiguous for this node: skip it.
                    continue

            out_name = alt or filt
            add_mapping(node_alias, filt, out_name, chosen_defs.id)

    # ---- build manifest ----
    for can_node_name, node_def in network.nodes.items():
        if can_node_name in ignore_nodes:
            continue

        node_alias = node_def.alias
        messages = {**node_def.messages, **node_def.received_msgs}

        # Collect node-specific filters (avoid double-adding when name == alias)
        spec_list: list[tuple[str, str | None]] = []
        spec_list.extend(specific.get(can_node_name, []))
        if node_alias != can_node_name:
            spec_list.extend(specific.get(node_alias, []))

        # Apply node-specific filters first (fatal if ambiguous)
        if spec_list:
            apply_filter_list(node_alias, messages, spec_list, fatal_on_ambiguous=True)

        # Apply general filters (non-fatal if ambiguous)
        apply_filter_list(node_alias, messages, general, fatal_on_ambiguous=False)

    with open(manifest, "w") as fd:
        yaml.dump({"nodes": nodes}, fd, default_flow_style=False)


def main():
    """Main function"""
    # parse arguments
    args = parse_args()
    lookup = TemplateLookup(
        directories=[path.dirname(__file__) + "/templates"],
        strict_undefined=True,
    )

    if args.build:
        if args.definition_dir is None:
            raise ValueError("--build requires --data-dir")
        print("Parsing network...")
        network = NetworkLoader.load(args.definition_dir)
        if args.cache_dir:
            network.save(args.cache_dir)
    elif args.cache_dir:
        network = ResolvedNetwork.load(args.cache_dir)
    else:
        if args.manifest or args.output_dir or args.node:
            raise ValueError("Generation requires --build or --cache-dir")
        return

    if args.manifest:
        if not args.filters:
            print("No manifest filters specified!")
            exit(1)
        generate_manifest(
            network,
            args.manifest_bus,
            args.manifest,
            args.filters,
            args.ignore_nodes or [],
        )

    if args.output_dir:
        for bus in network.buses.values():
            if (not args.dbc and not args.stats) or args.stats:
                calculate_bus_load(bus, args.output_dir)
            if (not args.dbc and not args.stats) or args.dbc:
                generate_dbcs(lookup, network, bus, args.output_dir)

    if args.node:
        codegen(lookup, network, zip(args.node, args.codegen_dir), args.rust_codegen)


if __name__ == "__main__":
    main()
