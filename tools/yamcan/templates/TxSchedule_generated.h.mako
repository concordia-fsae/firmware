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

%for node in nodes:
  %for bus in node.on_buses:
    %for msg in node.messages.values():
      %if bus in msg.source_buses and msg.injected_tx:
bool CANTX_inject_${bus.upper()}_${msg.name}(const CAN_data_T *message);
bool CANTX_isInjectionPending_${bus.upper()}_${msg.name}(void);
      %endif
    %endfor
  %endfor
%endfor
#endif // YAMCAN_TX_SUBMIT
