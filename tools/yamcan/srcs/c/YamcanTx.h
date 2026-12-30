// CAN signal packing and message injection.
#pragma once

#include "MessagePack_generated.h"
#include "Utility.h"

/******************************************************************************
 *                              D E F I N E S
 ******************************************************************************/

#define set(msg, bus, node, signal, val)          SNAKE4(set, bus, node, signal)(msg, val)
#define unsent_signal(m)                          UNUSED(m)

#define CANTX_isInjectionPending(bus, message)    (JOIN(JOIN3(CANTX_isInjectionPending_, bus, _), message)())
#define CANTX_inject(bus, message, m)             (JOIN(JOIN3(CANTX_inject_, bus, _), message)(m))
