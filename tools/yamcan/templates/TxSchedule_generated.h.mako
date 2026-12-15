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

%for message in injected:
bool CANTX_isInjectionPending_${message["prefix"]}(void);
%endfor
#endif // YAMCAN_TX_SUBMIT
