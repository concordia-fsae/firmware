<%namespace file="message_unpack.mako" import="payload_decoders"/>\
<%def name="read_payload(record, read)">\
    uint32_t irq = YAMCAN_startRead();
${message_entry(record)}\
    memcpy(payload, ${read["source"]}, ${read["length"]}U);
%if read["seen"]:
    bool seen = entry->seen;
%endif
    CANRX_MESSAGE_health_E health = YAMCAN_finishRead(irq, &entry->timestamp, ${record["timeout"]}U);
</%def>\
<%def name="message_entry(record)">\
    __typeof__(${record["slot"]}) *entry = ${record["entry"]};
</%def>\
/*
 * RxStore_generated.c
 * Retained RX state, stream validation, and accessors.
 */

/******************************************************************************
 *                             I N C L U D E S
 ******************************************************************************/

#include "YamcanRxStore.h"
#include "YamcanUnpack.h"
#include "YamcanConfig.h"
#include "CANIO_componentSpecific.h"
#include <string.h>

/******************************************************************************
 *                          P R I V A T E  D E F I N E S
 ******************************************************************************/

#if !defined(YAMCAN_PREEMPT_DISABLE) || !defined(YAMCAN_PREEMPT_ENABLE)
#error "Define YAMCAN_PREEMPT_DISABLE() and YAMCAN_PREEMPT_ENABLE(previous) in YamcanConfig.h"
#endif

#define YAMCAN_startRead() YAMCAN_PREEMPT_DISABLE()

// The generated cache structs use the native C layout. Query the target for
// each naturally aligned scalar before selecting the unmasked read path.
<%text>#define YAMCAN_CACHE_LOCK_FREE(slot) \
    (__alignof__(slot) >= sizeof(slot) && __atomic_always_lock_free(sizeof(slot), 0))

#define YAMCAN_CACHE_STORE(slot, value) do { \
    __typeof__(slot) next = (value); \
    if (YAMCAN_CACHE_LOCK_FREE(slot)) { \
        __atomic_store(&(slot), &next, __ATOMIC_RELAXED); \
    } \
    else { \
        (slot) = next; \
    } \
} while (0)</%text>

${payload_decoders(rx_decoders)}\
%if has_received:
static CANRX_MESSAGE_health_E CANRX_healthAtCurrentTime(uint32_t timestamp, uint32_t timeout)
{
    return CANRX_healthFromTimestamp(timestamp, YAMCAN_GET_TIME_MS(), timeout);
}

%endif
%if has_snapshot:
static CANRX_MESSAGE_health_E YAMCAN_finishRead(uint32_t irq, const uint32_t *timestamp_ms, uint32_t timeout)
{
    const uint32_t timestamp = __atomic_load_n(timestamp_ms, __ATOMIC_RELAXED);
    CANRX_MESSAGE_health_E health = CANRX_healthFromTimestamp(timestamp, YAMCAN_GET_TIME_MS(), timeout);
    YAMCAN_PREEMPT_ENABLE(irq);
    return health;
}
%endif

/******************************************************************************
 *                       P U B L I C  F U N C T I O N S
 ******************************************************************************/

inline __attribute__((always_inline)) CANRX_MESSAGE_health_E CANRX_healthFromTimestamp(uint32_t timestamp_ms, uint32_t now_ms, uint32_t timeout_ms)
{
    return timestamp_ms < (now_ms - timeout_ms) ? CANRX_MESSAGE_MIA : CANRX_MESSAGE_VALID;
}

%for bus in rx_store_buses:

  %for message in bus["stored"]:
%if message["duplicate"]:
static __typeof__(${bus["prefix"]}_messages.${message["name"]}[0]) *${bus["prefix"]}_entry_${message["name"]}(uint8_t nodeId)
{
    return &${bus["prefix"]}_messages.${message["name"]}[nodeId];
}
%endif
%for reader in message["readers"]:
#if YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_LAZY
static CANRX_MESSAGE_health_E ${reader["name"]}(${reader["c_type"]} *val, unsigned bit${message["arg"]})
{
    uint8_t payload[1];
${read_payload(message, reader["read"])}\
    const uint8_t bits = (uint8_t)(payload[0] >> (bit % 8U));
    *val = ${reader["value"]};
    return health;
}
#endif
%endfor
%if message["has_fields"]:
CANRX_MESSAGE_health_E ${bus["prefix"]}_getMessage_${message["name"]}(${bus["prefix"]}_${message["name"]}_values_S *val${message["arg"]})
{
#if YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_LAZY
    uint8_t payload[${message["length"]}U];
${read_payload(message, message["read"])}\
    %if message["read"]["seen"]:
    if (!seen)
    {
        *val = (${bus["prefix"]}_${message["name"]}_values_S){0};
        return health;
    }
    %endif
    ${bus["prefix"]}_unpack_${message["name"]}(payload, val);
    return health;
#else
    uint32_t irq = YAMCAN_startRead();
${message_entry(message)}\
    *val = entry->values;
    return YAMCAN_finishRead(irq, &entry->timestamp, ${message["timeout"]}U);
#endif
}
%elif message["raw"]:
CANRX_MESSAGE_health_E ${bus["prefix"]}_getMessage_${message["name"]}(uint8_t payload[${message["length"]}U]${message["arg"]})
{
${read_payload(message, message["read"])}\
    return health;
}
%endif
%endfor

  %for getter in bus["getters"]:

CANRX_MESSAGE_health_E CANRX_${bus["upper"]}_get_${getter["member"]}(${getter["c_type"]} * const val${getter["arg"]})
{
%if getter["deferred"]:
#if YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_LAZY
    %if getter["reader"]:
    return ${getter["reader"]}(${getter["reader_args"]});
    %else:
    uint8_t payload[${getter["read"]["length"]}U];
${read_payload(getter, getter["read"])}\
    *val = ${getter["value"]};
    return health;
    %endif
#else
%endif
${message_entry(getter)}\
    if (YAMCAN_CACHE_LOCK_FREE(${getter["cache"]}))
    {
        __atomic_load(&${getter["cache"]}, val, __ATOMIC_RELAXED);
        return CANRX_healthAtCurrentTime(__atomic_load_n(&entry->timestamp, __ATOMIC_RELAXED), ${getter["timeout"]}U);
    }
    uint32_t irq = YAMCAN_startRead();
    *val = ${getter["cache"]};
    return YAMCAN_finishRead(irq, &entry->timestamp, ${getter["timeout"]}U);
%if getter["deferred"]:
#endif
%endif
}
  %endfor
%endfor

%for bus in rx_store_buses:
  %for message in bus["stored"]:

CANRX_MESSAGE_health_E CANRX_${bus["upper"]}_getHealth_${message["name"]}(${message["health_arg"]})
{
${message_entry(message)}\
    const uint32_t timestamp = __atomic_load_n(&entry->timestamp, __ATOMIC_RELAXED);
    return CANRX_healthAtCurrentTime(timestamp, ${message["timeout"]}U);
}
  %endfor
%endfor

%for bus in rx_store_buses:
  %for message in bus["stored"]:

static void CANRX_${bus["upper"]}_store_${message["name"]}(CANRX_${bus["upper"]}_messages_S* msgrx, const CAN_data_T *const m${message["arg"]})
{
    %if message["unused_payload"]:
    UNUSED(m);
    %endif
    uint32_t irq = YAMCAN_PREEMPT_DISABLE();
%if message["validate"]:
    bool valid = true;
%endif
            %if message["counter"]:

    uint8_t oldCount = ${message["counter"]["slot"]};
    const ${message["counter"]["c_type"]} newCount = ${message["counter"]["decoder"]}(m->u8, ${message["counter"]["bit"]}U);
    YAMCAN_CACHE_STORE(${message["counter"]["slot"]}, newCount);
    if (!((newCount == oldCount + 1) ||
          ((oldCount == ${message["counter"]["mask"]}U) && (newCount == 0U))))
    {
        valid = false;
    }
            %endif
            %if message["checksum"]:

    const uint64_t received_checksum = ${message["checksum"]["decoder"]}_raw(m->u8, ${message["checksum"]["bit"]}U);
    YAMCAN_CACHE_STORE(${message["checksum"]["slot"]}, ${message["checksum"]["decoder"]}_fromRaw(received_checksum));
    if (received_checksum != ${message["expected_checksum"]})
    {
        valid = false;
    }
            %endif

%if message["validate"]:
    if (!valid)
    {
        YAMCAN_PREEMPT_ENABLE(irq);
        return;
    }
%endif

%if message["has_fields"]:
    %if message["read"]["seen"]:
#if YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_LAZY
    ${message["store_slot"]}.seen = true;
#endif
    %endif
    %if not message["raw"]:
#if YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_LAZY
    memcpy(${message["store_slot"]}.payload, m->u8, ${message["length"]}U);
#endif
    %endif
#if YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_EAGER
    CANRX_${bus["upper"]}_${message["name"]}_values_S values;
    CANRX_${bus["upper"]}_unpack_${message["name"]}(m->u8, &values);
    %for member in message["members"]:
    YAMCAN_CACHE_STORE(${message["store_slot"]}.values.${member}, values.${member});
    %endfor
#endif
%endif
%for field in message["multi_source"]:
    YAMCAN_CACHE_STORE(${field["slot"]}, ${field["decoder"]}(m->u8, ${field["bit"]}U));
%endfor
    __atomic_store_n(&${message["store_slot"]}.timestamp, YAMCAN_GET_TIME_MS(), __ATOMIC_RELAXED);
            %if message["raw"]:
    ${message["store_slot"]}.raw = *m;
            %endif
            %if message["bridged"]:
    __atomic_store_n(&${message["store_slot"]}.new_message, true, __ATOMIC_RELAXED);
            %endif
    YAMCAN_PREEMPT_ENABLE(irq);
}
  %endfor
%endfor

void CANRX_storeFrame(const CAN_frame_S *message)
{
    if (message->rtr || message->len > sizeof(message->data))
    {
        return;
    }
  %for bus in rx_store_buses:
    %if bus["frames"]:
    if (message->bus == CAN_BUS_${bus["upper"]})
    {
        switch (message->id)
        {
      %for frame in bus["frames"]:
            case ${frame["id"]}:
                if (message->len >= ${frame["length"]}U)
                {
                    CANRX_${bus["upper"]}_store_${frame["store"]}(&CANRX_${bus["upper"]}_messages, &message->data${frame["index_arg"]});
                }
                return;
      %endfor
            default:
                break;
        }
    }
    %endif
  %endfor
}

## Retain the trailing separator in the generated source.
