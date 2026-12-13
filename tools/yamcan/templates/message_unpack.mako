<%! from classes.Types import Signedness %>
<%!
def wire_ctype(signal):
    rep = signal.native_representation
    bits = next(n for n in (8, 16, 32, 64) if rep.bit_width <= n)
    return f"{'int' if rep.signedness == Signedness.signed else 'uint'}{bits}_t"

%>\
<%def name="decode_macro(bus, name, field, ctype, checksum)">\
<%
    decoder = f"CANRX_{bus.upper()}_decode_{name}"
    rep = field.native_representation
    width = rep.bit_width
    order = 'be' if rep.endianness.value == 0 else 'le'
    raw = f"YAMCAN_read_u{order}((payload), (bit), {width}U)"
    if rep.signedness == Signedness.signed:
        raw = f"YAMCAN_signExtend({raw}, {width}U)"
    floating = "float" in field.datatype.value
    scale = 1 if field.is_boolean() else field.scale
    bias = 0 if field.is_boolean() else field.offset
    scale = f"{float(scale)}f" if floating else str(int(scale))
    bias = f"{float(bias)}f" if floating else str(int(bias))
    wire_type = wire_ctype(field)
    decoded = f"({wire_type})(raw)" if checksum else f"(({wire_type}){raw})"
    if ctype in ("float32_t", "float64_t"):
        decoded = f"({ctype})({decoded})"
    if scale != "1":
        decoded = f"{decoded} * ({scale})"
    if bias != "0":
        decoded = f"{decoded} + ({bias})"
    converted = f"(({ctype})({decoded}))"
%>\
%if checksum:
#define ${decoder}_raw(payload, bit) ((${wire_type})${raw})
#define ${decoder}_fromRaw(raw) ${converted}
%else:
#define ${decoder}(payload, bit) ${converted}
%endif
</%def>
