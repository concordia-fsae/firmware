<%namespace file="message_unpack.mako" import="payload_decoders, expected_checksum"/>\
<%def name="read_payload(node, bus, msg, seen=False, byte_offset=None, count=None)">\
<%
    prefix = f"CANRX_{bus.upper()}"
    index = '[nodeId]' if msg.node_ref.duplicateNode else ''
    name = msg.rx_name()
    src = f"entry->{'raw.u8' if node.rx_has_raw_frame(bus, msg) else 'payload'}"
    if byte_offset is not None:
        src = f"({src} + {byte_offset})"
%>\
    uint32_t irq = YAMCAN_startRead();
<%message_entry(prefix, name, index)%>\
    memcpy(payload, ${src}, ${msg.length_bytes if count is None else count}U);
%if seen:
    bool seen = entry->seen;
%endif
    CANRX_MESSAGE_health_E health = YAMCAN_finishRead(irq, &entry->timestamp, ${int(msg.timeout_period_ms)}U);
</%def>\
<%def name="message_entry(prefix, message, index)">\
<% slot = f"{prefix}_messages.{message}{index}" %>\
    __typeof__(${slot}) *entry = ${f"{prefix}_entry_{message}(nodeId)" if index else f"&{slot}"};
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

<%payload_decoders(nodes)%>\
<%
    received_messages = [(node, bus, msg) for node in nodes for bus in node.on_buses
                         for msg in node.received_msgs.values() if (bus, msg.name) in node.rx_fields_by_source
                         and not (msg.node_ref.duplicateNode and msg.node_ref.offset)]
%>\
%if received_messages:
static CANRX_MESSAGE_health_E CANRX_healthAtCurrentTime(uint32_t timestamp, uint32_t timeout)
{
    return CANRX_healthFromTimestamp(timestamp, YAMCAN_GET_TIME_MS(), timeout);
}

%endif
%if any(node.rx_fields_by_source[bus, msg.name] or node.rx_has_raw_frame(bus, msg) for node, bus, msg in received_messages):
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

%for node in nodes:
  %for bus in node.on_buses:

<% shared_getters = {} %>\
%for msg in node.received_msgs.values():
<%
    duplicate = msg.node_ref.duplicateNode
    if (bus, msg.name) not in node.rx_fields_by_source or (duplicate and msg.node_ref.offset):
        continue
    msg_name = msg.rx_name()
    arg = ', uint8_t nodeId' if duplicate else ''
    index = '[nodeId]' if duplicate else ''
%>\
<%
    fields = node.rx_value_fields(bus, msg)
    raw = node.rx_has_raw_frame(bus, msg)
    seen = any(field.offset for field in fields)
    length = msg.length_bytes
    prefix = f"CANRX_{bus.upper()}"
%>\
<%
    # Signals with identical conversion and a single-byte wire window can
    # share a typed reader. Each public getter supplies its own bit position.
    groups = {}
    for field in node.rx_single_source_fields(bus, msg):
        width = field.native_representation.bit_width
        if field.start_bit % 8 + width <= 8:
            key = (field.c_type, width, field.native_representation.signedness,
                   field.scale, field.offset, field.is_boolean(), field.datatype)
            groups.setdefault(key, []).append(field)
%>\
%if duplicate:
static __typeof__(${prefix}_messages.${msg_name}[0]) *${prefix}_entry_${msg_name}(uint8_t nodeId)
{
    return &${prefix}_messages.${msg_name}[nodeId];
}
%endif
%for group in groups.values():
    %if len(group) >= 3:
<%
    first = group[0]
    reader = f"{prefix}_readField_{msg.rx_name(first.name)}"
    for field in group:
        shared_getters[field.name] = reader
%>\
#if YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_LAZY
static CANRX_MESSAGE_health_E ${reader}(${first.c_type} *val, unsigned bit${arg})
{
    uint8_t payload[1];
<%read_payload(node, bus, msg, bool(first.offset), "bit / 8U", 1)%>\
    const uint8_t bits = (uint8_t)(payload[0] >> (bit % 8U));
    *val = ${'seen ? ' if first.offset else ''}${prefix}_decode_${msg.rx_name(first.name)}(&bits, 0U)${' : 0' if first.offset else ''};
    return health;
}
#endif
    %endif
