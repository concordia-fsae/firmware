/*
 * MessageUnpack_generated.h
 * Stateless frame identification and payload decoding.
 */

#pragma once

#include "RxTypes_generated.h"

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

%for node in nodes:
  %for bus in node.on_buses:
<%
    prefix = f"CANRX_{bus.upper()}"
    _, value_types = node.rx_value_layouts(bus)
    emitted_unpackers = set()
%>\
typedef enum
{
    ${prefix}_UNKNOWN = -1,
    %for msg in node.rx_messages(bus):
    ${prefix}_FRAME_${msg.name} = CAN_${bus.upper()}_${msg.name}_ID,
    %endfor
} ${prefix}_kind_E;

${prefix}_kind_E ${prefix}_identify(uint32_t id);

// unpack requires a complete payload. decodeFrame also checks DLC and checksum.

    %for msg in node.rx_messages(bus):
<%
    name = msg.name
    fields = node.rx_value_fields(bus, msg)
%>\
      %if fields and value_types[name] not in emitted_unpackers:
<% emitted_unpackers.add(value_types[name]) %>\
void ${prefix}_unpack_${value_types[name].removesuffix("_values_S")}(const uint8_t payload[${msg.length_bytes}U], ${prefix}_${value_types[name]} *values);
      %endif
bool ${prefix}_decodeFrame_${name}(const uint8_t *payload, uint8_t len${f", {prefix}_{value_types[name]} *values" if fields else ""});
    %endfor
  %endfor
%endfor
