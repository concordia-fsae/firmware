from rig import load_generated_enums, load_generated_module
from sim.bindings.firmware.can.can import CanNetworkMetadata
from sim.bindings.firmware.runtime import FirmwareNodeRig
from sim.bindings.firmware.timer import TimerInterface
from sim.bindings.firmware.uart import UartInterface

from .extensions import VcfrontPytestHelpers
from .simple import VcfrontSimpleModel


def _load_generated() -> None:
    if "VcfrontModel" in globals():
        return

    metadata = load_generated_module(
        "VCFRONT_MODEL_PY",
        "//sim/models/controllers/vcfront:vcfront-py",
        "vcfront_generated_metadata",
    )
    enums = _load_generated_enums()

    globals()["AnalogInput"] = enums.AnalogInput
    globals()["DigitalIo"] = enums.DigitalIo
    globals()["DigitalOutput"] = enums.DigitalOutput
    globals()["Fault"] = enums.Fault
    globals()["TimerChannel"] = enums.TimerChannel
    globals()["TimerPort"] = enums.TimerPort
    globals()["UartPort"] = enums.UartPort
    VcfrontPytestHelpers.AnalogInput = enums.AnalogInput

    class VcfrontModel(VcfrontPytestHelpers, FirmwareNodeRig):
        buck_target = "//sim/models/controllers/vcfront:sil-so"
        env_var = "VCFRONT_SIM_LIB"
        symbol_prefix = "vcfront_sim"
        _can_metadata = CanNetworkMetadata.from_module(metadata)
        timer = TimerInterface(enums.TimerPort, enums.TimerChannel)
        uart = UartInterface()

    globals()["VcfrontModel"] = VcfrontModel


def _load_generated_enums():
    return load_generated_enums(
        "VCFRONT_ENUMS_PY",
        "//sim/models/controllers/vcfront:enums-py",
        "vcfront_generated_enums",
        globals(),
    )


def __getattr__(name: str):
    if name == "PLATFORM_VARIANTS":
        from sim.models.platforms import PLATFORM_VARIANTS

        globals()["PLATFORM_VARIANTS"] = PLATFORM_VARIANTS
        return PLATFORM_VARIANTS
    if name == "VCFRONT_CLUSTERS":
        from .variants import VCFRONT_CLUSTERS

        globals()["VCFRONT_CLUSTERS"] = VCFRONT_CLUSTERS
        return VCFRONT_CLUSTERS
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
    "UartPort",
    "VcfrontModel",
    "VCFRONT_CLUSTERS",
    "PLATFORM_VARIANTS",
}

__all__ = [
    "AnalogInput",
    "DigitalIo",
    "DigitalOutput",
    "Fault",
    "TimerChannel",
    "TimerPort",
    "UartPort",
    "VCFRONT_CLUSTERS",
    "VcfrontSimpleModel",
    "VcfrontModel",
    "PLATFORM_VARIANTS",
]
