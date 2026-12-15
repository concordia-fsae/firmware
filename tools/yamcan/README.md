# Yamcan

Yamcan is the repository's CAN network compiler and artifact generator. It
reads the YAML network definition, validates buses, nodes, messages, signals,
discrete values, templates, and forwarding rules, then produces the artifacts
needed by firmware and host applications.

Firmware uses the generated TX scheduler to track periods, counters and retries.
The application supplies its clock, when to run the scheduler and the CAN
transport. The canonical network inputs live under `network/definition/`.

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

Consumers use the macros in [`defs.bzl`](defs.bzl). Buck invokes
`//tools/yamcan:yamcan`, the Rust host executable.

- `build_network` resolves the network definitions into a JSON file.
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

The Rust generator lives in `generator/rust`. Use `--resolved-network PATH`
to read a resolved network or to write one when building from definitions.

```bash
yamcan --build --data-dir network/definition --resolved-network ResolvedNetwork.json
yamcan --resolved-network ResolvedNetwork.json --node bmsb --codegen-dir generated/
```

The Python reference in `generator/python` exports a comparable JSON snapshot
with `--build --data-dir network/definition --resolved-network-output PATH`.

## Repository boundary

Yamcan is reusable within the repository's build graph: it owns network
definition parsing, validation, and generation. Firmware drivers, Rig
scheduling, simulation bindings, and model behavior belong to their respective
layers and consume Yamcan's outputs.

## Transmitting messages

Each `CAN_<sender>_<message>_S` in `YamcanNetwork.h` holds application values.
`CANTX_<bus>_encode_<message>` encodes them into a `CAN_frame_S` with the
bus, numeric identifier, DLC, RTR flag, and payload. Supply the rolling counter when the message
defines one. The encoder calculates the configured checksum. Firmware can
send the result directly with `HW_CAN_sendMsg(&frame)` or queue a configured injection with
`CANTX_inject(&frame)`. Injection returns false for a busy slot or a frame that
does not match the configured bus, ID, DLC, and data-frame format.

In Rust, `tx::<Message>::encode` calls the same encoder and wraps its output
in a `Message` carrying the generated destination bus. Pass it to `yamcan.send(message)`.
Use `encode_frame` when you need the C-compatible `CanFrame` directly.
Configure each logical bus with an interface name and socket mode, and open the bindings with the SocketCAN backend.

```rust
use yamcan::{Bus, SocketBinding, SocketBindings, SocketMode, Yamcan, YamcanSocketcan};

let bindings = SocketBindings::from([
    (Bus::Veh, SocketBinding::new("can0")),
    (Bus::VcanVeh, SocketBinding::new("vcan0").with_mode(SocketMode::TransmitOnly)),
]);
let backends = YamcanSocketcan::open_bindings(&bindings)?;
let receiver = backends.into_iter().try_fold(Yamcan::new()?, Yamcan::add_backend)?;
let message: yamcan::RxMessage = receiver.recv()?;
```

Each backend serves one logical bus. Yamcan polls the receive backends and sends
outgoing messages through their destination bus backend. Applications choose
which buses to route with `Network::get_routes().for_buses(buses)`.
`get_routed_messages(&received)` returns the messages to send with their original
wire bytes and flags, or `None` if no route matches. Match the received message enum
to access typed values.
Each message owns its original wire frame, including the logical bus and receive timestamp.
Use `bus()`, `arbitration_id()`, `raw_id()`, and `timestamp()` for logging.
`is_extended()`, `is_remote()`, and `is_error()` expose the frame flags.
`payload()` returns the data bytes and is empty for remote requests, while `dlc()` retains their requested length.
Event loops can register the receiver for readability and use the same `recv` method
with `set_nonblocking(true)`. An empty queue then returns `WouldBlock`. `ReceiveFilter::Configured` uses each bus’s generated receive IDs for kernel filtering.
The CAN bridge opens every explicit binding with `SocketMode::Receive(ReceiveFilter::All)`
so it can log unrecognized traffic on every bound bus, including forwarding destinations.
Other applications can use `SocketMode::TransmitOnly` for send-only bindings. Yamcan polls
only the receive sockets. Unknown IDs, invalid payloads, and non-data frames delivered to
the socket yield `RxMessage::Unhandled(frame)`.
STM32 and SocketCAN select extended format for IDs above 0x7ff at submission.

For scheduled firmware sends, define `tx_<signal>()` to supply each value.
Firmware binds `YAMCAN_TX_SUBMIT` to `HW_CAN_sendMsg` in `YamcanConfig.h`.
Each tick, CANIO calls `CANTX_step(bus, now_ms)` until it returns false for that bus.
Each true result means the transport accepted one frame. False means the bus is idle or busy.
Omit the binding for a target that only uses the stateless encoders.
The scheduler advances a pending entry when the transport accepts it. A busy
mailbox retains an injected command and retries a forwarded frame using the
latest received payload. ISO-TP submits its own frames immediately.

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

Include `YamcanRxStore.h` for retained data, or `YamcanRx.h` for both store access and frame unpacking. Use `CANRX_get_signal(bus, signal, &value)` for one
field and `CANRX_get_message(bus, message, &values)` for several fields from
the same frame. The typed message contains the application fields subscribed
by this controller. For duplicate senders, pass the sender index as the last
argument.

```c
CANRX_VEH_BMSW_criticalData_values_S worker;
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

For individual frames, include `YamcanUnpack.h`. `CANRX_<bus>_identify(id)` returns the subscribed
message kind. The per-message `unpack` functions accept a complete payload.
Use `decodeFrame` to check the DLC and checksum before unpacking the bytes
into a caller-owned `*_values_S` containing the receiver’s subscribed fields.
Message getters write the last accepted `*_values_S`, including its validation
fields, and return message health. Include `YamcanRx.h` to use the store getters.

`CANRX_storeFrame(&message)` uses the receiving bus and ID in `CAN_frame_S` to update
the embedded store, including counter history and freshness. Both paths accept
classic CAN payloads with at least the defined message length and use the same
field conversions and checksum calculation.

Rust applications decode a fixed message type with `Message::try_from(&frame)`.
At ingress, `receiver.recv()` calls `RxMessage::from(frame)`, which matches the bus and CAN ID and decodes
directly into the corresponding variant, such as
`RxMessage::VehVCFRONTGpsDate(values, frame)`. To inspect the configured
signals before decoding, call `Network::signals_for(&frame)` on the received data message. A generated signal
converts to `SignalMeasurement` with `.into()`, retaining its value kind, signal ID
and unit. Discrete signals also expose their label when recognized. On an unknown
ID or a decode failure, the application can log the original frame.
For invalid lengths or checksums, `try_from` returns a decode error and `RxMessage::from` returns `Unhandled(frame)`. Counter
continuity is a stream property checked by the embedded store. Call
`store::store(&can_frame)` under the application's store synchronization
when later reads through embedded signal getters are required.

Private typed decode macros take a byte array and bit position, extract each
field in wire byte order, sign-extend signed fields, and apply scale and
offset to produce the signal’s C type.
