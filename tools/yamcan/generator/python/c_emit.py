"""Emit C artifacts and codec fragments from prepared records."""

from __future__ import annotations

from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from c_codegen import (
        CDecodeContext,
        CDecodeSupport,
        CEncoder,
        CEntry,
        CPayloadRead,
        CStoreContext,
        CNetworkContext,
        CTxFieldWriter,
        TxMessage,
        TxSchedule,
        TxTable,
    )


def render_payload(message: TxMessage, *, scheduled: bool = False) -> str:
    parts = ["\n"]
    for writer, accessor, member in message["fields"]:
        if scheduled:
            parts.append(
                f"#ifdef tx_{accessor}\n"
                f"    {writer}(message, tx_{accessor}());\n"
                "#endif\n"
            )
        else:
            parts.append(f"    {writer}(message, values->{member});\n")
    if message["counter"]:
        parts.append(f'    {message["counter"]}(message, counter);\n')
    if message["checksum"]:
        parts.append(f"""    uint32_t checksum = {message["crc_macro"]};
    for (uint8_t i = 0U; i < {message["length"]}U; ++i)
    {{
        checksum += message->u8[i];
    }}
    {message["checksum"]}(message, ({message["checksum_type"]})checksum);
""")
    return "".join(parts)


def _render_packer(message: TxMessage) -> str:
    parts = [
        f"""
static bool {message["pack"]}(CAN_data_T *message, const uint8_t counter)
{{
    (void)message;
"""
    ]
    if message["fault"]:
        parts.append("    (void)counter;\n    *message = set_fault_message;\n")
    elif message["injected"]:
        slot = message["injection"]
        parts.append(f"""    (void)counter;
    if (__atomic_load_n(&{slot}.state, __ATOMIC_ACQUIRE) != CANTX_INJECT_READY)
    {{
        return false;
    }}
    *message = {slot}.raw;
""")
    else:
        parts.append(f"""    if (transmit_{message["name"]} == false)
    {{
        return false;
    }}

""")
        if not message["counter"]:
            parts.append("    (void)counter;\n")
        parts.append(render_payload(message, scheduled=True))
    parts.append("\n    return true;\n}\n")
    return "".join(parts)


def _render_pack_table(table: TxTable) -> str:
    entries = "".join(
        f'    {{ &{message["callback"]}, {message["id_macro"]}, {message["length"]}U }},\n'
        for message in table["messages"]
    )
    return f'\nstatic const packTable_S {table["name"]}[] = {{\n{entries}}};\n'


def render_schedule_packers(schedule: TxSchedule) -> str:
    parts = []
    for bus in schedule["tx_buses"]:
        for table in bus["tables"]:
            parts.extend(_render_packer(message) for message in table["packers"])
            parts.append(_render_pack_table(table))
    return "".join(parts)


def _render_field_writer(field: CTxFieldWriter) -> str:
    parts = [
        f"""
static inline __attribute__((always_inline)) void {field["name"]}(CAN_data_T *m, {field["c_type"]} val)
{{
"""
    ]
    word = field["word"]
    slot = field["slot"]
    if field["boolean"]:
        parts.append(f'    {slot} |= (uint8_t)((val ? 1U : 0U) << {field["bit"]}U);\n')
    else:
        for bound, comparison in ((field["minimum"], "<"), (field["maximum"], ">")):
            if bound is not None:
                parts.append(f"""    if (val {comparison} {bound})
    {{
        val = {bound};
    }}
""")
        parts.append(
            f'    uint{word}_t bits = (uint{word}_t)({field["raw_type"]})'
            f'((val - {field["offset"]}) / {field["scale"]});\n'
        )
        if field["mask"]:
            parts.append(f'    bits &= {field["mask"]}U;\n')
        swap = field["swap"]
        if swap:
            parts.append(
                f'    bits = __builtin_bswap{swap}((uint{swap}_t)bits){field["swap_shift"]};\n'
            )
            if field["padding"]:
                parts.append(
                    f'    bits = (bits & {field["padding_mask"]}U) | '
                    f'((bits & ~(uint{word}_t)0xffU) >> {field["padding"]}U);\n'
                )
        parts.append(
            f'    {slot} |= (uint{word}_t)(({field["shift_type"]})bits << {field["shift"]}U);\n'
        )
    parts.append("}\n")
    return "".join(parts)


def render_field_writers(schedule: TxSchedule) -> str:
    return "".join(
        "".join(_render_field_writer(field) for field in group) + "\n\n"
        for bus in schedule["tx_buses"]
        for group in bus["writers"]
    )


_READ_LE = """\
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

"""


_READ_BE = """\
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

"""


_SIGN_EXTEND = """\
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

"""


