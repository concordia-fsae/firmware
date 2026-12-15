"""Shared names for native C codecs and their Rust FFI entry points."""

from dataclasses import dataclass

from codegen import FrameAbi


@dataclass(frozen=True, slots=True)
class CFrameBinding:
    symbol: str
    uses_shim: bool

    @property
    def ffi_symbol(self) -> str:
        return f"{self.symbol}_rust" if self.uses_shim else self.symbol

    @classmethod
    def encoder(cls, frame: FrameAbi) -> "CFrameBinding":
        return cls(
            f"CANTX_{frame.bus.upper()}_encode_{frame.message.tx_id_name()}",
            any(field.discrete_values for field in frame.fields),
        )

    @classmethod
    def decoder(cls, frame: FrameAbi) -> "CFrameBinding":
        return cls(
            f"CANRX_{frame.bus.upper()}_decodeFrame_{frame.message.name}",
            any(field.discrete_values for field in frame.fields),
        )
