/*
 * YamcanTx_private.h
 * Internal scheduling shared by generated transmit tables.
 */

#pragma once

#include "YamcanNetwork.h"
#include <stddef.h>

/******************************************************************************
 *                            F U N C T I O N S
 ******************************************************************************/

// The caller advances the returned table only after the transport accepts the frame.
static inline __attribute__((always_inline)) busTable_S * YAMCAN_nextScheduledFrame(
    const canTable_S *schedule, CAN_bus_E bus, uint32_t now_ms, CAN_frame_S *message)
{
    if ((unsigned)bus >= CAN_BUS_COUNT)
    {
        return NULL;
    }
    for (uint8_t i = 0U; i < schedule[bus].busTableLength; ++i)
    {
        busTable_S *table = &schedule[bus].busTable[i];
        if (table->index == table->packTableLength)
        {
            const uint32_t elapsed = now_ms - table->lastTimestamp;
            if ((elapsed == 0U) || (elapsed < table->period))
            {
                continue;
            }
            table->index         = 0U;
            ++table->counter;
            table->lastTimestamp = now_ms;
        }

        while (table->index < table->packTableLength)
        {
            const packTable_S *entry = &table->packTable[table->index];
            *message = (CAN_frame_S){ .bus = bus, .id = entry->id, .len = entry->len };
            if (entry->pack(&message->data, table->counter))
            {
                return table;
            }
            ++table->index;
        }
    }
    return NULL;
}