def render_payload_decoders(decoders: CDecodeSupport) -> str:
    parts = []
    for macro in decoders["macros"]:
        name = macro["name"]
        if macro["checksum"]:
            parts.append(
                f'#define {name}_raw(payload, bit) {macro["raw"]}\n'
                f'#define {name}_fromRaw(raw) {macro["value"]}\n'
            )
        else:
            parts.append(f'#define {name}(payload, bit) {macro["value"]}\n')
    parts.append("\n")
    helpers = (
        (decoders["read_le"], decoders["read_le_lazy"], _READ_LE),
        (decoders["read_be"], decoders["read_be_lazy"], _READ_BE),
        (decoders["sign_extend"], decoders["sign_extend_lazy"], _SIGN_EXTEND),
    )
    for needed, lazy_only, source in helpers:
        if needed:
            if lazy_only:
                parts.append("#if YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_LAZY\n")
            parts.append(source)
            if lazy_only:
                parts.append("#endif\n")
    return "".join(parts)


def message_pack_header(tx_encoders: tuple[CEncoder, ...]) -> str:
    parts: list[str] = []
    write = parts.append
    write("""\
/* Stateless encoders for network message values. */
#pragma once

#include "YamcanNetwork.h"

""")
    for encoder in tx_encoders:
        write(f"""\
void {encoder.symbol}({encoder.args});

""")
    return "".join(parts)


def message_unpack_header(context: CDecodeContext) -> str:
    rx_codec_buses = context["rx_codec_buses"]
    parts: list[str] = []
    write = parts.append
    write("""\
/*
 * MessageUnpack_generated.h
 * Stateless frame identification and payload decoding.
 */

#pragma once

#include "RxTypes_generated.h"

/******************************************************************************
 *                        R E C E I V E  I D  L I S T S
 ******************************************************************************/
""")
    for bus in rx_codec_buses:
        write(f"""\

static const uint16_t {bus["prefix"]}_standardIds[] = {{
""")
        for id in bus["standard_ids"]:
            write(f"    {id},\n")
        write(f"""\
}};
static const uint32_t {bus["prefix"]}_extendedIds[] = {{
""")
        for id in bus["extended_ids"]:
            write(f"    {id},\n")
        write("};\n")
    write("\n")
    for bus in rx_codec_buses:
        write(f"""\
typedef enum
{{
    {bus["prefix"]}_UNKNOWN = -1,
""")
        for message in bus["messages"]:
            write(f'    {message["kind"]} = {message["id_macro"]},\n')
        write(f"""\
}} {bus["prefix"]}_kind_E;

{bus["prefix"]}_kind_E {bus["prefix"]}_identify(uint32_t id);

// unpack requires a complete payload. decodeFrame also checks DLC and checksum.

""")
        for message in bus["messages"]:
            if message["unpacker"]:
                write(
                    f'void {message["unpack"]}(const uint8_t payload[{message["length"]}U], {message["value_type"]} *values);\n'
                )
            write(
                f'bool {message["decode"]}(const uint8_t *payload, uint8_t len{message["values_arg"]});\n'
            )
    return "".join(parts)


def network_defines(context: CNetworkContext) -> str:
    buses = context["buses"]
    duplicate_group = context["duplicate_group"]
    duplicates = context["duplicates"]
    node_offset = context["node_offset"]
    parts: list[str] = []
    write = parts.append
    write("""\
/*
 * NetworkDefines_generated.h
 * Node specific Network deifnitions
 */

 #pragma once

/******************************************************************************
 *                             I N C L U D E S
 ******************************************************************************/

#include "YamcanTypes.h"

/*****************************************************V*************************
 *                              D E F I N E S
 ******************************************************************************/

// Network Properties
""")
    if duplicate_group:
        write("""\
typedef enum
{
""")
        for node in duplicates:
            write(f"    CAN_DUPLICATENODE_{node},\n")
        write(f"""\
    CAN_DUPLICATENODE_{duplicate_group}_COUNT,
}} CAN_DUPLICATENODE_{duplicate_group}_E;
""")
    write("""\

// Node Properties
""")
    if node_offset is not None:
        write(f"#define CAN_NODE_OFFSET {node_offset}\n")
    write("""\
typedef enum
{
""")
    for bus in buses:
        write(f'    CAN_BUS_{bus["name"]},\n')
    write("""\
    CAN_BUS_COUNT,
} CAN_bus_E;

static const CAN_busConfig_T CAN_busConfig[CAN_BUS_COUNT] = {
""")
    for bus in buses:
        if bus["baudrate"] is None:
            write(f'    [CAN_BUS_{bus["name"]}] = {{ }},\n')
        else:
            write(
                f'    [CAN_BUS_{bus["name"]}] = {{ .baudrate = {bus["baudrate"]}, }},\n'
            )
    write("};\n")
    for bus in buses:
        write(f"""\

// {bus["name"]}
// Transmission ID's
""")
        for id_name, name, id, crc in bus["tx"]:
            write(f"""\
#define CAN_{bus["name"]}_{id_name}_ID {id}U
#define CAN_{bus["name"]}_{name}_CRC {crc}U
""")
        write("// Reception ID's\n")
        for name, id, crc in bus["rx"]:
            write(f"""\
#define CAN_{bus["name"]}_{name}_ID {id}U
#define CAN_{bus["name"]}_{name}_CRC {crc}U
""")
    return "".join(parts)


