/*
 * MessageUnpack_generated.h
 * Stateless frame identification and payload decoding.
 */

#pragma once

#include "RxTypes_generated.h"

/******************************************************************************
 *                        R E C E I V E  I D  L I S T S
 ******************************************************************************/
%for bus in rx_codec_buses:

static const uint16_t ${bus["prefix"]}_standardIds[] = {
  %for id in bus["standard_ids"]:
    ${id},
  %endfor
};
static const uint32_t ${bus["prefix"]}_extendedIds[] = {
  %for id in bus["extended_ids"]:
    ${id},
  %endfor
};
%endfor

%for bus in rx_codec_buses:
typedef enum
{
    ${bus["prefix"]}_UNKNOWN = -1,
  %for message in bus["messages"]:
    ${message["kind"]} = ${message["id_macro"]},
  %endfor
} ${bus["prefix"]}_kind_E;

${bus["prefix"]}_kind_E ${bus["prefix"]}_identify(uint32_t id);

// unpack requires a complete payload. decodeFrame also checks DLC and checksum.

  %for message in bus["messages"]:
    %if message["unpacker"]:
void ${message["unpack"]}(const uint8_t payload[${message["length"]}U], ${message["value_type"]} *values);
    %endif
bool ${message["decode"]}(const uint8_t *payload, uint8_t len${message["values_arg"]});
  %endfor
%endfor
