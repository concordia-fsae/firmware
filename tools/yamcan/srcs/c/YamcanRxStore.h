// Retained RX messages, signal accessors, and health.
#pragma once

#include "RxStore_generated.h"

// Resolve generated accessors after expanding caller-supplied bus and field macros.
#define YAMCAN_RX_NAME_(bus, operation, field)                   CANRX_ ## bus ## _ ## operation ## _ ## field
#define YAMCAN_RX_NAME(bus, operation, field)                    YAMCAN_RX_NAME_(bus, operation, field)

#define CANRX_getHealth_func(bus, message)                       (YAMCAN_RX_NAME(bus, getHealth, message))
#define CANRX_getHealth(bus, message)                            CANRX_getHealth_func(bus, message)()
#define CANRX_getHealthDuplicate(bus, message, nodeId)           CANRX_getHealth_func(bus, message)(nodeId)

#define CANRX_get_signal_func(bus, signal)                       (YAMCAN_RX_NAME(bus, get, signal))
#define CANRX_get_signal(bus, signal, val)                       CANRX_get_signal_func(bus, signal)(val)
#define CANRX_get_signalDuplicate(bus, signal, val, nodeId)      CANRX_get_signal_func(bus, signal)(val, nodeId)

#define CANRX_get_message_func(bus, message)                     (YAMCAN_RX_NAME(bus, getMessage, message))
#define CANRX_get_message(bus, message, val)                     CANRX_get_message_func(bus, message)(val)
#define CANRX_get_messageDuplicate(bus, message, val, nodeId)    CANRX_get_message_func(bus, message)(val, nodeId)

#define CANRX_get_rawMessage(bus, message)                       YAMCAN_RX_NAME(bus, rawMessage, message)()
#define CANRX_get_bridgeWaiting(bus, message)                    YAMCAN_RX_NAME(bus, rawBridgeWaiting, message)()
#define CANRX_set_bridgeWaiting(bus, message, val)               YAMCAN_RX_NAME(bus, setRawBridgeWaiting, message)(val)

// Check a message timestamp against the application clock and timeout (milliseconds).
CANRX_MESSAGE_health_E CANRX_healthFromTimestamp(uint32_t timestamp_ms, uint32_t now_ms, uint32_t timeout_ms);