def network_types(context: CNetworkContext) -> str:
    discrete_enums = context["discrete_enums"]
    fault_count = context["fault_count"]
    faults_received = context["faults_received"]
    faults_sent = context["faults_sent"]
    has_faults = context["has_faults"]
    tx_types = context["tx_types"]
    parts: list[str] = []
    write = parts.append
    write("""\

/*
 * NetworkTypes_generated.h
 * Network message values, signal enums, and fault bit positions.
 */

#pragma once

#include "LIB_Types.h"

""")
    if faults_received:
        write("""\

/******************************************************************************
 *                              D E F I N E S
 ******************************************************************************/
""")
        for faults in faults_received:
            write("\n")
            for fault, index in faults:
                write(f"#define FM_FAULT_{fault} {index}\n")
    write("""\

/******************************************************************************
 *                             T Y P E D E F S
 ******************************************************************************/

""")
    if has_faults:
        write("""\

typedef enum
{
""")
        for fault, index in faults_sent:
            write(f"    FM_FAULT_{fault} = {index},\n")
        write(f"""\
    FM_FAULT_COUNT = {fault_count},
}} FM_fault_E;
""")
    for name, values in discrete_enums:
        write("""\

typedef enum
{
""")
        for label, value in values:
            write(f"    {label} = {value}U,\n")
        write(f"}} CAN_{name}_E;\n")
    write("\n")
    for name, fields in tx_types:
        write("""\
typedef struct
{
""")
        for c_type, field in fields:
            write(f"    {c_type} {field};\n")
        write(f"""\
}} {name};

""")
    return "".join(parts)


def rx_types(context: CDecodeContext) -> str:
    rx_codec_buses = context["rx_codec_buses"]
    parts: list[str] = []
    write = parts.append
    write("""\
/*
 * RxTypes_generated.h
 * Decoded frame values and accepted message snapshots for this receiver.
 */

#pragma once

#include "YamcanNetwork.h"

""")
    for bus in rx_codec_buses:
        for name, members in bus["layouts"]:
            write("""\
typedef struct
{
""")
            for c_type, member in members:
                write(f"    {c_type} {member};\n")
            write(f"""\
}} {name};

""")
    return "".join(parts)


def temporary_stubbing(context: TxSchedule) -> str:
    tx_buses = context["tx_buses"]
    parts: list[str] = []
    write = parts.append
    write("""\
/*
 * TemporaryStubbing.h
 * Default transmit predicates
 */


#include "YamcanTx.h"

/*******************************************************************************
 *                              D E F I N E S
 ******************************************************************************/

""")
    for bus in tx_buses:
        for message in bus["messages"]:
            write(f"""\

#ifndef transmit_{message["name"]}
#define transmit_{message["name"]} true
#endif
""")
    return "".join(parts)


def tx_schedule_header(context: TxSchedule) -> str:
    injected = context["injected"]
    parts: list[str] = []
    write = parts.append
    write("""\
/*
 * TxSchedule_generated.h
 * Scheduled transmit and injection.
 */

#pragma once

/******************************************************************************
 *                             I N C L U D E S
 ******************************************************************************/

#include "YamcanConfig.h"

#ifdef YAMCAN_TX_SUBMIT
#include "YamcanNetwork.h"
#include "Utility.h"

/******************************************************************************
 *                      S C H E D U L E R   A P I
 ******************************************************************************/


void CANTX_init(uint32_t now_ms);
// True when the transport accepted one frame on this bus.
bool CANTX_step(CAN_bus_E bus, uint32_t now_ms);
bool CANTX_inject(const CAN_frame_S *message);

""")
    for message in injected:
        write(f'bool CANTX_isInjectionPending_{message["prefix"]}(void);\n')
    write("#endif // YAMCAN_TX_SUBMIT\n")
    return "".join(parts)


def message_pack(tx_encoders: tuple[CEncoder, ...], rust_bindings: bool) -> str:
    rust_codegen = rust_bindings
    parts: list[str] = []
    write = parts.append
    write("""\
/* Stateless message encoders. Each call initializes the complete payload. */
#include "MessagePack_private.h"


""")
    for encoder in tx_encoders:
        write(f"""\
void {encoder.symbol}({encoder.args})
{{
    frame->id = {encoder.payload["id_macro"]};
    frame->len = {encoder.payload["length"]}U;
    frame->rtr = false;
    frame->bus = CAN_BUS_{encoder.payload["bus"]};
    CAN_data_T *message = &frame->data;
    message->u64 = 0U;
{render_payload(encoder.payload)}}}

""")
        if rust_codegen and encoder.shim_args:
            write(f"""\
void {encoder.ffi_symbol}({encoder.shim_args})
{{
    const {encoder.values_type} values = {{
""")
            for initializer in encoder.shim_initializers:
                write(f"        {initializer},\n")
            write(f"""\
    }};
    {encoder.symbol}(&values, {encoder.shim_counter_arg}frame);
}}

""")
    return "".join(parts)


