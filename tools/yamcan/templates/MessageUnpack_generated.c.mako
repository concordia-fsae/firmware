<%namespace file="message_unpack.mako" import="payload_decoders, expected_checksum"/>\
/*
 * MessageUnpack_generated.c
 * Stateless frame identification and payload decoding.
 */

#include "MessageUnpack_generated.h"

<%payload_decoders(nodes, frame=True)%>\
%for node in nodes:
  %for bus in node.on_buses:
<%
    prefix = f"CANRX_{bus.upper()}"
    _, value_types = node.rx_value_layouts(bus)
    emitted_unpackers = set()
%>\
${prefix}_kind_E ${prefix}_identify(uint32_t id)
{
    switch (id)
    {
    %for msg in node.rx_messages(bus):
        case ${prefix}_FRAME_${msg.name}:
    %endfor
    %if any(node.rx_messages(bus)):
            return (${prefix}_kind_E)id;
    %endif
        default:
            return ${prefix}_UNKNOWN;
    }
}

    %for msg in node.rx_messages(bus):
<%
    name = msg.name
    fields = node.rx_value_fields(bus, msg)
    if fields:
        unpack_name = value_types[name].removesuffix("_values_S")
    def decoder(field):
        return f"{prefix}_decode_{unpack_name}_{field.get_name_nodeless()}"
%>\
      %if fields and value_types[name] not in emitted_unpackers:
<% emitted_unpackers.add(value_types[name]) %>\
void ${prefix}_unpack_${unpack_name}(const uint8_t payload[${msg.length_bytes}U], ${prefix}_${value_types[name]} *values)
{
        %for field in fields:
<%
    args = f"payload, {field.start_bit}U"
    convert = decoder(field)
    value = f"{convert}_fromRaw({convert}_raw({args}))" if field is msg.checksum_sig else f"{convert}({args})"
%>\
    values->${msg.rx_name(field.name)} = ${value};
        %endfor
}

      %endif
bool ${prefix}_decodeFrame_${name}(const uint8_t *payload, uint8_t len${f", {prefix}_{value_types[name]} *values" if fields else ""})
{
    if (len < ${msg.length_bytes}U || len > 8U)
    {
        return false;
    }
      %if msg.checksum_sig:
    const uint64_t checksum = ${decoder(msg.checksum_sig)}_raw(payload, ${msg.checksum_sig.start_bit}U);
    if (checksum != ${expected_checksum(bus, msg, "payload")})
    {
        return false;
    }
      %endif
      %if not fields and not msg.checksum_sig:
    (void)payload;
      %endif
      %if fields:
    ${prefix}_unpack_${unpack_name}(payload, values);
      %endif
    return true;
}

      %if rust_codegen and any(field.discrete_values for field in fields):
// A C enum can be short on firmware. Pass its value to Rust as an integer.
bool ${prefix}_decodeFrame_${name}_rust(const uint8_t *payload, uint8_t len,
        ${", ".join(("int32_t" if f.discrete_values else f.c_type) + " *" + msg.rx_name(f.name) for f in fields)})
{
    ${prefix}_${value_types[name]} values;
    if (!${prefix}_decodeFrame_${name}(payload, len, &values))
    {
        return false;
    }
        %for field in fields:
    *${msg.rx_name(field.name)} = values.${msg.rx_name(field.name)};
        %endfor
    return true;
}

      %endif
    %endfor
  %endfor
%endfor
