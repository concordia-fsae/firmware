<%namespace file="message_pack.mako" import = "*"/>\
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
#include "TemporaryStubbing.h"

/******************************************************************************
 *                  I N J E C T E D   M E S S A G E S
 ******************************************************************************/
\
%if any(msg.injected_tx for node in nodes for msg in node.messages.values()):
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
%endif

%for node in nodes:
  %for bus in node.on_buses:
    %for msg in node.messages.values():
      %if bus in msg.source_buses and msg.injected_tx:
static CANTX_injectedMessage_S CANTX_inject_${bus.upper()}_${msg.name}_state;

bool CANTX_isInjectionPending_${bus.upper()}_${msg.name}(void)
{
    return __atomic_load_n(&CANTX_inject_${bus.upper()}_${msg.name}_state.state, __ATOMIC_ACQUIRE) != CANTX_INJECT_EMPTY;
}
      %endif
    %endfor
  %endfor
%endfor
bool CANTX_inject(const CAN_frame_S *message)
{
%if any(msg.injected_tx for node in nodes for msg in node.messages.values()):
    if (message->rtr)
    {
        return false;
    }
%for node in nodes:
  %for bus in node.on_buses:
    %for msg in node.messages.values():
      %if bus in msg.source_buses and msg.injected_tx:
    if (message->bus == CAN_BUS_${bus.upper()} && message->id == CAN_${bus.upper()}_${msg.tx_id_name()}_ID &&
        message->len == ${msg.length_bytes}U)
    {
        return inject_payload(&CANTX_inject_${bus.upper()}_${msg.name}_state, &message->data);
    }
      %endif
    %endfor
  %endfor
%endfor
%else:
    (void)message;
%endif
    return false;
}

%for node in nodes:
  %for msg in node.scheduled_forwarded_messages():
<%
    bus = msg.origin_bus.upper()
%>\
static bool YAMCAN_forward_${bus}_${msg.name}(CAN_data_T *message, uint8_t counter)
{
    (void)counter;
    if (!CANRX_get_bridgeWaiting(${bus}, ${msg.name}))
    {
        return false;
    }

    uint32_t irq = YAMCAN_PREEMPT_DISABLE();
    // The TX scheduler is the sole consumer. RX can only publish a newer frame.
    *message = *CANRX_get_rawMessage(${bus}, ${msg.name});
    CANRX_set_bridgeWaiting(${bus}, ${msg.name}, false);
    YAMCAN_PREEMPT_ENABLE(irq);
    return true;
}

  %endfor
static void retry_forward(CAN_bus_E bus, uint32_t id)
{
    // RX retains the latest raw frame. Re-arm its slot without overwriting it.
    %for dest in node.on_buses:
<% forwarded = [msg for msg in node.scheduled_forwarded_messages() if dest in msg.source_buses] %>\
      %if forwarded:
    if (bus == CAN_BUS_${dest.upper()})
    {
        switch (id)
        {
        %for msg in forwarded:
        case CAN_${dest.upper()}_${msg.tx_id_name()}_ID:
            CANRX_set_bridgeWaiting(${msg.origin_bus.upper()}, ${msg.name}, true);
            break;
        %endfor
        default:
            break;
        }
    }
      %endif
    %endfor
    (void)bus;
    (void)id;
}
%endfor

%for node in nodes:
  %for bus in node.on_buses:
    %for cycle_time, msgs in node.messages_by_cycle_time().items():
      %for msg in msgs:
        %if bus in msg.source_buses and not msg.from_bridge:
<%make_packfn(bus, msg)%>\
        %endif
      %endfor
<%make_packtable(bus, msgs, cycle_time)%>\
    %endfor
  %endfor
  %for bus in node.on_buses:

static busTable_S ${bus.upper()}_table[] = {
    %for cycle_time, msgs in node.messages_by_cycle_time().items():
    {
        .packTable = ${bus.upper()}_packTable_${cycle_time}ms,
        .packTableLength = COUNTOF(${bus.upper()}_packTable_${cycle_time}ms),
        .period = ${cycle_time}U,
        .counter = 0U,
        .index = 0U,
        .lastTimestamp = 0U,
    },
    %endfor
};
  %endfor

static const canTable_S CAN_table[CAN_BUS_COUNT] = {
  %for bus in node.on_buses:
    [CAN_BUS_${bus.upper()}] = {
        .busTable = ${bus.upper()}_table,
        .busTableLength = COUNTOF(${bus.upper()}_table),
    },
  %endfor
};
%endfor

// Only the scheduler consumes injected commands. Producers may publish again
// once the transport accepts the pending payload.
static void accept_injection(CAN_bus_E bus, uint32_t id)
{
%for node in nodes:
  %for bus in node.on_buses:
    %for msg in node.messages.values():
      %if bus in msg.source_buses and msg.injected_tx:
    if (bus == CAN_BUS_${bus.upper()} && id == CAN_${bus.upper()}_${msg.tx_id_name()}_ID)
    {
        __atomic_store_n(&CANTX_inject_${bus.upper()}_${msg.name}_state.state, CANTX_INJECT_EMPTY, __ATOMIC_RELEASE);
    }
      %endif
    %endfor
  %endfor
%endfor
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
%for node in nodes:
  %for bus in node.on_buses:
    %for msg in node.messages.values():
      %if bus in msg.source_buses and msg.injected_tx:
    __atomic_store_n(&CANTX_inject_${bus.upper()}_${msg.name}_state.state, CANTX_INJECT_EMPTY, __ATOMIC_RELEASE);
      %endif
    %endfor
  %endfor
%endfor
}

bool CANTX_step(CAN_bus_E bus, uint32_t now_ms)
{
    if ((unsigned)bus >= CAN_BUS_COUNT)
    {
        return false;
    }
    for (uint8_t i = 0U; i < CAN_table[bus].busTableLength; ++i)
    {
        busTable_S *table = &CAN_table[bus].busTable[i];
        if (table->index == table->packTableLength)
        {
            const uint32_t elapsed = now_ms - table->lastTimestamp;
            if (elapsed == 0U || elapsed < table->period)
            {
                continue;
            }
            table->index = 0U;
            ++table->counter;
            table->lastTimestamp = now_ms;
        }

        while (table->index < table->packTableLength)
        {
            const packTable_S *entry = &table->packTable[table->index];
            CAN_frame_S message = { .bus = bus, .id = entry->id, .len = entry->len };
            if (!entry->pack(&message.data, table->counter))
            {
                ++table->index;
                continue;
            }
            if (!YAMCAN_TX_SUBMIT(&message))
            {
                retry_forward(bus, entry->id);
                return false;
            }
            accept_injection(bus, entry->id);
            ++table->index;
            return true;
        }
    }
    return false;
}
#endif // YAMCAN_TX_SUBMIT
