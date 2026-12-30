from rig import load_generated_enums, load_generated_module
from sim.bindings.firmware.can.can import CanNetworkMetadata
from sim.bindings.firmware.runtime import FirmwareNodeRig
from sim.bindings.firmware.timer import TimerInterface

from .simple import VcrearSimpleModel


def _load_generated() -> None:
    if "VcrearModel" in globals():
        return

    metadata = load_generated_module(
        "VCREAR_MODEL_PY",
        "//sim/models/controllers/vcrear:vcrear-py",
        "vcrear_generated_metadata",
    )
    enums = _load_generated_enums()

    globals()["AnalogInput"] = enums.AnalogInput
    globals()["DigitalIo"] = enums.DigitalIo
    globals()["DigitalOutput"] = enums.DigitalOutput
    globals()["Fault"] = enums.Fault
    globals()["TimerChannel"] = enums.TimerChannel
    globals()["TimerPort"] = enums.TimerPort

    class VcrearModel(FirmwareNodeRig):
        buck_target = "//sim/models/controllers/vcrear:sil-so"
        env_var = "VCREAR_SIM_LIB"
        symbol_prefix = "vcrear_sim"
        _can_metadata = CanNetworkMetadata.from_module(metadata)
        timer = TimerInterface(enums.TimerPort, enums.TimerChannel)

    globals()["VcrearModel"] = VcrearModel


def _load_generated_enums():
    return load_generated_enums(
        "VCREAR_ENUMS_PY",
        "//sim/models/controllers/vcrear:enums-py",
        "vcrear_generated_enums",
        globals(),
    )


def __getattr__(name: str):
    if name == "PLATFORM_VARIANTS":
        from sim.models.platforms import PLATFORM_VARIANTS

        globals()["PLATFORM_VARIANTS"] = PLATFORM_VARIANTS
        return PLATFORM_VARIANTS
    if name == "VCREAR_CLUSTERS":
        from .variants import VCREAR_CLUSTERS

        globals()["VCREAR_CLUSTERS"] = VCREAR_CLUSTERS
        return VCREAR_CLUSTERS
    _load_generated_enums()
    if name in globals():
        return globals()[name]
    if name in _GENERATED_EXPORTS:
        _load_generated()
        return globals()[name]
    raise AttributeError(name)


_GENERATED_EXPORTS = {
    "AnalogInput",
    "DigitalIo",
    "DigitalOutput",
    "Fault",
    "TimerChannel",
    "TimerPort",
    "VcrearModel",
    "VCREAR_CLUSTERS",
    "PLATFORM_VARIANTS",
}

__all__ = [
    "AnalogInput",
    "DigitalIo",
    "DigitalOutput",
    "Fault",
    "TimerChannel",
    "TimerPort",
    "VCREAR_CLUSTERS",
    "VcrearSimpleModel",
    "VcrearModel",
    "PLATFORM_VARIANTS",
]
