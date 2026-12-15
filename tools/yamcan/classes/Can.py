import copy
from collections.abc import Mapping
from dataclasses import dataclass
from decimal import Decimal, ROUND_CEILING, ROUND_FLOOR
from math import ceil, log
from typing import Iterable, Iterator, List, NamedTuple, Optional, Set, Tuple
from schema import Schema, Or, Optional as SchemaOptional, And
from zlib import crc32

from .Types import *

NATREP_SCHEMA = Schema(
    {
        SchemaOptional("endianness"): str,
        SchemaOptional("bitWidth"): int,
        SchemaOptional("resolution"): Or(int, float),
        SchemaOptional("range"): {
            "min": Or(int, float),
            "max": Or(int, float),
        },
        SchemaOptional("signedness"): str,
    }
)


def get_if_exists(src: dict, key: str, conversion_type: type, default, **kwargs):
    """
    Get a key from the source and convert to the desired type
    if the key exists in the source, otherwise return the default
    """
    if key not in src:
        return default

    if "extra_params" in kwargs:
        return conversion_type(src[key], kwargs["extra_params"])
    return conversion_type(src[key])


def _ceil_to_int(value) -> int:
    return int(Decimal(str(value)).to_integral_value(rounding=ROUND_CEILING))


def _floor_to_int(value) -> int:
    return int(Decimal(str(value)).to_integral_value(rounding=ROUND_FLOOR))


def _unsigned_bit_width_for_value(max_value) -> int:
    max_int = max(0, _ceil_to_int(max_value))
    return max(1, max_int.bit_length())


def _signed_bit_width_for_range(min_value, max_value) -> int:
    min_int = _floor_to_int(min_value)
    max_int = _ceil_to_int(max_value)
    bit_width = 2

    while min_int < -(1 << (bit_width - 1)) or max_int > (1 << (bit_width - 1)) - 1:
        bit_width += 1

    return bit_width


class CanObject:
    """
    CAN Object base class
    Contains common methods and data to be inherited by other CAN classes
    """

    def __init__(self):
        pass


class DiscreteValues:
    """Discrete value tables scoped to a loaded network."""

    def __repr__(self):
        return str(dict(self))

    def __iter__(self):
        for attr, value in self.__dict__.items():
            yield attr, value


class WireByteWindow(NamedTuple):
    offset: int
    shift: int
    length: int


