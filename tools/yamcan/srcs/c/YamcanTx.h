// CAN signal packing, message injection, and scheduled forwarding.
#pragma once

#include "MessagePack_generated.h"
#include "TxSchedule_generated.h"
#include "Utility.h"

/******************************************************************************
 *                              D E F I N E S
 ******************************************************************************/

#define CANTX_isInjectionPending(bus, message)    (JOIN(JOIN3(CANTX_isInjectionPending_, bus, _), message)())
#define CANTX_inject(bus, message, m)             (JOIN(JOIN3(CANTX_inject_, bus, _), message)(m))
