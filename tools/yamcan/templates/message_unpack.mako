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

<%! from classes.Types import Endianess %>
<%def name="payload_decoders(nodes, frame=False)">\
<%
    wire_orders, wire_signs = set(), set()
    eager_orders, eager_signs = set(), set()
%>\
%for node in nodes:
  %for bus in node.on_buses:
<%
    if frame:
        _, value_types = node.rx_value_layouts(bus)
        representatives = {}
        for msg in node.rx_messages(bus):
            if msg.name in value_types:
                representatives.setdefault(value_types[msg.name], msg)
        decoders = ((layout.removesuffix("_values_S") + '_' + field.get_name_nodeless(), field, field.c_type, field is msg.checksum_sig, True)
                    for layout, msg in representatives.items() for field in node.rx_value_fields(bus, msg))
    else:
        decoders = ((node.rx_decoder_name(bus, source, source.signal_objs[name]), source.signal_objs[name],
                     signal.c_type, source.signal_objs[name] is source.checksum_sig,
                     len(sources) > 1 or source.signal_objs[name] in (source.checksum_sig, source.counter_sig))
                    for name, signal, sources in node.rx_signals(bus) for source in sources)
%>\
    %for name, field, c_type, checksum, used_in_eager in decoders:
<%
    wire_orders.add(field.native_representation.endianness)
    wire_signs.add(field.native_representation.signedness)
    if used_in_eager:
        eager_orders.add(field.native_representation.endianness)
        eager_signs.add(field.native_representation.signedness)
%>\
<%decode_macro(bus, name, field, c_type, checksum)%>\
    %endfor
  %endfor
%endfor

%if wire_orders:
  %if not eager_orders:
#if YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_LAZY
  %endif
// Copy the requested bytes into the low end of a native word.
static inline __attribute__((always_inline)) uint32_t YAMCAN_loadLE32(const uint8_t *payload, unsigned bytes)
{
    uint32_t value = 0;
    __builtin_memcpy(&value, payload, bytes);
#if __BYTE_ORDER__ == __ORDER_BIG_ENDIAN__
    value = __builtin_bswap32(value);
#endif
    return value;
}

static inline __attribute__((always_inline)) uint64_t YAMCAN_loadLE64(const uint8_t *payload, unsigned bytes)
{
    uint64_t value = 0;
    __builtin_memcpy(&value, payload, bytes);
#if __BYTE_ORDER__ == __ORDER_BIG_ENDIAN__
    value = __builtin_bswap64(value);
#endif
    return value;
}

// Read a 1..64 bit field starting at an absolute bit position in the supplied
// payload. The caller supplies every byte spanned by the field.
static inline __attribute__((always_inline)) uint64_t YAMCAN_read_ule(const uint8_t *payload, unsigned bit, unsigned width)
{
    const uint8_t *p = payload + bit / 8U;
    const unsigned shift = bit % 8U;
    const unsigned bytes = (width + 7U) / 8U;
    if (width <= 32U)
    {
        uint32_t bits = bytes == 1U ? p[0] : YAMCAN_loadLE32(p, bytes);
        bits >>= shift;
        if (shift + width > bytes * 8U)
        {
            bits |= (uint32_t)p[bytes] << (bytes * 8U - shift);
        }
        return bits & (UINT32_MAX >> (32U - width));
    }

    uint64_t bits = YAMCAN_loadLE64(p, bytes) >> shift;
    if (shift + width > bytes * 8U)
    {
        bits |= (uint64_t)p[bytes] << (bytes * 8U - shift);
    }
    return bits & (UINT64_MAX >> (64U - width));
}

  %if not eager_orders:
#endif
  %endif
%endif
%if Endianess.big in wire_orders:
  %if Endianess.big not in eager_orders:
#if YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_LAZY
  %endif
// Full-width, byte-aligned big-endian wire fields. The pointer may be unaligned.
static inline __attribute__((always_inline)) uint16_t YAMCAN_loadBE16(const uint8_t *payload)
{
    uint16_t value;
    __builtin_memcpy(&value, payload, sizeof(value));
#if __BYTE_ORDER__ == __ORDER_LITTLE_ENDIAN__
    value = __builtin_bswap16(value);
#endif
    return value;
}

static inline __attribute__((always_inline)) uint32_t YAMCAN_loadBE32(const uint8_t *payload)
{
    uint32_t value;
    __builtin_memcpy(&value, payload, sizeof(value));
#if __BYTE_ORDER__ == __ORDER_LITTLE_ENDIAN__
    value = __builtin_bswap32(value);
#endif
    return value;
}

static inline __attribute__((always_inline)) uint64_t YAMCAN_loadBE64(const uint8_t *payload)
{
    uint64_t value;
    __builtin_memcpy(&value, payload, sizeof(value));
#if __BYTE_ORDER__ == __ORDER_LITTLE_ENDIAN__
    value = __builtin_bswap64(value);
#endif
    return value;
}

static inline uint64_t YAMCAN_bigEndianField(uint64_t bits, unsigned width)
{
    unsigned partial = width % 8U;
    if (partial != 0U)
    {
        uint64_t tail = (UINT64_C(1) << partial) - 1U;
        bits = ((bits & ~tail) << (8U - partial)) | (bits & tail);
    }
    uint64_t result = 0;
    for (unsigned i = 0; i < width; i += 8U)
    {
        result = (result << 8U) | (bits & 0xffU);
        bits >>= 8U;
    }
    return result;
}

static inline __attribute__((always_inline)) uint64_t YAMCAN_read_ube(const uint8_t *payload, unsigned bit, unsigned width)
{
    const uint8_t *p = payload + bit / 8U;
    if (bit % 8U == 0U)
    {
        switch (width)
        {
            case 16U: return YAMCAN_loadBE16(p);
            case 32U: return YAMCAN_loadBE32(p);
            case 64U: return YAMCAN_loadBE64(p);
        }
    }
    const uint64_t bits = YAMCAN_read_ule(payload, bit, width);
    switch (width)
    {
        case 16U: return __builtin_bswap16((uint16_t)bits);
        case 32U: return __builtin_bswap32((uint32_t)bits);
        case 64U: return __builtin_bswap64(bits);
        default: return width <= 8U ? bits : YAMCAN_bigEndianField(bits, width);
    }
}

  %if Endianess.big not in eager_orders:
#endif
  %endif
%endif
%if Signedness.signed in wire_signs:
  %if Signedness.signed not in eager_signs:
#if YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_LAZY
  %endif
// GCC and Clang use arithmetic right shift for signed values.
static inline __attribute__((always_inline)) int64_t YAMCAN_signExtend(uint64_t bits, unsigned width)
{
    if (width <= 32U)
    {
        const unsigned shift = 32U - width;
        return (int32_t)((uint32_t)bits << shift) >> shift;
    }
    const unsigned shift = 64U - width;
    return (int64_t)(bits << shift) >> shift;
}

  %if Signedness.signed not in eager_signs:
#endif
  %endif
%endif
</%def>

<%def name="expected_checksum(bus, msg, payload)">\
<%
    checksum = msg.checksum_sig
    mask = (1 << checksum.native_representation.bit_width) - 1
    wire_mask = mask << checksum.start_bit
    terms = [f"CAN_{bus.upper()}_{msg.name}_CRC"]
    for byte in range(msg.length_bytes):
        keep = (~(wire_mask >> (8 * byte))) & 0xff
        if keep:
            value = f"{payload}[{byte}U]"
            terms.append(value if keep == 0xff else f"({value} & {keep:#04x}U)")
%>\
((${" + ".join(terms)}) & ${mask}U)\
</%def>