%endfor
%if fields:
CANRX_MESSAGE_health_E ${prefix}_getMessage_${msg_name}(${prefix}_${msg_name}_values_S *val${arg})
{
#if YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_LAZY
    uint8_t payload[${length}U];
<%read_payload(node, bus, msg, seen)%>\
    %if seen:
    if (!seen)
    {
        *val = (${prefix}_${msg_name}_values_S){0};
        return health;
    }
    %endif
    ${prefix}_unpack_${msg_name}(payload, val);
    return health;
#else
    uint32_t irq = YAMCAN_startRead();
<%message_entry(prefix, msg_name, index)%>\
    *val = entry->values;
    return YAMCAN_finishRead(irq, &entry->timestamp, ${int(msg.timeout_period_ms)}U);
#endif
}
%elif raw:
CANRX_MESSAGE_health_E ${prefix}_getMessage_${msg_name}(uint8_t payload[${length}U]${arg})
{
<%read_payload(node, bus, msg)%>\
    return health;
}
%endif
%endfor

    %for signal, sig, sources in node.rx_signals(bus):
<%
  duplicate = sig.message_ref.node_ref.duplicateNode
  arg = ', uint8_t nodeId' if duplicate else ''
  index = '[nodeId]' if duplicate else ''
  sig_name = sig.message_ref.rx_name(signal)
  msg_name = sig.message_ref.rx_name()
%>\
<%
  source = sources[0]
  field = source.signal_objs[signal]
  deferred = field in node.rx_single_source_fields(bus, source)
  received = bool(field.offset)
%>\

CANRX_MESSAGE_health_E CANRX_${bus.upper()}_get_${sig_name}(${sig.c_type} * const val${arg})
{
<%
  slot = f"CANRX_{bus.upper()}_messages.signal_{sig_name}{index}"
  if deferred:
    slot = f"entry->values.{sig_name}"
%>\
%if deferred:
#if YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_LAZY
    %if signal in shared_getters:
    return ${shared_getters[signal]}(val, ${field.start_bit}U${', nodeId' if duplicate else ''});
    %else:
<%
    byte, shift = divmod(field.start_bit, 8)
    count = (shift + field.native_representation.bit_width + 7) // 8
%>\
    uint8_t payload[${count}U];
<%read_payload(node, bus, source, received, f"{byte}U", count)%>\
    *val = ${'seen ? ' if received else ''}CANRX_${bus.upper()}_decode_${sig_name}(payload, ${shift}U)${' : 0' if received else ''};
    return health;
    %endif
#else
%endif
<%message_entry("CANRX_" + bus.upper(), msg_name, index)%>\
    if (YAMCAN_CACHE_LOCK_FREE(${slot}))
    {
        __atomic_load(&${slot}, val, __ATOMIC_RELAXED);
        return CANRX_healthAtCurrentTime(__atomic_load_n(&entry->timestamp, __ATOMIC_RELAXED), ${int(sig.message_ref.timeout_period_ms)}U);
    }
    uint32_t irq = YAMCAN_startRead();
    *val = ${slot};
    return YAMCAN_finishRead(irq, &entry->timestamp, ${int(sig.message_ref.timeout_period_ms)}U);
%if deferred:
#endif
%endif
}
    %endfor
  %endfor
%endfor

%for node in nodes:
  %for bus in node.on_buses:
    %for message in node.received_msgs:
      %if (bus, message) in node.rx_fields_by_source:
<%
  duplicate = node.received_msgs[message].node_ref.duplicateNode
  if duplicate and node.received_msgs[message].node_ref.offset != 0:
    continue
  arg = 'uint8_t nodeId' if duplicate else 'void'
  index = '[nodeId]' if duplicate else ''
  msg_name = node.received_msgs[message].rx_name()
%>\

CANRX_MESSAGE_health_E CANRX_${bus.upper()}_getHealth_${msg_name}(${arg})
{
<%message_entry("CANRX_" + bus.upper(), msg_name, index)%>\
    const uint32_t timestamp = __atomic_load_n(&entry->timestamp, __ATOMIC_RELAXED);
    return CANRX_healthAtCurrentTime(timestamp, ${int(node.received_msgs[message].timeout_period_ms)}U);
}
      %endif
    %endfor
  %endfor
%endfor

%for node in nodes:
  %for bus in node.on_buses:
    %for message in node.received_msgs:
      %if (bus, message) in node.rx_fields_by_source:
<%
  duplicate = node.received_msgs[message].node_ref.duplicateNode
  offset = node.received_msgs[message].node_ref.offset
  if duplicate and offset != 0:
    continue
  msg_name = node.received_msgs[message].rx_name()
  arg = ', uint8_t nodeId' if duplicate else ''
  index = '[nodeId]' if duplicate else ''