@dataclass(frozen=True, slots=True)
class WireField:
    """Resolved numeric layout of a signal in a CAN payload."""

    start_bit: int
    bit_width: int
    endianness: Endianess
    signedness: Signedness
    scale: float
    offset: float
    minimum: float
    maximum: float

    @property
    def raw_mask(self) -> int:
        return (1 << self.bit_width) - 1

    @property
    def byte_window(self) -> WireByteWindow:
        offset, shift = divmod(self.start_bit, 8)
        return WireByteWindow(offset, shift, (shift + self.bit_width + 7) // 8)


class NativeRepresentation:
    """
    Takes in a dictionary parsed from YAML
    """

    def __init__(self, signal_def=dict()):
        NATREP_SCHEMA.validate(signal_def)
        if "endianness" in signal_def:
            try:
                Endianess[signal_def["endianness"]]
            except:
                raise Exception(
                    f"Invalid endianness '{signal_def['endianness']}. Endianness can be any of { [ e.name for e in Endianess ] }.'"
                )
        if "signedness" in signal_def:
            try:
                Signedness[signal_def["signedness"]]
            except:
                raise Exception(
                    f"Invalid signedness '{signal_def['signedness']}. Signedness can be any of { [ e.name for e in Signedness ] }."
                )

        self.bit_width = get_if_exists(signal_def, "bitWidth", int, None)
        self.range_was_provided = "range" in signal_def
        self.range = get_if_exists(signal_def, "range", Range, None)
        if "signedness" in signal_def:
            self.signedness = Signedness[signal_def["signedness"]]
        else:
            self.signedness = Signedness.unsigned
        if "endianness" in signal_def:
            self.endianness = Endianess[signal_def["endianness"]]
        else:
            self.endianness = Endianess.little
        self.resolution = get_if_exists(signal_def, "resolution", float, None)

        if self.bit_width is not None and (self.bit_width < 1 or self.bit_width > 64):
            raise Exception(
                f"Native representation bit width must be between 1 and 64 bits"
            )
        elif (
            self.bit_width
            and self.range
            and self.resolution
            and self.signedness == Signedness.unsigned
            and (
                Decimal(2**self.bit_width - 1)
                < (
                    (Decimal(str(self.range.max)) - Decimal(str(self.range.min)))
                    / Decimal(str(self.resolution))
                )
            )
        ):
            raise Exception(
                f"Native representation bit width cannot store the range in the provided resolution"
            )


class SnaParams:
    """Parameters describing SNA behavior for a signal"""

    def __init__(self, sna_params=None, signal_name=""):
        sna_params = {} if sna_params is None else sna_params
        if sna_params:
            self.signal_name = signal_name
            self.sna_type = get_if_exists(sna_params, "type", SnaType, SnaType.auto)
            self.value = (
                get_if_exists(sna_params, "value", int, None)
                if self.sna_type == SnaType.auto
                else None
            )

            if self.sna_type == SnaType.auto and "value" in sna_params:
                print(
                    f"Signal {self.signal_name} has an SNA value defined "
                    "when the SNA type is 'auto'"
                )
        else:
            self.sna_type = SnaType.auto
            self.value = None


class CanSignal(CanObject):
    """
    CanSignal class
    Defines a CAN signal to be placed into a CAN message
    """

    def __init__(
        self,
        name: str,
        signal_def: dict,
        discrete_values: DiscreteValues,
    ):
        self.name = name
        self.continuous = Continuous(
            get_if_exists(signal_def, "continuous", bool, Continuous.discrete)
        )
        self.description = get_if_exists(signal_def, "description", str, None)
        self.dv = get_if_exists(signal_def, "discreteValues", str, "")
        if self.dv != "" and not any([self.dv in key for key, _ in discrete_values]):
            raise Exception(f"Invalid discrete value '{self.dv}' in signal '{name}'")
        self.discrete_values = getattr(discrete_values, self.dv, None)
        try:
            self.native_representation = get_if_exists(
                signal_def,
                "nativeRepresentation",
                NativeRepresentation,
                None,
            )
        except Exception as e:
            print(f"Invalid native representation in signal '{name}'.")
            print(f"Native Representation Schema Error: {e}")
            raise e
        self.sna_params = get_if_exists(
            signal_def, "sna", SnaParams, SnaParams(), extra_params=self.name
        )
        try:
            self.unit = get_if_exists(signal_def, "unit", Units, Units.none)
        except Exception as e:
            raise Exception(
                f"Exception {e}: Unknown unit type for signal {self.name}"
            ) from e

        self.validation_role = get_if_exists(
            signal_def, "validationRole", ValidationRole, ValidationRole.none
        )

        # these will be set when building the message
        self.message_ref: Optional[CanMessage] = None
        self.start_bit = 0
        self.receivers = []

        self.offset = 0
        self.scale = 1
        self.datatype: Optional[CType] = None

        # check validity
        self.is_valid = False
        self._check_valid()

        if self.is_valid:
            self.calc_signal_params()

        self._check_val_roles()

    @property
    def message(self) -> "CanMessage":
        if self.message_ref is None:
            raise ValueError(f"Signal '{self.name}' is not assigned to a message")
        return self.message_ref

    def crc32(self):
        crc = crc32(self.name.encode())
        crc = crc32(self.start_bit.to_bytes(4, "little"), crc)
        crc = crc32(self.native_representation.bit_width.to_bytes(4, "little"), crc)
        crc = crc32(self.native_representation.signedness.value.encode(), crc)
        crc = crc32(self.native_representation.signedness.value.encode(), crc)
        crc = crc32(
            self.native_representation.endianness.value.to_bytes(4, "little"), crc
        )
        crc = crc32(self.unit.value.encode(), crc)
        crc = crc32(str(self.scale).encode(), crc)
        crc = crc32(str(self.offset).encode(), crc)
        return crc

    def __repr__(self):
        return (
            f"\nCAN Signal: {self.name}, "
            f"Description: {self.description}, "
            f"bitWidth: {self.native_representation.bit_width or 'TBD'}, "
            f"offset: {self.offset}, "
            f"scale: {self.scale}, "
            f"startBit: {self.start_bit}, "
            f"unit: {self.unit.value}"
        )

    def _check_valid(self):
        valid = True
        nat_rep = self.native_representation
        dv = self.discrete_values
        name = self.name

        if not nat_rep and not dv:
            print(
                f"Signal {name} has neither a nativeRepresentation key nor a "
                "discreteValues key defined. One of these must be defined"
            )
            valid = False
        elif dv == "":
            print(f"Signal {name} has a mistake in its discreteValues")
            valid = False
        elif nat_rep:
            if self.continuous == Continuous.continuous:
                if self.unit is None:
                    print(f"Signal {name} is continuous but has no unit defined")
                    valid = False
                if nat_rep.range is None and not (
                    nat_rep.bit_width and nat_rep.resolution
                ):
                    print(
                        f"Signal {name} is continuous but has no range defined and cannot infer one from bitWidth and resolution"
                    )
                    valid = False
                elif nat_rep.range is not None and not nat_rep.range.is_valid:
                    # error for this printed from Range class
                    valid = False
            elif dv:
                self.unit = Units.none

            nat_rep_invalid = not nat_rep.bit_width and (
                not nat_rep.range or not nat_rep.range.is_valid
            )

            if nat_rep_invalid and not dv:
                print(
                    f"Signal '{name}' does not have a range or "
                    "discreteValues defined. Please add one of these"
                )
                valid = False

            if nat_rep.bit_width and dv:
                print(
                    f"Signal '{name}' has both bitWidth and discreteValues defined. "
                    "These are mutually exclusive"
                )
                valid = False

            if dv and nat_rep.range:
                print(
                    f"Signal '{name}' has both a range and discreteValues defined. "
                    "These are mutually exclusive"
                )
                valid = False

        self.is_valid = valid

    def _check_val_roles(self):
        if self.validation_role == ValidationRole.counter:
            assert self.native_representation, "Expected signal to have a nativeRepresentation by now, but it is still None"
            assert self.native_representation.bit_width, "Expected bit width to have been calculated by this point, but it is still None"
            if self.native_representation.bit_width > 8:
                print(
                    f"Signal '{self.name}' is marked as a counter signal, but its bit width exceeds 8. We currently only support 8 bit wide counter signals."
                )
                self.is_valid = False

    def _datatype_bit_width(self) -> int:
        assert (
            self.native_representation
        ), "native_representation was not defined somehow"
        assert self.native_representation.bit_width, "bit_width was not defined somehow"

        nat_rep = self.native_representation
        if self.continuous == Continuous.continuous:
            return nat_rep.bit_width

        if not nat_rep.range or not nat_rep.range_was_provided:
            return nat_rep.bit_width

        if nat_rep.signedness == Signedness.signed or nat_rep.range.min < 0:
            physical_width = _signed_bit_width_for_range(
                nat_rep.range.min, nat_rep.range.max
            )
        else:
            physical_width = _unsigned_bit_width_for_value(nat_rep.range.max)

        return max(nat_rep.bit_width, physical_width)

    def _datatype_is_signed(self) -> bool:
        assert (
            self.native_representation
        ), "native_representation was not defined somehow"

        nat_rep = self.native_representation
        return nat_rep.signedness == Signedness.signed or (
            self.continuous == Continuous.discrete
            and nat_rep.range is not None
            and nat_rep.range_was_provided
            and nat_rep.range.min < 0
        )

    def is_boolean(self) -> bool:
        return self.datatype == CType._bool

    def should_clamp_pack_input(self) -> bool:
        assert (
            self.native_representation
        ), "native_representation was not defined somehow"

        nat_rep = self.native_representation
        if not nat_rep.range or not nat_rep.range_was_provided:
            return False

        if self.is_boolean() or self.discrete_values:
            return False

        if (
            self.continuous == Continuous.discrete
            and nat_rep.signedness == Signedness.unsigned
            and nat_rep.range.min == 0
            and Decimal(str(self.scale)) == Decimal(1)
        ):
            encoded_max = Decimal((1 << nat_rep.bit_width) - 1)
            if Decimal(str(nat_rep.range.max)) >= encoded_max:
                return False

        return True

    def calc_signal_params(self):
        """
        calculate parameters of the signal (bit_width, scale, offset, etc.)

        marks the signal as invalid on errors, and returns early
        """
        if self.native_representation and self.discrete_values:
            print(
                f"Signal '{self.name}' has both discreteValues and nativeRepresentation defined, when only one of the two should be used at a time."
            )
            self.is_valid = False
            return

        # handle case where discreteValues is provided
        if dv := self.discrete_values:
            self.native_representation = NativeRepresentation()
            nat_rep = self.native_representation
            nat_rep.bit_width = dv.bit_width
            nat_rep.range = Range({"min": dv.min_val, "max": dv.max_val})
            if not nat_rep.range.is_valid:
                print(
                    f"Signal '{self.name}' uses discrete value table '{dv}' which has an invalid range"
                )
                self.is_valid = False
        # handle case where nativeRepresentation is provided
        elif nat_rep := self.native_representation:
            if nat_rep.range:
                if not nat_rep.range.is_valid:
                    print(f"Signal '{self.name}' has an invalid range")
                    self.is_valid = False
                    return

                if nat_rep.signedness == Signedness.unsigned:
                    self.offset = nat_rep.range.min
                    sig_range = nat_rep.range.max - nat_rep.range.min
                elif nat_rep.signedness == Signedness.signed:
                    self.offset = 0
                    sig_range = 2 * max(nat_rep.range.max, nat_rep.range.min)

                if nat_rep.resolution:
                    self.scale = nat_rep.resolution
                else:
                    if nat_rep.bit_width:
                        self.scale = sig_range / (2**nat_rep.bit_width)
                    else:
                        nat_rep.resolution = 1
                        assert sig_range, "Signal range was not defined somehow"
                        nat_rep.bit_width = ceil(log(sig_range / nat_rep.resolution, 2))
            elif nat_rep.bit_width:
                nat_rep.resolution = nat_rep.resolution or 1.0
                if nat_rep.signedness == Signedness.unsigned:
                    nat_rep.range = Range(
                        {
                            "min": 0,
                            "max": (2**nat_rep.bit_width) * nat_rep.resolution,
                        }
                    )
                else:
                    half_range = (2 ** (nat_rep.bit_width - 1)) * nat_rep.resolution
                    nat_rep.range = Range({"min": -half_range, "max": half_range})
        else:
            nat_rep = NativeRepresentation()
            nat_rep.bit_width = 1
            nat_rep.resolution = 1
            nat_rep.range = Range({"min": 0, "max": 1})

        assert (
            self.native_representation
        ), "native_representation was not defined somehow"
        assert self.native_representation.bit_width, "bit_width was not defined somehow"
        self.datatype = CType.from_val(
            self._datatype_bit_width(),
            self._datatype_is_signed(),
            self.continuous == Continuous.continuous,
        )

    @property
    def wire_field(self) -> WireField:
        rep = self.native_representation
        if rep is None or rep.bit_width is None or rep.range is None:
            raise ValueError(
                f"Signal '{self.name}' has an unresolved wire representation"
            )
        return WireField(
            start_bit=self.start_bit,
            bit_width=rep.bit_width,
            endianness=rep.endianness,
            signedness=rep.signedness,
            scale=self.scale,
            offset=self.offset,
            minimum=rep.range.min,
            maximum=rep.range.max,
        )

    @property
    def value_type(self) -> CType:
        if self.datatype is None:
            raise ValueError(f"Signal '{self.name}' has an unresolved value type")
        return self.datatype

    @property
    def c_type(self):
        if self.discrete_values:
            return f"CAN_{self.discrete_values.name}_E"
        return self.value_type.value

    def get_name_nodeless(self):
        return "_".join(self.name.split("_")[1:])


@dataclass(frozen=True, slots=True)
class MessageChecksum:
    field: WireField
    seed: int
    payload_mask: int
    payload_length: int

    @property
    def payload_byte_masks(self) -> bytes:
        return self.payload_mask.to_bytes(self.payload_length, "little")


class CanMessage(CanObject):
    """CAN Message Class"""

    @property
    def arbitration_id(self) -> int:
        if self.id is None:
            raise ValueError(f"Message '{self.name}' has an unresolved ID")
        return self.id

    @property
    def payload_length(self) -> int:
        if self.length_bytes is None:
            raise ValueError(f"Message '{self.name}' has an unresolved length")
        return self.length_bytes

    @property
    def receive_timeout_ms(self) -> int:
        if self.timeout_period_ms is None:
            raise ValueError(f"Message '{self.name}' has an unresolved timeout")
        return self.timeout_period_ms

    @property
    def forward_source_bus(self) -> str:
        if self.origin_bus is None:
            raise ValueError(f"Forwarded message '{self.name}' has no source bus")
        return self.origin_bus

    @property
    def checksum(self) -> MessageChecksum | None:
        signal = self.checksum_sig
        if signal is None:
            return None
        length = self.payload_length
        field = signal.wire_field
        payload_mask = ((1 << (8 * length)) - 1) & ~(field.raw_mask << field.start_bit)
        return MessageChecksum(field, self.crc, payload_mask, length)

    @property
    def sender(self) -> "CanNode":
        if self.node_ref is None:
            raise ValueError(f"Message '{self.name}' is not assigned to a sender")
        return self.node_ref

    def tx_id_name(self):
        # A forwarding node can transmit frames from several duplicate senders.
        return self.name if self.from_bridge else self.rx_name()

    def rx_name(self, name=None):
        name = self.name if name is None else name
        if self.node_ref.duplicateNode:
            return self.node_ref.name.upper() + "_" + name.split("_", 1)[1]
        return name

    def __init__(self, node: "CanNode", name: str, msg_def: dict):
        self.name = name
        self.cycle_time_ms = get_if_exists(msg_def, "cycleTimeMs", int, None)
        self.timeout_period_ms = get_if_exists(msg_def, "timeoutPeriodMs", int, None)
        self.description = get_if_exists(msg_def, "description", str, "")
        self.node_name = self.name.split("_")[0]
        self.id = get_if_exists(msg_def, "id", int, None)
        self.length_bytes = get_if_exists(msg_def, "lengthBytes", int, None)
        self.unscheduled = get_if_exists(msg_def, "unscheduled", bool, False)
        self.signals = (
            {
                f"{self.node_name}_{sig_name}": sig
                for sig_name, sig in msg_def["signals"].items()
            }
            if msg_def["signals"]
            else {}
        )
        self.signal_objs = {}
        self.counter_sig: Optional[CanSignal] = None
        self.checksum_sig: Optional[CanSignal] = None
        self.receivers = []
        self.bridged = False
        self.from_bridge = False
        self.injected_tx = False
        self.origin_bus = None
        self.bridge_dest_buses: List[str] = []
        self.source_buses: List[str]
        self.crc = -1
        self.fault_message = (
            get_if_exists(msg_def, "messageType", str, None) == "faults"
        )

        if source_buses := msg_def.get("sourceBuses"):
            if isinstance(source_buses, list):
                self.source_buses = source_buses
            elif isinstance(source_buses, str):
                self.source_buses = [source_buses]
            else:
                raise Exception(
                    f"source_buses should be a str or list of strs, got '{type(source_buses)}'"
                )
        else:
            self.source_buses = node.on_buses

        if not self.unscheduled:
            if self.cycle_time_ms is None:
                raise Exception(f"Message '{self.name}' has no specified cycle time")
            elif not self.timeout_period_ms:
                self.timeout_period_ms = self.cycle_time_ms * 10
            elif self.cycle_time_ms > self.timeout_period_ms:
                raise Exception(
                    f"Message '{self.name}' has a timeout less than its transmit period"
                )
        elif not self.timeout_period_ms:
            self.timeout_period_ms = 1000

        # Assigned later
        self.node_ref: Optional[CanNode] = None
        self.is_valid = False

    def crc32(self):
        crc = crc32(self.arbitration_id.to_bytes(4, "little"))
        if self.counter_sig:
            crc = crc32(self.counter_sig.crc32().to_bytes(4, "little"), crc)
        if self.checksum_sig:
            crc = crc32(self.checksum_sig.crc32().to_bytes(4, "little"), crc)

        for signal in sorted(self.signal_objs.values(), key=lambda x: x.start_bit):
            crc = crc32(signal.crc32().to_bytes(4, "little"), crc)
        return crc

    def __repr__(self):
        return f"id: {self.id}, buses: {self.source_buses}, Counter: {self.counter_sig}, Checksum: {self.checksum_sig}, Signals: {list(self.signal_objs.values())}"

    def add_signal(self, msg_signal: dict, signal_obj: CanSignal):
        """Add the given signal to this message"""
        try:
            signal_obj.start_bit = msg_signal["startBit"]
        except Exception:
            signal_obj.start_bit = 0
        if signal_obj.validation_role == ValidationRole.checksum:
            self.checksum_sig = signal_obj
        elif signal_obj.validation_role == ValidationRole.counter:
            self.counter_sig = signal_obj
        self.signal_objs[signal_obj.name] = signal_obj

    def validate_msg(self):
        """Validate that this message meets all requirements"""
        valid = True
        if self.id is None:
            print(f"Message '{self.name}' is missing an id")
            valid = False

        # this works because dictionaries are ordered now
        first_signal_loc = (
            list(self.signal_objs.values())[0].start_bit
            if len(self.signal_objs.values())
            else 0
        )
        bit_count = first_signal_loc

        sig_objs = self.signal_objs.values()
        first = True
        for signal in sig_objs:
            if self.fault_message and signal.dv != "faultStatus":
                raise Exception(
                    f"Signal '{signal.name}' in fault message '{self.name}' is a '{signal.dv}' not a 'faultStatus' discrete value."
                )
            if first:
                signal.start_bit = bit_count
                bit_count += signal.native_representation.bit_width
                first = False
            else:
                signal.start_bit = (
                    bit_count if signal.start_bit == 0 else signal.start_bit
                )
                try:
                    bit_count = (
                        signal.start_bit + signal.native_representation.bit_width
                    )
                except Exception as e:
                    raise Exception(e)

        # validate validationRoles of signals
        roles = [ValidationRole.counter, ValidationRole.checksum]
        for role in roles:
            if sum([1 for sig in sig_objs if sig.validation_role == role]) > 1:
                print(
                    f"Message {self.name} contains multiple signals marked as having the validationRole '{role}'"
                )
                valid = False

        if self.checksum_sig and self.counter_sig:
            if self.checksum_sig == self.counter_sig:
                print(
                    f"Signal '{self.checksum_sig}' is defined as both a counter and checksum signal"
                )
                valid = False

        if bit_count > 64:
            print(
                f"Message {self.name} has length {bit_count} which is greater than 64 bits!"
            )
            valid = False
            return

        if self.length_bytes is None:
            self.length_bytes = ceil(bit_count / 8)
        else:
            if ceil(bit_count / 8) > self.length_bytes:
                print(
                    f"Message {self.name} has lengthBytes less than the sum "
                    "of the bitWidths of each of its signals"
                )
                valid = False

        self.is_valid = valid

    def add_receiver(self, node, signal):
        if node not in self.receivers:
            self.receivers.append(node)

        if signal not in self.signal_objs:
            print(
                f"Tried to add a receiver for signal '{signal}' in message '{self.name}', but couldn't find the signal to add it"
            )
            return

        if node in self.signal_objs[signal].receivers:
            print(
                f"Tried to add a receiver for signal '{signal}' in message '{self.name}' but it was already marked as a receiver"
            )
            return

        self.signal_objs[signal].receivers.append(node)

    def get_non_val_sigs(self) -> List[CanSignal]:
        return [
            sig
            for sig in self.signal_objs.values()
            if sig.validation_role == ValidationRole.none
        ]


@dataclass(frozen=True, slots=True)
class RxSignalSource:
    message: CanMessage
    field: CanSignal

    @property
    def is_validator(self) -> bool:
        return self.field in (self.message.counter_sig, self.message.checksum_sig)


@dataclass(frozen=True, slots=True)
class RxSignalSources:
    entries: tuple[RxSignalSource, ...]

    @property
    def multiple(self) -> bool:
        return len(self.entries) > 1

    @property
    def lives_in_message(self) -> bool:
        # A validator may update on a rejected frame. A signal with several
        # sources belongs to the latest writer.
        return len(self.entries) == 1 and not self.entries[0].is_validator


@dataclass(frozen=True, slots=True)
class RxSignalSubscription:
    name: str
    signal: CanSignal
    sources: RxSignalSources


@dataclass(frozen=True, slots=True)
class RxMessageSubscription:
    message: CanMessage
    fields: tuple[CanSignal, ...]
    retain_raw: bool
    bridged: bool


@dataclass(frozen=True, slots=True)
class RxBusSubscriptions:
    messages: Mapping[str, RxMessageSubscription]
    sources: Mapping[str, RxSignalSources]
    signals: tuple[RxSignalSubscription, ...]


class CanNode(CanObject):
    """Class defining a CAN node (i.e. ecu)"""

    def __init__(self, name, node_def):
        self.name: str = name
        self.offset: int = 0
        self.duplicateNode: bool = False
        self.alias = name

        if "_" in name:
            self.name = name.split("_")[0]
            self.offset = int(name.split("_")[1])
            self.duplicateNode = True
            self.alias = self.name + str(self.offset)
            self.total_duplicates = get_if_exists(node_def, "duplicateNode", int, 1)
        self.baseId = get_if_exists(node_def, "baseId", int, None)
        self.def_files = node_def["def_files"]
        self.description: str = get_if_exists(node_def, "description", str, "")
        self.messages: Dict[str, CanMessage] = {}
        self.signals: Dict[str, CanSignal] = {}
        self.processed = False
        self.on_buses: List[str] = []
        self.received_msgs: Dict[str, CanMessage] = {}
        self.received_sigs: Dict[str, CanSignal] = {}
        self.rx_fields_by_source: Dict[Tuple[str, str], Set[str]] = {}
        self.forwarding_routes: List[dict] = []
        self.bridged_rx_messages: Set[Tuple[str, str]] = set()

        self.is_valid = True

    def __repr__(self):
        return f"CAN Node Definition:\n\
                Name: {self.name}\n\
                Messages: {self.messages}\n\
                RxMessages: {self.received_msgs}\n"

    def add_message(self, message: CanMessage):
        """Add a message to this node"""
        self.messages[message.name] = message
        if message.signals is None:
            print(
                f"Tried to add a message with no signals ({message.name})"
                f"to node {self.name}"
            )
            self.is_valid = False
        else:
            self.signals.update(message.signal_objs)

    def subscribe(
        self, bus: str, message: CanMessage, fields: Iterable[CanSignal]
    ) -> None:
        self.received_msgs.setdefault(message.name, message)
        selected = self.rx_fields_by_source.setdefault((bus, message.name), set())
        # Frame validation still runs when no application fields are selected.
        for field in (*fields, message.counter_sig, message.checksum_sig):
            if field is None or field.name in selected:
                continue
            selected.add(field.name)
            self.received_sigs.setdefault(field.name, field)
            message.add_receiver(self, field.name)

    def rx_subscriptions(self, bus: str) -> RxBusSubscriptions:
        messages = {}
        sources: dict[str, list[RxSignalSource]] = {}
        for message in self.received_msgs.values():
            selected = self.rx_fields_by_source.get((bus, message.name))
            if selected is None:
                continue

            fields = tuple(
                message.signal_objs[name]
                for name in message.signals
                if name in selected
            )
            bridged = (bus, message.name) in self.bridged_rx_messages
            messages[message.name] = RxMessageSubscription(
                message, fields, message.fault_message or bridged, bridged
            )
            for name in selected:
                sources.setdefault(name, []).append(
                    RxSignalSource(message, message.signal_objs[name])
                )

        signal_sources = {
            name: RxSignalSources(tuple(entries)) for name, entries in sources.items()
        }
        signals = []
        for name, signal in self.received_sigs.items():
            sender = signal.message.sender
            if sender.duplicateNode and sender.offset:
                continue
            subscription = signal_sources.get(name)
            if subscription is None:
                continue
            if all(
                source.message is not signal.message for source in subscription.entries
            ):
                signal = subscription.entries[0].field
            signals.append(RxSignalSubscription(name, signal, subscription))

        return RxBusSubscriptions(messages, signal_sources, tuple(signals))

    def scheduled_forwarded_messages(self):
        return (
            msg
            for msg in self.messages.values()
            if msg.from_bridge and not msg.unscheduled
        )

    def messages_by_cycle_time(self) -> Dict[int, List[CanMessage]]:
        ret = {}
        for msg in self.messages.values():
            if msg.unscheduled == False:
                if msg.cycle_time_ms in ret:
                    ret[msg.cycle_time_ms].append(msg)
                    continue
                ret.update({msg.cycle_time_ms: [msg]})
        for _, msgs in ret.items():
            msgs.sort(key=lambda entry: entry.id)
        return dict(sorted(ret.items()))


class CanBus(CanObject):
    """Class defining a physical CAN Bus"""

    def __init__(self, bus_def):
        self.name = get_if_exists(bus_def, "name", str, "")
        self.interface_type = get_if_exists(bus_def, "interfaceType", str, "physical")
        self.baudrate = get_if_exists(bus_def, "baudrate", int, None)
        self.description = get_if_exists(bus_def, "description", str, "")
        self.default_endianess = Endianess[bus_def["defaultEndianness"]]
        self.nodes = {}
        self.messages = {}
        self.signals = {}

        self.is_valid = False
        self._check_valid()

    @property
    def physical_baudrate(self) -> int:
        if self.baudrate is None:
            raise ValueError(f"CAN bus '{self.name}' has no physical baudrate")
        return self.baudrate

    def __repr__(self):
        return f"CAN Bus Definition:\n\
                Name: {self.name}\n\
                Description: {self.description}\n\
                Signals: {self.signals}\n\
                Nodes: {self.nodes}\n"

    def _check_valid(self):
        valid = True
        if self.name == "":
            print("A bus is missing a name! Check bus definition files")
            valid = False

        if self.interface_type not in ["physical", "virtual"]:
            print(
                f"Bus '{self.name}' has unsupported interface type '{self.interface_type}'"
            )
            valid = False

        if self.interface_type == "physical" and self.baudrate is None:
            print(f"Bus '{self.name}' is physical but has no baudrate")
            valid = False
        if self.interface_type == "virtual" and self.baudrate is not None:
            print(f"Bus '{self.name}' is virtual and must not define a baudrate")
            valid = False

        if self.description == "":
            print(f"Warning: Bus '{self.name}' is missing a description")

        self.is_valid = valid

    def add_node(self, node: CanNode):
        """Add a node to this CAN bus"""
        if node in self.nodes:
            print(
                f"Tried to add node '{node.name}' to bus '{self.name}', a node with that name was already present"
            )
            return

        if node.duplicateNode:
            self.nodes[node.name + "_" + str(node.offset)] = node
        else:
            self.nodes[node.name] = node
        self.messages.update(node.messages)
        self.signals.update(node.signals)

    def update_node(self, node: CanNode):
        if node.name not in self.nodes.keys():
            print(
                f"Tried to update node '{node.name}' to bus '{self.name}', a node with that name wasn't present"
            )
            return

        self.messages.update(node.messages)
        self.signals.update(node.signals)


def resolve_message_crcs(nodes: Iterable[CanNode]) -> None:
    """Assign each on-wire message seed, including copies used by routing."""
    messages = [message for node in nodes for message in node.messages.values()]
    originals = [
        message
        for message in messages
        if not (message.from_bridge or message.injected_tx)
    ]
    base_seeds = {
        (message.sender.name, message.rx_name()): message.crc32()
        for message in originals
        if message.sender.duplicateNode and message.sender.offset == 0
    }

    for message in originals:
        sender = message.sender
        if sender.duplicateNode:
            message.crc = base_seeds[sender.name, message.rx_name()]
        else:
            message.crc = message.crc32()

    seeds_by_id = {message.arbitration_id: message.crc for message in originals}
    for message in messages:
        if message.from_bridge or message.injected_tx:
            message.crc = seeds_by_id[message.arbitration_id]
