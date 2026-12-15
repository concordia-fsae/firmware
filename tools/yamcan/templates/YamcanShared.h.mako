/*
 * YamcanShared.h
 * Shared memory layout for yamcan RX state.
 */

#pragma once

/******************************************************************************
 *                             I N C L U D E S
 ******************************************************************************/

#include <assert.h>
#include <stdint.h>

#include "YamcanConfig.h"
#include "RxTypes_generated.h"

#ifndef YAMCAN_SHARED_SECTION
#define YAMCAN_SHARED_SECTION
#endif

/******************************************************************************
 *                           S H A R E D  S T A T E
 ******************************************************************************/

static_assert(YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_EAGER || YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_LAZY,
              "Select an RX decode mode in YamcanConfig.h");

%for bus in rx_store_buses:
typedef struct
{
    ## Validators and multi-source signals have a single slot per bus and sender.
    %for signal in bus["shared_signals"]:
    ${signal["c_type"]} signal_${signal["member"]}${signal["array"]}; // [${signal["unit"]}] ${signal["description"]}
    %endfor
    %for message in bus["stored"]:
    struct {
        uint32_t timestamp;
        %if message["has_fields"]:
            %if message["read"]["seen"]:
#if YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_LAZY
        bool seen;
#endif
            %endif
#if YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_EAGER
        ${message["values_type"]} values;
#endif
            %if not message["raw"]:
#if YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_LAZY
        uint8_t payload[${message["length"]}U];
#endif
            %endif
        %endif
        %if message["raw"]:
        CAN_data_T raw;
        %endif
        %if message["bridged"]:
        bool new_message;
        %endif
    } ${message["name"]}${message["array"]};
    %endfor
} CANRX_${bus["upper"]}_messages_S;
%endfor

typedef struct {
    uint32_t seq;
%for bus in rx_store_buses:
    CANRX_${bus["upper"]}_messages_S ${bus["name"]}_messages;
%endfor
} YamcanShared;

extern YamcanShared *g_yamcan;

void YAMCAN_shared_init_static(void);
int YAMCAN_shared_init_shm(const char *name);