def message_pack_private(field_writers: str) -> str:
    parts: list[str] = []
    write = parts.append
    write(
        f'/* Field writers shared by stateless encoders and scheduled packing. */\n#pragma once\n#include "MessagePack_generated.h"\n\n{field_writers}'
    )
    return "".join(parts)


def message_unpack(context: CDecodeContext, rust_bindings: bool) -> str:
    payload_decoders = render_payload_decoders(context["payload_decoders"])
    rx_codec_buses = context["rx_codec_buses"]
    rust_codegen = rust_bindings
    parts: list[str] = []
    write = parts.append
    write(
        f'/*\n * MessageUnpack_generated.c\n * Stateless frame identification and payload decoding.\n */\n\n#include "MessageUnpack_generated.h"\n\n{payload_decoders}'
    )
    for bus in rx_codec_buses:
        write(f"""\
{bus["prefix"]}_kind_E {bus["prefix"]}_identify(uint32_t id)
{{
    switch (id)
    {{
""")
        for message in bus["messages"]:
            write(f'        case {message["kind"]}:\n')
        if bus["messages"]:
            write(f'            return ({bus["prefix"]}_kind_E)id;\n')
        write(f"""\
        default:
            return {bus["prefix"]}_UNKNOWN;
    }}
}}

""")
        for message in bus["messages"]:
            if message["unpacker"]:
                write(f"""\
void {message["unpack"]}(const uint8_t payload[{message["length"]}U], {message["value_type"]} *values)
{{
""")
                for member, value in message["assignments"]:
                    write(f"    values->{member} = {value};\n")
                write("""\
}

""")
            write(f"""\
bool {message["decode"]}(const uint8_t *payload, uint8_t len{message["values_arg"]})
{{
    if (len < {message["length"]}U || len > 8U)
    {{
        return false;
    }}
""")
            if message["checksum"]:
                write(f"""\
    const uint64_t checksum = {message["checksum"]};
    if (checksum != {message["expected_checksum"]})
    {{
        return false;
    }}
""")
            if message["ignore_payload"]:
                write("    (void)payload;\n")
            if message["value_type"]:
                write(f'    {message["unpack"]}(payload, values);\n')
            write("""\
    return true;
}

""")
            if rust_codegen and message["shim_args"]:
                write(f"""\
// A C enum can be short on firmware. Pass its value to Rust as an integer.
bool {message["shim"]}(const uint8_t *payload, uint8_t len,
        {message["shim_args"]})
{{
    {message["value_type"]} values;
    if (!{message["decode"]}(payload, len, &values))
    {{
        return false;
    }}
""")
                for member, _ in message["assignments"]:
                    write(f"    *{member} = values.{member};\n")
                write("""\
    return true;
}

""")
    return "".join(parts)


def read_payload(record: CEntry, read: CPayloadRead) -> str:
    parts: list[str] = []
    write = parts.append
    write(f"""\
    uint32_t irq = YAMCAN_startRead();
{message_entry(record)}    memcpy(payload, {read["source"]}, {read["length"]}U);
""")
    if read["seen"]:
        write("    bool seen = entry->seen;\n")
    write(
        f'    CANRX_MESSAGE_health_E health = YAMCAN_finishRead(irq, &entry->timestamp, {record["timeout"]}U);\n'
    )
    return "".join(parts)


def message_entry(record: CEntry) -> str:
    parts: list[str] = []
    write = parts.append
    write(f'    __typeof__({record["slot"]}) *entry = {record["entry"]};\n')
    return "".join(parts)


