<%namespace file="message_unpack.mako" import="payload_decoders"/>\
/*
 * MessageUnpack_generated.c
 * Stateless frame identification and payload decoding.
 */

#include "MessageUnpack_generated.h"

${payload_decoders(rx_decoders)}\
%for bus in rx_codec_buses:
${bus["prefix"]}_kind_E ${bus["prefix"]}_identify(uint32_t id)
{
    switch (id)
    {
    %for message in bus["messages"]:
        case ${message["kind"]}:
    %endfor
    %if bus["messages"]:
            return (${bus["prefix"]}_kind_E)id;
    %endif
        default:
            return ${bus["prefix"]}_UNKNOWN;
    }
}

  %for message in bus["messages"]:
    %if message["unpacker"]:
void ${message["unpack"]}(const uint8_t payload[${message["length"]}U], ${message["value_type"]} *values)
{
      %for member, value in message["assignments"]:
    values->${member} = ${value};
      %endfor
}

    %endif
bool ${message["decode"]}(const uint8_t *payload, uint8_t len${message["values_arg"]})
{
    if (len < ${message["length"]}U || len > 8U)
    {
        return false;
    }
    %if message["checksum"]:
    const uint64_t checksum = ${message["checksum"]};
    if (checksum != ${message["expected_checksum"]})
    {
        return false;
    }
    %endif
    %if message["ignore_payload"]:
    (void)payload;
    %endif
    %if message["value_type"]:
    ${message["unpack"]}(payload, values);
    %endif
    return true;
}

    %if rust_codegen and message["shim_args"]:
// A C enum can be short on firmware. Pass its value to Rust as an integer.
bool ${message["shim"]}(const uint8_t *payload, uint8_t len,
        ${message["shim_args"]})
{
    ${message["value_type"]} values;
    if (!${message["decode"]}(payload, len, &values))
    {
        return false;
    }
      %for member, _ in message["assignments"]:
    *${member} = values.${member};
      %endfor
    return true;
}

    %endif
  %endfor
%endfor
