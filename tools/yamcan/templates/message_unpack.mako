<%def name="payload_decoders(decoders)">\
%for macro in decoders["macros"]:
  %if macro["checksum"]:
#define ${macro["name"]}_raw(payload, bit) ${macro["raw"]}
#define ${macro["name"]}_fromRaw(raw) ${macro["value"]}
  %else:
#define ${macro["name"]}(payload, bit) ${macro["value"]}
  %endif
%endfor

%if decoders["read_le"]:
  %if decoders["read_le_lazy"]:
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

  %if decoders["read_le_lazy"]:
#endif
  %endif
%endif
%if decoders["read_be"]:
  %if decoders["read_be_lazy"]:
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

  %if decoders["read_be_lazy"]:
#endif
  %endif
%endif
%if decoders["sign_extend"]:
  %if decoders["sign_extend_lazy"]:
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

  %if decoders["sign_extend_lazy"]:
#endif
  %endif
%endif
</%def>
