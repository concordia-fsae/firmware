import ctypes
from functools import cache, cached_property

from rig import load_generated_enums, load_generated_module
from sim.bindings.firmware.can.can import CanNetworkMetadata
from sim.bindings.firmware.runtime import FirmwareNodeRig

from .extensions import BmswModelExtensions
from .segment import BmsSegmentModel, BmsSegmentPort
from .simple import (
    BMSW_WORKER_COUNT_BY_PLATFORM,
    BmswSimpleCluster,
    BmswSimpleModel,
)


@cache
def _node_can_metadata(offset: int) -> CanNetworkMetadata:
    module = load_generated_module(
        "BMSW_MODEL_PY",
        "//sim/models/controllers/bmsw:bmsw-py",
        f"bmsw_{offset}_generated_metadata",
        relative_path=f"{offset}.py",
    )
    return CanNetworkMetadata.from_module(module)


def _load_generated() -> None:
    if "BmswModel" in globals():
        return
    enums = load_generated_enums(
        "BMSW_ENUMS_PY",
        "//sim/models/controllers/bmsw:enums-py",
        "bmsw_generated_enums",
        globals(),
    )
    for name in ("AnalogInput", "DigitalInput", "DigitalIo", "Fault"):
        globals()[name] = getattr(enums, name)

    class BmswModel(BmswModelExtensions, FirmwareNodeRig):
        buck_target = "//sim/models/controllers/bmsw:sil-so"
        env_var = "BMSW_SIM_LIB"
        symbol_prefix = "bmsw_sim"
        AnalogInput = enums.AnalogInput
        DigitalInput = enums.DigitalInput
        DigitalIo = enums.DigitalIo

        @cached_property
        def _can_metadata(self) -> CanNetworkMetadata:
            offset = self.bind_symbol(
                "rig_model_yamcan_node_offset", restype=ctypes.c_uint8
            )()
            return _node_can_metadata(offset)

    globals()["BmswModel"] = BmswModel


def __getattr__(name: str):
    if name == "BMSW_CLUSTERS":
        from .variants import BMSW_CLUSTERS

        globals()["BMSW_CLUSTERS"] = BMSW_CLUSTERS
        return BMSW_CLUSTERS
    if name in {"BmswModel", "AnalogInput", "DigitalInput", "DigitalIo", "Fault"}:
        _load_generated()
        return globals()[name]
    raise AttributeError(name)


__all__ = [
    "BMSW_WORKER_COUNT_BY_PLATFORM",
    "BmswSimpleCluster",
    "BmswSimpleModel",
    "BmsSegmentModel",
    "BmsSegmentPort",
    "BmswModel",
    "AnalogInput",
    "DigitalInput",
    "DigitalIo",
    "Fault",
    "BMSW_CLUSTERS",
]