def rx_store(context: CStoreContext) -> str:
    has_received = context["has_received"]
    has_snapshot = context["has_snapshot"]
    payload_decoders = render_payload_decoders(context["payload_decoders"])
    rx_store_buses = context["rx_store_buses"]
    parts: list[str] = []
    write = parts.append
    write("""\
/*
 * RxStore_generated.c
 * Retained RX state, stream validation, and accessors.
 */

/******************************************************************************
 *                             I N C L U D E S
 ******************************************************************************/

#include "YamcanRxStore.h"
#include "YamcanRx_private.h"
#include "YamcanUnpack.h"
#include "YamcanConfig.h"
#include "CANIO_componentSpecific.h"
#include <string.h>

/******************************************************************************
 *                          P R I V A T E  D E F I N E S
 ******************************************************************************/

""")
    write("\n")
    write(payload_decoders)
    if has_received:
        write("""\
static CANRX_MESSAGE_health_E CANRX_healthAtCurrentTime(uint32_t timestamp, uint32_t timeout)
{
    return CANRX_healthFromTimestamp(timestamp, YAMCAN_GET_TIME_MS(), timeout);
}

""")
    if has_snapshot:
        write("""\
static CANRX_MESSAGE_health_E YAMCAN_finishRead(uint32_t irq, const uint32_t *timestamp_ms, uint32_t timeout)
{
    const uint32_t timestamp = __atomic_load_n(timestamp_ms, __ATOMIC_RELAXED);
    CANRX_MESSAGE_health_E health = CANRX_healthFromTimestamp(timestamp, YAMCAN_GET_TIME_MS(), timeout);
    YAMCAN_PREEMPT_ENABLE(irq);
    return health;
}
""")
    write("""\

/******************************************************************************
 *                       P U B L I C  F U N C T I O N S
 ******************************************************************************/

inline __attribute__((always_inline)) CANRX_MESSAGE_health_E CANRX_healthFromTimestamp(uint32_t timestamp_ms, uint32_t now_ms, uint32_t timeout_ms)
{
    return timestamp_ms < (now_ms - timeout_ms) ? CANRX_MESSAGE_MIA : CANRX_MESSAGE_VALID;
}

""")
    for bus in rx_store_buses:
        write("\n")
        for message in bus["stored"]:
            if message["duplicate"]:
                write(f"""\
static __typeof__({bus["prefix"]}_messages.{message["name"]}[0]) *{bus["prefix"]}_entry_{message["name"]}(uint8_t nodeId)
{{
    return &{bus["prefix"]}_messages.{message["name"]}[nodeId];
}}
""")
            for reader in message["readers"]:
                write(f"""\
#if YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_LAZY
static CANRX_MESSAGE_health_E {reader["name"]}({reader["c_type"]} *val, unsigned bit{message["arg"]})
{{
    uint8_t payload[1];
{read_payload(message, reader["read"])}    const uint8_t bits = (uint8_t)(payload[0] >> (bit % 8U));
    *val = {reader["value"]};
    return health;
}}
#endif
""")
            if message["has_fields"]:
                write(
                    f'CANRX_MESSAGE_health_E {bus["prefix"]}_getMessage_{message["name"]}({bus["prefix"]}_{message["name"]}_values_S *val{message["arg"]})\n{{\n#if YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_LAZY\n    uint8_t payload[{message["length"]}U];\n{read_payload(message, message["read"])}'
                )
                if message["read"]["seen"]:
                    write(f"""\
    if (!seen)
    {{
        *val = ({bus["prefix"]}_{message["name"]}_values_S){{0}};
        return health;
    }}
""")
                write(f"""\
    {bus["prefix"]}_unpack_{message["name"]}(payload, val);
    return health;
#else
    uint32_t irq = YAMCAN_startRead();
{message_entry(message)}    *val = entry->values;
    return YAMCAN_finishRead(irq, &entry->timestamp, {message["timeout"]}U);
#endif
}}
""")
            elif message["raw"]:
                write(f"""\
CANRX_MESSAGE_health_E {bus["prefix"]}_getMessage_{message["name"]}(uint8_t payload[{message["length"]}U]{message["arg"]})
{{
{read_payload(message, message["read"])}    return health;
}}
""")
        write("\n")
        for getter in bus["getters"]:
            write(f"""\

CANRX_MESSAGE_health_E CANRX_{bus["upper"]}_get_{getter["member"]}({getter["c_type"]} * const val{getter["arg"]})
{{
""")
            if getter["deferred"]:
                write("#if YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_LAZY\n")
                if getter["reader"]:
                    write(f'    return {getter["reader"]}({getter["reader_args"]});\n')
                else:
                    write(f"""\
    uint8_t payload[{getter["read"]["length"]}U];
{read_payload(getter, getter["read"])}    *val = {getter["value"]};
    return health;
""")
                write("#else\n")
            write(f"""\
{message_entry(getter)}    if (YAMCAN_CACHE_LOCK_FREE({getter["cache"]}))
    {{
        __atomic_load(&{getter["cache"]}, val, __ATOMIC_RELAXED);
        return CANRX_healthAtCurrentTime(__atomic_load_n(&entry->timestamp, __ATOMIC_RELAXED), {getter["timeout"]}U);
    }}
    uint32_t irq = YAMCAN_startRead();
    *val = {getter["cache"]};
    return YAMCAN_finishRead(irq, &entry->timestamp, {getter["timeout"]}U);
""")
            if getter["deferred"]:
                write("#endif\n")
            write("}\n")
    write("\n")
    for bus in rx_store_buses:
        for message in bus["stored"]:
            write(f"""\

CANRX_MESSAGE_health_E CANRX_{bus["upper"]}_getHealth_{message["name"]}({message["health_arg"]})
{{
{message_entry(message)}    const uint32_t timestamp = __atomic_load_n(&entry->timestamp, __ATOMIC_RELAXED);
    return CANRX_healthAtCurrentTime(timestamp, {message["timeout"]}U);
}}
""")
    write("\n")
    for bus in rx_store_buses:
        for message in bus["stored"]:
            write(f"""\

static void CANRX_{bus["upper"]}_store_{message["name"]}(CANRX_{bus["upper"]}_messages_S* msgrx, const CAN_data_T *const m{message["arg"]})
{{
""")
            if message["unused_payload"]:
                write("    UNUSED(m);\n")
            write("    uint32_t irq = YAMCAN_PREEMPT_DISABLE();\n")
            if message["validate"]:
                write("    bool valid = true;\n")
            if message["counter"]:
                write(f"""\

    uint8_t oldCount = {message["counter"]["slot"]};
    const {message["counter"]["c_type"]} newCount = {message["counter"]["decoder"]}(m->u8, {message["counter"]["bit"]}U);
    YAMCAN_CACHE_STORE({message["counter"]["slot"]}, newCount);
    if (!((newCount == oldCount + 1) ||
          ((oldCount == {message["counter"]["mask"]}U) && (newCount == 0U))))
    {{
        valid = false;
    }}
""")
            if message["checksum"]:
                write(f"""\

    const uint64_t received_checksum = {message["checksum"]["decoder"]}_raw(m->u8, {message["checksum"]["bit"]}U);
    YAMCAN_CACHE_STORE({message["checksum"]["slot"]}, {message["checksum"]["decoder"]}_fromRaw(received_checksum));
    if (received_checksum != {message["expected_checksum"]})
    {{
        valid = false;
    }}
""")
            write("\n")
            if message["validate"]:
                write("""\
    if (!valid)
    {
        YAMCAN_PREEMPT_ENABLE(irq);
        return;
    }
""")
            write("\n")
            if message["has_fields"]:
                if message["read"]["seen"]:
                    write(f"""\
#if YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_LAZY
    {message["store_slot"]}.seen = true;
#endif
""")
                if not message["raw"]:
                    write(f"""\
#if YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_LAZY
    memcpy({message["store_slot"]}.payload, m->u8, {message["length"]}U);
#endif
""")
                write(f"""\
#if YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_EAGER
    CANRX_{bus["upper"]}_{message["name"]}_values_S values;
    CANRX_{bus["upper"]}_unpack_{message["name"]}(m->u8, &values);
""")
                for member in message["members"]:
                    write(
                        f'    YAMCAN_CACHE_STORE({message["store_slot"]}.values.{member}, values.{member});\n'
                    )
                write("#endif\n")
            for field in message["multi_source"]:
                write(
                    f'    YAMCAN_CACHE_STORE({field["slot"]}, {field["decoder"]}(m->u8, {field["bit"]}U));\n'
                )
            write(
                f'    __atomic_store_n(&{message["store_slot"]}.timestamp, YAMCAN_GET_TIME_MS(), __ATOMIC_RELAXED);\n'
            )
            if message["raw"]:
                write(f'    {message["store_slot"]}.raw = *m;\n')
            if message["bridged"]:
                write(
                    f'    __atomic_store_n(&{message["store_slot"]}.new_message, true, __ATOMIC_RELAXED);\n'
                )
            write("""\
    YAMCAN_PREEMPT_ENABLE(irq);
}
""")
    write("""\

void CANRX_storeFrame(const CAN_frame_S *message)
{
    if (message->rtr || message->len > sizeof(message->data))
    {
        return;
    }
""")
    for bus in rx_store_buses:
        if bus["frames"]:
            write(f"""\
    if (message->bus == CAN_BUS_{bus["upper"]})
    {{
        switch (message->id)
        {{
""")
            for frame in bus["frames"]:
                write(f"""\
            case {frame["id"]}:
                if (message->len >= {frame["length"]}U)
                {{
                    CANRX_{bus["upper"]}_store_{frame["store"]}(&CANRX_{bus["upper"]}_messages, &message->data{frame["index_arg"]});
                }}
                return;
""")
            write("""\
            default:
                break;
        }
    }
""")
    write("""\
}

""")
    return "".join(parts)


