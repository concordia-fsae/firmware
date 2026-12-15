/*
 * RxStore_generated.h
 * CAN receive accessors and dispatch declarations.
 */

#pragma once

/******************************************************************************
 *                             I N C L U D E S
 ******************************************************************************/

#include "YamcanNetwork.h"
#include "Utility.h"
#include "YamcanShared.h"

/******************************************************************************
 *                              D E F I N E S
 ******************************************************************************/

%for bus in rx_store_buses:
#define ${bus["prefix"]}_messages (g_yamcan->${bus["name"]}_messages)
%endfor

/******************************************************************************
 *            P U B L I C  F U N C T I O N  P R O T O T Y P E S
 ******************************************************************************/

// Message health
%for bus in rx_store_buses:
  %for message in bus["stored"]:
CANRX_MESSAGE_health_E ${bus["prefix"]}_getHealth_${message["name"]}(${message["health_arg"]});
  %endfor
%endfor

// Message getters
%for bus in rx_store_buses:
  %for message in bus["stored"]:
    %if message["has_getter"]:
CANRX_MESSAGE_health_E ${bus["prefix"]}_getMessage_${message["name"]}(${message["values_arg"]}${message["arg"]});
    %endif
  %endfor
%endfor

// Signal getters
%for bus in rx_store_buses:
  %for getter in bus["getters"]:
CANRX_MESSAGE_health_E ${bus["prefix"]}_get_${getter["member"]}(${getter["c_type"]} * const val${getter["arg"]});
  %endfor
%endfor

// Store an incoming frame using its received DLC.
void CANRX_storeFrame(const CAN_frame_S *message);

/******************************************************************************
 *                       I N L I N E  A C C E S S O R S
 ******************************************************************************/
%for bus in rx_store_buses:
  %for frame in bus["frames"]:
    %if frame["raw"]:

static inline CAN_data_T* CANRX_${bus["upper"]}_rawMessage_${frame["name"]}(void)
{
    return &${frame["slot"]}.raw;
}
    %endif
    %if frame["bridged"]:

static inline bool CANRX_${bus["upper"]}_rawBridgeWaiting_${frame["name"]}(void)
{
    return __atomic_load_n(&${frame["slot"]}.new_message, __ATOMIC_RELAXED);
}

static inline void CANRX_${bus["upper"]}_setRawBridgeWaiting_${frame["name"]}(bool val)
{
    __atomic_store_n(&${frame["slot"]}.new_message, val, __ATOMIC_RELAXED);
}
    %endif
  %endfor
%endfor
