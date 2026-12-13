/* Stateless message encoders. Each call initializes the complete payload. */
#pragma once
#include "MessagePack_generated.h"

<%namespace file="message_pack.mako" import="make_field_writer"/>\
%for node in nodes:
  %for bus in node.on_buses:
    %for msg in node.messages.values():
      %if bus in msg.source_buses and not msg.from_bridge:
<%
    fields = msg.get_non_val_sigs()
    name = f"CAN_{msg.rx_name()}_S"
    encode = f"CANTX_{bus.upper()}_encode_{msg.tx_id_name()}"
    args = ([f"const {name} *values"] if fields else []) + (["uint8_t counter"] if msg.counter_sig else []) + ["CAN_data_T *message"]
%>\
        %for signal in msg.signal_objs.values():
<%make_field_writer(bus, msg, signal)%>\
        %endfor
static inline __attribute__((always_inline)) void ${encode}_payload(${", ".join(args)})
{
    message->u64 = 0U;
        %for signal in fields:
    write_${bus.upper()}_${msg.name}_${signal.get_name_nodeless()}(message, values->${msg.rx_name(signal.name)});
        %endfor
        %if msg.counter_sig:
    write_${bus.upper()}_${msg.name}_${msg.counter_sig.get_name_nodeless()}(message, counter);
        %endif
        %if msg.checksum_sig:
    uint32_t checksum = CAN_${bus.upper()}_${msg.name}_CRC;
    for (uint8_t i = 0U; i < ${msg.length_bytes}U; ++i)
    {
        checksum += message->u8[i];
    }
    write_${bus.upper()}_${msg.name}_${msg.checksum_sig.get_name_nodeless()}(message, (${msg.checksum_sig.c_type})checksum);
        %endif
}

      %endif
    %endfor
  %endfor
%endfor
