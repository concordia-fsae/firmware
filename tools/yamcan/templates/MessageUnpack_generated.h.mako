/*
 * MessageUnpack_generated.h
 * CAN receive accessors and dispatch declarations.
 */

#pragma once

/******************************************************************************
 *                             I N C L U D E S
 ******************************************************************************/

#include "NetworkDefines_generated.h"
#include "CANTypes_generated.h"
#include "YamcanTypes.h"
#include "Utility.h"
#include "SigRx.h"
#include "YamcanShared.h"

/******************************************************************************
 *                              D E F I N E S
 ******************************************************************************/

%for node in nodes:
  %for bus in node.on_buses:
#define CANRX_${bus.upper()}_messages (g_yamcan->${bus}_messages)
  %endfor
%endfor

/******************************************************************************
 *                        R E C E I V E  I D  L I S T S
 ******************************************************************************/
%for node in nodes:
  %for bus in node.on_buses:

static const uint16_t CANRX_${bus.upper()}_standardIds[] = {
    %for message in node.received_msgs:
      %if (bus, message) in node.rx_fields_by_source and node.received_msgs[message].id <= 0x7ff:
    CAN_${bus.upper()}_${message}_ID,
      %endif
    %endfor
};
static const uint32_t CANRX_${bus.upper()}_extendedIds[] = {
    %for message in node.received_msgs:
      %if (bus, message) in node.rx_fields_by_source and node.received_msgs[message].id > 0x7ff:
    CAN_${bus.upper()}_${message}_ID,
      %endif
    %endfor
};
  %endfor
%endfor

/******************************************************************************
 *            P U B L I C  F U N C T I O N  P R O T O T Y P E S
 ******************************************************************************/

<%
    messages_by_bus = {}
    for node in nodes:
        for bus in node.on_buses:
            messages_by_bus[node, bus] = [
                msg for msg in node.received_msgs.values()
                if (bus, msg.name) in node.rx_fields_by_source and not (msg.node_ref.duplicateNode and msg.node_ref.offset)
            ]

    def node_arg(sender):
        return ', uint8_t nodeId' if sender.duplicateNode else ''

    def node_arg_only(sender):
        return 'uint8_t nodeId' if sender.duplicateNode else 'void'
%>\
// Message health
%for (node, bus), messages in messages_by_bus.items():
  %for msg in messages:
CANRX_MESSAGE_health_E CANRX_${bus.upper()}_getHealth_${msg.rx_name()}(${node_arg_only(msg.node_ref)});
  %endfor
%endfor

// Message getters
%for (node, bus), messages in messages_by_bus.items():
<%
    prefix = f"CANRX_{bus.upper()}"
%>\
  %for msg in messages:
    %if node.rx_message_fields(bus, msg):
CANRX_MESSAGE_health_E ${prefix}_getMessage_${msg.rx_name()}(${prefix}_${msg.rx_name()}_S *val${node_arg(msg.node_ref)});
    %elif node.rx_has_raw_frame(bus, msg):
CANRX_MESSAGE_health_E ${prefix}_getMessage_${msg.rx_name()}(uint8_t payload[${msg.length_bytes}U]${node_arg(msg.node_ref)});
    %endif
  %endfor
%endfor

// Signal getters
%for node, bus in messages_by_bus:
  %for name, signal, _ in node.rx_signals(bus):
CANRX_MESSAGE_health_E CANRX_${bus.upper()}_get_${signal.message_ref.rx_name(name)}(${signal.c_type} * const val${node_arg(signal.message_ref.node_ref)});
  %endfor
%endfor

// Receive dispatch and unpacking
%for (node, bus), messages in messages_by_bus.items():
<% prefix = f"CANRX_{bus.upper()}" %>\
void ${prefix}_unpackMessage(const uint32_t id, const CAN_data_T *const m);
  %for msg in messages:
void ${prefix}_unpack_${msg.rx_name()}(${prefix}_messages_S* msgrx, const CAN_data_T *const m${node_arg(msg.node_ref)});
  %endfor
%endfor

/******************************************************************************
 *                       I N L I N E  A C C E S S O R S
 ******************************************************************************/
%for node in nodes:
  %for bus in node.on_buses:
    %for message in node.received_msgs:
        %if (bus, message) in node.rx_fields_by_source and node.rx_has_raw_frame(bus, node.received_msgs[message]):
<%
  duplicate = node.received_msgs[message].node_ref.duplicateNode
  offset = node.received_msgs[message].node_ref.offset
  msg_name = node.received_msgs[message].rx_name()
  index = f'[{offset}U]' if duplicate else ''
%>\

static inline CAN_data_T* CANRX_${bus.upper()}_rawMessage_${message}(void)
{
    return &CANRX_${bus.upper()}_messages.${msg_name}${index}.raw;
}
      %endif
      %if (bus, message) in node.rx_fields_by_source and (bus, message) in node.bridged_rx_messages:
<%
  duplicate = node.received_msgs[message].node_ref.duplicateNode
  offset = node.received_msgs[message].node_ref.offset
  msg_name = node.received_msgs[message].rx_name()
  index = f'[{offset}U]' if duplicate else ''
%>\

static inline bool CANRX_${bus.upper()}_rawBridgeWaiting_${message}(void)
{
    return CANRX_${bus.upper()}_messages.${msg_name}${index}.new_message;
}

static inline void CANRX_${bus.upper()}_setRawBridgeWaiting_${message}(bool val)
{
    CANRX_${bus.upper()}_messages.${msg_name}${index}.new_message = val;
}
      %endif
    %endfor
  %endfor
%endfor