def rx_store_header(context: CStoreContext) -> str:
    rx_store_buses = context["rx_store_buses"]
    parts: list[str] = []
    write = parts.append
    write("""\
/*
 * RxStore_generated.h
 * CAN receive accessors and dispatch declarations.
 */

#pragma once

/******************************************************************************
 *                             I N C L U D E S
 ******************************************************************************/

#include "YamcanNetwork.h"
#include "Utility.h"
#include "YamcanShared.h"

/******************************************************************************
 *                              D E F I N E S
 ******************************************************************************/

""")
    for bus in rx_store_buses:
        write(f'#define {bus["prefix"]}_messages (g_yamcan->{bus["name"]}_messages)\n')
    write("""\

/******************************************************************************
 *            P U B L I C  F U N C T I O N  P R O T O T Y P E S
 ******************************************************************************/

// Message health
""")
    for bus in rx_store_buses:
        for message in bus["stored"]:
            write(
                f'CANRX_MESSAGE_health_E {bus["prefix"]}_getHealth_{message["name"]}({message["health_arg"]});\n'
            )
    write("""\

// Message getters
""")
    for bus in rx_store_buses:
        for message in bus["stored"]:
            if message["has_getter"]:
                write(
                    f'CANRX_MESSAGE_health_E {bus["prefix"]}_getMessage_{message["name"]}({message["values_arg"]}{message["arg"]});\n'
                )
    write("""\

// Signal getters
""")
    for bus in rx_store_buses:
        for getter in bus["getters"]:
            write(
                f'CANRX_MESSAGE_health_E {bus["prefix"]}_get_{getter["member"]}({getter["c_type"]} * const val{getter["arg"]});\n'
            )
    write("""\

// Store an incoming frame using its received DLC.
void CANRX_storeFrame(const CAN_frame_S *message);

/******************************************************************************
 *                       I N L I N E  A C C E S S O R S
 ******************************************************************************/
""")
    for bus in rx_store_buses:
        for frame in bus["frames"]:
            if frame["raw"]:
                write(f"""\

static inline CAN_data_T* CANRX_{bus["upper"]}_rawMessage_{frame["name"]}(void)
{{
    return &{frame["slot"]}.raw;
}}
""")
            if frame["bridged"]:
                write(f"""\

static inline bool CANRX_{bus["upper"]}_rawBridgeWaiting_{frame["name"]}(void)
{{
    return __atomic_load_n(&{frame["slot"]}.new_message, __ATOMIC_RELAXED);
}}

static inline void CANRX_{bus["upper"]}_setRawBridgeWaiting_{frame["name"]}(bool val)
{{
    __atomic_store_n(&{frame["slot"]}.new_message, val, __ATOMIC_RELAXED);
}}
""")
    return "".join(parts)


