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
%if has_injection:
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

%for message in injected:
static CANTX_injectedMessage_S ${message["injection"]};

bool CANTX_isInjectionPending_${message["prefix"]}(void)
{
    return __atomic_load_n(&${message["injection"]}.state, __ATOMIC_ACQUIRE) != CANTX_INJECT_EMPTY;
}
%endfor
bool CANTX_inject(const CAN_frame_S *message)
{
%if has_injection:
    if (message->rtr)
    {
        return false;
    }
%for message in injected:
    if (message->bus == CAN_BUS_${message["bus"]} && message->id == ${message["id_macro"]} &&
        message->len == ${message["length"]}U)
    {
        return inject_payload(&${message["injection"]}, &message->data);
    }
%endfor
%else:
    (void)message;
%endif
    return false;
}

%for bus, name in forwarded:
static bool YAMCAN_forward_${bus}_${name}(CAN_data_T *message, uint8_t counter)
{
    (void)counter;
    if (!CANRX_get_bridgeWaiting(${bus}, ${name}))
    {
        return false;
    }

    uint32_t irq = YAMCAN_PREEMPT_DISABLE();
    // The TX scheduler is the sole consumer. RX can only publish a newer frame.
    *message = *CANRX_get_rawMessage(${bus}, ${name});
    CANRX_set_bridgeWaiting(${bus}, ${name}, false);
    YAMCAN_PREEMPT_ENABLE(irq);
    return true;
}

%endfor
static void retry_forward(CAN_bus_E bus, uint32_t id)
{
    // RX retains the latest raw frame. Re-arm its slot without overwriting it.
    %for dest in tx_buses:
      %if dest["retry"]:
    if (bus == CAN_BUS_${dest["name"]})
    {
        switch (id)
        {
        %for message in dest["retry"]:
        case ${message["id_macro"]}:
            CANRX_set_bridgeWaiting(${message["origin"]}, ${message["name"]}, true);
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

%for bus in tx_buses:
  %for table in bus["tables"]:
    %for message in table["packers"]:
${make_packfn(message)}\
    %endfor
${make_packtable(table)}\
  %endfor
%endfor
%for bus in tx_buses:

static busTable_S ${bus["name"]}_table[] = {
    %for table in bus["tables"]:
    {
        .packTable = ${table["name"]},
        .packTableLength = COUNTOF(${table["name"]}),
        .period = ${table["period"]}U,
        .counter = 0U,
        .index = 0U,
        .lastTimestamp = 0U,
    },
    %endfor
};
  %endfor

static const canTable_S CAN_table[CAN_BUS_COUNT] = {
  %for bus in tx_buses:
    [CAN_BUS_${bus["name"]}] = {
        .busTable = ${bus["name"]}_table,
        .busTableLength = COUNTOF(${bus["name"]}_table),
    },
  %endfor
};

// Only the scheduler consumes injected commands. Producers may publish again
// once the transport accepts the pending payload.
static void accept_injection(CAN_bus_E bus, uint32_t id)
{
%for message in injected:
    if (bus == CAN_BUS_${message["bus"]} && id == ${message["id_macro"]})
    {
        __atomic_store_n(&${message["injection"]}.state, CANTX_INJECT_EMPTY, __ATOMIC_RELEASE);
    }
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
%for message in injected:
    __atomic_store_n(&${message["injection"]}.state, CANTX_INJECT_EMPTY, __ATOMIC_RELEASE);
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
