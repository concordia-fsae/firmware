/*
 * SigRx.h
 * CAN receive cache types
 */

#pragma once

/******************************************************************************
 *                             I N C L U D E S
 ******************************************************************************/

#include <assert.h>
#include "CANTypes_generated.h"
#include "YamcanTypes.h"
#include "YamcanConfig.h"

#include "LIB_FloatTypes.h"
#include "LIB_Types.h"
#include "Utility.h"

static_assert(YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_EAGER || YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_LAZY,
              "Select an RX decode mode in YamcanConfig.h");


/******************************************************************************
 *                             T Y P E D E F S
 ******************************************************************************/
 %for node in nodes:
   %for bus in node.on_buses:

<%
    messages = [msg for msg in node.received_msgs.values() if (bus, msg.name) in node.rx_fields_by_source
                and not (msg.node_ref.duplicateNode and msg.node_ref.offset)]
%>\
%for msg in messages:
<% fields = node.rx_message_fields(bus, msg) %>\
  %if fields:
typedef struct
{
    %for field in fields:
    ${field.c_type} ${msg.rx_name(field.name)};
    %endfor
} CANRX_${bus.upper()}_${msg.rx_name()}_S;

  %endif
%endfor
typedef struct
{
    ## Validators and multi-source signals have a single slot per bus and sender.
    %for sig, field, sources in node.rx_signals(bus):
<%
  source_node = field.message_ref.node_ref
  if sources[0].signal_objs[sig] in node.rx_message_fields(bus, sources[0]):
    continue
%>\
<% array = f'[{source_node.total_duplicates}U]' if source_node.duplicateNode else '' %>\
    ${field.c_type} signal_${field.message_ref.rx_name(sig)}${array}; // [${field.unit.name}] ${field.description}
    %endfor
    %for msg in messages:
    struct {
        uint32_t timestamp;
<%
    fields = node.rx_message_fields(bus, msg)
    raw = node.rx_has_raw_frame(bus, msg)
%>\
        %if fields:
            %if any(field.offset for field in fields):
#if YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_LAZY
        bool seen;
#endif
            %endif
#if YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_EAGER
        CANRX_${bus.upper()}_${msg.rx_name()}_S values;
#endif
            %if not raw:
#if YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_LAZY
        uint8_t payload[${msg.length_bytes}U];
#endif
            %endif
        %endif
        %if raw:
        CAN_data_T raw;
        %endif
        %if (bus, msg.name) in node.bridged_rx_messages:
        bool new_message;
        %endif
    } ${msg.rx_name()}${f'[{msg.node_ref.total_duplicates}U]' if msg.node_ref.duplicateNode else ''};
    %endfor
} CANRX_${bus.upper()}_messages_S;
  %endfor
%endfor