def tx_schedule(context: TxSchedule, packers: str) -> str:
    forwarded = context["forwarded"]
    has_injection = context["has_injection"]
    injected = context["injected"]
    tx_buses = context["tx_buses"]
    parts: list[str] = []
    write = parts.append
    write("""\
/**
 * TxSchedule_generated.c
 * Application bindings, injection slots, and transmit schedule.
 */

/******************************************************************************
 *                             I N C L U D E S
 ******************************************************************************/

#include "YamcanConfig.h"

#ifdef YAMCAN_TX_SUBMIT
#include "MessagePack_private.h"
#include "YamcanTx.h"
#include "YamcanRxStore.h"
#include "CANIO_componentSpecific.h"
#include "YamcanTx_private.h"
#include "TemporaryStubbing.h"

/******************************************************************************
 *                  I N J E C T E D   M E S S A G E S
 ******************************************************************************/
""")
    if has_injection:
        write("""\
enum {
    CANTX_INJECT_EMPTY,
    CANTX_INJECT_WRITING,
    CANTX_INJECT_READY,
};

typedef struct
{
    CAN_data_T raw;
    uint8_t    state;
} CANTX_injectedMessage_S;

static bool inject_payload(CANTX_injectedMessage_S *slot, const CAN_data_T *data)
{
    uint8_t empty = CANTX_INJECT_EMPTY;
    if (!__atomic_compare_exchange_n(&slot->state, &empty, CANTX_INJECT_WRITING,
                                     false, __ATOMIC_ACQUIRE, __ATOMIC_RELAXED))
    {
        return false;
    }
    slot->raw = *data;
    __atomic_store_n(&slot->state, CANTX_INJECT_READY, __ATOMIC_RELEASE);
    return true;
}
""")
    write("\n")
    for message in injected:
        write(f"""\
static CANTX_injectedMessage_S {message["injection"]};

bool CANTX_isInjectionPending_{message["prefix"]}(void)
{{
    return __atomic_load_n(&{message["injection"]}.state, __ATOMIC_ACQUIRE) != CANTX_INJECT_EMPTY;
}}
""")
    write("""\
bool CANTX_inject(const CAN_frame_S *message)
{
""")
    if has_injection:
        write("""\
    if (message->rtr)
    {
        return false;
    }
""")
        for message in injected:
            write(f"""\
    if (message->bus == CAN_BUS_{message["bus"]} && message->id == {message["id_macro"]} &&
        message->len == {message["length"]}U)
    {{
        return inject_payload(&{message["injection"]}, &message->data);
    }}
""")
    else:
        write("    (void)message;\n")
    write("""\
    return false;
}

""")
    for bus, name in forwarded:
        write(f"""\
static bool YAMCAN_forward_{bus}_{name}(CAN_data_T *message, uint8_t counter)
{{
    (void)counter;
    if (!CANRX_get_bridgeWaiting({bus}, {name}))
    {{
        return false;
    }}

    uint32_t irq = YAMCAN_PREEMPT_DISABLE();
    // The TX scheduler is the sole consumer. RX can only publish a newer frame.
    *message = *CANRX_get_rawMessage({bus}, {name});
    CANRX_set_bridgeWaiting({bus}, {name}, false);
    YAMCAN_PREEMPT_ENABLE(irq);
    return true;
}}

""")
    write("""\
static void retry_forward(CAN_bus_E bus, uint32_t id)
{
    // RX retains the latest raw frame. Re-arm its slot without overwriting it.
""")
    for dest in tx_buses:
        if dest["retry"]:
            write(f"""\
    if (bus == CAN_BUS_{dest["name"]})
    {{
        switch (id)
        {{
""")
            for message in dest["retry"]:
                write(f"""\
        case {message["id_macro"]}:
            CANRX_set_bridgeWaiting({message["origin"]}, {message["name"]}, true);
            break;
""")
            write("""\
        default:
            break;
        }
    }
""")
    write(f"    (void)bus;\n    (void)id;\n}}\n\n{packers}")
    for bus in tx_buses:
        write(f"""\

static busTable_S {bus["name"]}_table[] = {{
""")
        for table in bus["tables"]:
            write(f"""\
    {{
        .packTable = {table["name"]},
        .packTableLength = COUNTOF({table["name"]}),
        .period = {table["period"]}U,
        .counter = 0U,
        .index = 0U,
        .lastTimestamp = 0U,
    }},
""")
        write("};\n")
    write("""\

static const canTable_S CAN_table[CAN_BUS_COUNT] = {
""")
    for bus in tx_buses:
        write(f"""\
    [CAN_BUS_{bus["name"]}] = {{
        .busTable = {bus["name"]}_table,
        .busTableLength = COUNTOF({bus["name"]}_table),
    }},
""")
    write("""\
};

// Only the scheduler consumes injected commands. Producers may publish again
// once the transport accepts the pending payload.
static void accept_injection(CAN_bus_E bus, uint32_t id)
{
""")
    for message in injected:
        write(f"""\
    if (bus == CAN_BUS_{message["bus"]} && id == {message["id_macro"]})
    {{
        __atomic_store_n(&{message["injection"]}.state, CANTX_INJECT_EMPTY, __ATOMIC_RELEASE);
    }}
""")
    write("""\
    (void)bus;
    (void)id;
}

void CANTX_init(uint32_t now_ms)
{
    for (CAN_bus_E bus = 0U; bus < CAN_BUS_COUNT; bus++)
    {
        for (uint8_t i = 0U; i < CAN_table[bus].busTableLength; ++i)
        {
            busTable_S *table = &CAN_table[bus].busTable[i];
            table->index = 0U;
            table->counter = 0U;
            table->lastTimestamp = now_ms;
        }
    }
""")
    for message in injected:
        write(
            f'    __atomic_store_n(&{message["injection"]}.state, CANTX_INJECT_EMPTY, __ATOMIC_RELEASE);\n'
        )
    write("}\n\n")
    write("""\
bool CANTX_step(CAN_bus_E bus, uint32_t now_ms)
{
    CAN_frame_S message;
    busTable_S *table = YAMCAN_nextScheduledFrame(CAN_table, bus, now_ms, &message);
    if (table == NULL)
    {
        return false;
    }
    const uint32_t id = message.id;
    if (!YAMCAN_TX_SUBMIT(&message))
    {
        retry_forward(bus, id);
        return false;
    }
    accept_injection(bus, id);
    ++table->index;
    return true;
}
""")
    write("#endif // YAMCAN_TX_SUBMIT\n")
    return "".join(parts)


