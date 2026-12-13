# Yamcan

Yamcan is the repository's CAN network compiler and artifact generator. It
reads the YAML network definition, validates buses, nodes, messages, signals,
discrete values, templates, and forwarding rules, then produces the artifacts
needed by firmware and host applications.

Yamcan is a code-generation tool, not a CAN transport or runtime. It does not
schedule messages, own a CAN driver, or implement the simulation dataflow. The
generated C and Rust code is consumed by the target application; the canonical
inputs remain under `network/definition/`.

## Inputs and outputs

The network definition contains:

- `buses/*.yaml` for physical and virtual buses, baud rates, and endianness.
- `data/components/<node>/` for node messages, signals, and receive/
  forwarding rules.
- `discrete_values.yaml` and `data/templates/` for shared signal and
  message definitions.

From those inputs Yamcan can generate:

- C headers and sources for message types, packing, unpacking, signal RX/TX,
  network constants, and temporary stubs.
- Optional Rust wrappers and generated decode, model, and fault modules.
- DBC files and per-bus load statistics.
- Filtered node manifests, including the UDS manifest used by this repository.
- A validated serialized network cache used to avoid reparsing the YAML for
  each downstream generation step.

Validation is part of generation. Duplicate YAML keys, invalid enum values,
missing message or signal references, invalid bus configuration, ambiguous
manifest filters, and excessive physical-bus utilization fail the build.

## Buck integration

Consumers normally use the macros in
[`defs.bzl`](defs.bzl), rather than invoking the Python implementation
directly:

- `build_network` parses and caches a network definition directory.
- `generate_code` creates node-specific C artifacts and libraries.
- `generate_resources` creates the generated artifact set, with optional Rust
  wrappers.
- `generate_c_library` and `generate_rust_library` expose generated artifacts
  to downstream targets.
- `generate_dbcs`, `generate_stats`, and `generate_manifest` create analysis
  and integration artifacts.

The repository-level network targets demonstrate the normal workflow:

```bash
buckle build //network:network
buckle build //network:dbc --out dbc/
buckle build //network:stats --out stats/
buckle build //network:manifest-uds --out manifest-uds.yaml
```

Firmware components and drive-stack applications use `generate_code` or the
lower-level generation macros in their `BUCK` files. When adding a CAN
message, update the YAML definition, then rebuild the affected target; do not
edit generated C/Rust files by hand.

## Repository boundary

Yamcan is reusable within the repository's build graph: it owns network
definition parsing, validation, and generation. Firmware drivers, Rig
scheduling, simulation bindings, and model behavior belong to their respective
layers and consume Yamcan's outputs.

## Transmitting messages

A generated `CAN_<sender>_<message>_S` in `YamcanNetwork.h` contains the
application fields of a message and is shared across its transmitting buses. Its `CANTX_<bus>_encode_<message>` function writes a
complete payload and calculates the configured checksum. Supply the rolling
counter for messages that define one. Rust exposes the same encoder through
the generated `tx` module. Its `encode` method returns a SocketCAN data
frame with the wire ID, extended-ID flag when applicable, DLC and bytes.

## Embedded RX decode modes

CAN RX dispatches each frame by bus and message ID to the generated unpacker.
The unpacker checks any configured counter and checksum before updating the
accepted message and its timestamp. Each duplicate sender has its own entry.

Set `YAMCAN_RX_DECODE_MODE` in the target’s `YamcanConfig.h`. Codegen emits both modes.
Embedded nodes select lazy and drive-stack selects eager.

| Mode | When decoding happens | Tradeoff |
| --- | --- | --- |
| `YAMCAN_RX_DECODE_EAGER` | The unpacker decodes subscribed fields when it accepts a frame. | Repeated reads are cheap. Storing a few small decoded fields can use less RAM than retaining the full payload. |
| `YAMCAN_RX_DECODE_LAZY` | The unpacker retains the payload and getters decode fields on demand. | Reception does less work. A packed payload can use less RAM than its decoded fields, but each read repeats the conversion. |

In both modes, counter and checksum getters expose the last attempted value,
and signals shared by multiple messages retain the latest accepted writer’s value.

## Message getters and typed decode macros

Include `YamcanRx.h`. Use `CANRX_get_signal(bus, signal, &value)` for one
field and `CANRX_get_message(bus, message, &values)` for several fields from
the same frame. The typed message contains the application fields subscribed
by this controller. For duplicate senders, pass the sender index as the last
argument.

```c
CANRX_VEH_BMSW_criticalData_S worker;
if (CANRX_get_messageDuplicate(VEH, BMSW_criticalData, &worker, worker_id) == CANRX_MESSAGE_VALID)
{
    // worker.BMSW_voltageMin and worker.BMSW_voltageMax come from the same frame.
}
```

A message getter snapshots data and health in one critical section. Eager
copies the typed struct. Lazy copies the payload and decodes the subscribed
fields afterward. A lazy single-signal getter copies only the bytes spanning
that field. An eager single-signal getter uses an atomic load for a naturally
aligned, lock-free scalar and checks freshness separately. Other eager scalar
reads use a critical section.

Both modes use the same private typed decode macros in
`MessageUnpack_generated.c`. Each macro takes a byte array and bit position,
extracts the field in wire byte order, applies sign extension when needed,
then applies scale and offset and returns the signal’s C type.