%>\

static void CANRX_${bus.upper()}_store_${msg_name}(CANRX_${bus.upper()}_messages_S* msgrx, const CAN_data_T *const m${arg})
{
    %if not node.rx_fields_by_source[bus, message] and not node.rx_has_raw_frame(bus, node.received_msgs[message]):
    UNUSED(m);
    %endif
    uint32_t irq = YAMCAN_PREEMPT_DISABLE();
<%
    msg = node.received_msgs[message]
    fields = node.rx_value_fields(bus, msg)
    counter = msg.counter_sig
    checksum = msg.checksum_sig
    def member(field):
        return f"msgrx->signal_{msg.rx_name(field.name)}{index}"
    def store(field, value):
        return f"YAMCAN_CACHE_STORE({member(field)}, {value});"
    def decoder(field):
        return f"CANRX_{bus.upper()}_decode_{node.rx_decoder_name(bus, msg, field)}"
%>\
%if counter or checksum:
    bool valid = true;
%endif
            %if counter is not None:

    uint8_t oldCount = ${member(counter)};
    const ${counter.c_type} newCount = ${decoder(counter)}(m->u8, ${counter.start_bit}U);
    ${store(counter, "newCount")}
    if (!((newCount == oldCount + 1) ||
          ((oldCount == ${2**counter.native_representation.bit_width - 1}U) && (newCount == 0U))))
    {
        valid = false;
    }
            %endif
            %if checksum is not None:

    const uint64_t received_checksum = ${decoder(checksum)}_raw(m->u8, ${checksum.start_bit}U);
    ${store(checksum, decoder(checksum) + "_fromRaw(received_checksum)")}
    if (received_checksum != ${expected_checksum(bus, msg, "m->u8")})
    {
        valid = false;
    }
            %endif

%if counter or checksum:
    if (!valid)
    {
        YAMCAN_PREEMPT_ENABLE(irq);
        return;
    }
%endif

%if fields:
<%
    save_payload = not node.rx_has_raw_frame(bus, msg)
    save_seen = any(f.offset for f in fields)
%>\
    %if save_seen:
#if YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_LAZY
    msgrx->${msg_name}${index}.seen = true;
#endif
    %endif
    %if save_payload:
#if YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_LAZY
    memcpy(msgrx->${msg_name}${index}.payload, m->u8, ${msg.length_bytes}U);
#endif
    %endif
#if YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_EAGER
    CANRX_${bus.upper()}_${msg_name}_values_S values;
    CANRX_${bus.upper()}_unpack_${msg_name}(m->u8, &values);
    %for field in fields:
    YAMCAN_CACHE_STORE(msgrx->${msg_name}${index}.values.${msg.rx_name(field.name)}, values.${msg.rx_name(field.name)});
    %endfor
#endif
%endif
%for field in fields:
    %if field not in (counter, checksum) and len(node.rx_sources(bus, field.name)) > 1:
    ${store(field, decoder(field) + f"(m->u8, {field.start_bit}U)")}
    %endif
%endfor
    __atomic_store_n(&msgrx->${msg_name}${index}.timestamp, YAMCAN_GET_TIME_MS(), __ATOMIC_RELAXED);
            %if node.rx_has_raw_frame(bus, msg):
    msgrx->${msg_name}${index}.raw = *m;
            %endif
            %if (bus, message) in node.bridged_rx_messages:
    __atomic_store_n(&msgrx->${msg_name}${index}.new_message, true, __ATOMIC_RELAXED);
            %endif
    YAMCAN_PREEMPT_ENABLE(irq);
}
      %endif
    %endfor
  %endfor

void CANRX_storeFrame(const CAN_frame_S *message)
{
    if (message->rtr || message->len > sizeof(message->data))
    {
        return;
    }
  %for bus in node.on_buses:
<% messages = list(node.rx_messages(bus)) %>\
    %if messages:
    if (message->bus == CAN_BUS_${bus.upper()})
    {
        switch (message->id)
        {
      %for msg in messages:
<% index_arg = f", {msg.node_ref.offset}" if msg.node_ref.duplicateNode else "" %>\
            case CAN_${bus.upper()}_${msg.name}_ID:
                if (message->len >= ${msg.length_bytes}U)
                {
                    CANRX_${bus.upper()}_store_${msg.rx_name()}(&CANRX_${bus.upper()}_messages, &message->data${index_arg});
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

%endfor