def yamcan_shared(context: CStoreContext) -> str:
    rx_store_buses = context["rx_store_buses"]
    parts: list[str] = []
    write = parts.append
    write("""\
/*
 * YamcanShared.h
 * Shared memory layout for yamcan RX state.
 */

#pragma once

/******************************************************************************
 *                             I N C L U D E S
 ******************************************************************************/

#include <assert.h>
#include <stdint.h>

#include "YamcanConfig.h"
#include "RxTypes_generated.h"

#ifndef YAMCAN_SHARED_SECTION
#define YAMCAN_SHARED_SECTION
#endif

/******************************************************************************
 *                           S H A R E D  S T A T E
 ******************************************************************************/

static_assert(YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_EAGER || YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_LAZY,
              "Select an RX decode mode in YamcanConfig.h");

""")
    for bus in rx_store_buses:
        write("""\
typedef struct
{
""")
        for signal in bus["shared_signals"]:
            write(
                f'    {signal["c_type"]} signal_{signal["member"]}{signal["array"]}; // [{signal["unit"]}] {signal["description"]}\n'
            )
        for message in bus["stored"]:
            write("""\
    struct {
        uint32_t timestamp;
""")
            if message["has_fields"]:
                if message["read"]["seen"]:
                    write("""\
#if YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_LAZY
        bool seen;
#endif
""")
                write(f"""\
#if YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_EAGER
        {message["values_type"]} values;
#endif
""")
                if not message["raw"]:
                    write(f"""\
#if YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_LAZY
        uint8_t payload[{message["length"]}U];
#endif
""")
            if message["raw"]:
                write("        CAN_data_T raw;\n")
            if message["bridged"]:
                write("        bool new_message;\n")
            write(f'    }} {message["name"]}{message["array"]};\n')
        write(f'}} CANRX_{bus["upper"]}_messages_S;\n')
    write("""\

typedef struct {
    uint32_t seq;
""")
    for bus in rx_store_buses:
        write(f'    CANRX_{bus["upper"]}_messages_S {bus["name"]}_messages;\n')
    write("""\
} YamcanShared;

extern YamcanShared *g_yamcan;

void YAMCAN_shared_init_static(void);
int YAMCAN_shared_init_shm(const char *name);
""")
    return "".join(parts)
