/* Stateless message encoders. Each call initializes the complete payload. */
#include "MessagePack_private.h"

<%namespace file="message_pack.mako" import="write_payload"/>\

%for node in nodes:
  %for bus in node.on_buses:
    %for msg in node.messages.values():
      %if bus in msg.source_buses and not msg.from_bridge:
<%
    fields = msg.get_non_val_sigs()
    name = f"CAN_{msg.rx_name()}_S"
    encode = f"CANTX_{bus.upper()}_encode_{msg.tx_id_name()}"
    args = ([f"const {name} *values"] if fields else []) + (["uint8_t counter"] if msg.counter_sig else []) + ["CAN_frame_S *frame"]
%>\
void ${encode}(${", ".join(args)})
{
    frame->id = CAN_${bus.upper()}_${msg.tx_id_name()}_ID;
    frame->len = ${msg.length_bytes}U;
    frame->rtr = false;
    frame->bus = CAN_BUS_${bus.upper()};
    CAN_data_T *message = &frame->data;
    message->u64 = 0U;
<%write_payload(bus, msg)%>\
}

        %if rust_codegen and any(field.discrete_values for field in fields):
<%
    ffi_args = [f"{'int32_t' if field.discrete_values else field.c_type} {msg.rx_name(field.name)}" for field in fields]
    ffi_args += (["uint8_t counter"] if msg.counter_sig else []) + ["CAN_frame_S *frame"]
%>\
void ${encode}_rust(${", ".join(ffi_args)})
{
    const ${name} values = {
          %for field in fields:
        .${msg.rx_name(field.name)} = ${f"({field.c_type})" if field.discrete_values else ""}${msg.rx_name(field.name)},
          %endfor
    };
    ${encode}(&values, ${"counter, " if msg.counter_sig else ""}frame);
}

        %endif
      %endif
    %endfor
  %endfor
%endfor
