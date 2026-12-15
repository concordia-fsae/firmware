/* Stateless message encoders. Each call initializes the complete payload. */
#include "MessagePack_private.h"

<%namespace file="message_pack.mako" import="write_payload"/>\

%for encoder in tx_encoders:
void ${encoder.symbol}(${encoder.args})
{
    frame->id = ${encoder.payload["id_macro"]};
    frame->len = ${encoder.payload["length"]}U;
    frame->rtr = false;
    frame->bus = CAN_BUS_${encoder.payload["bus"]};
    CAN_data_T *message = &frame->data;
    message->u64 = 0U;
${write_payload(encoder.payload)}\
}

  %if rust_codegen and encoder.shim_args:
void ${encoder.ffi_symbol}(${encoder.shim_args})
{
    const ${encoder.values_type} values = {
    %for initializer in encoder.shim_initializers:
        ${initializer},
    %endfor
    };
    ${encoder.symbol}(&values, ${encoder.shim_counter_arg}frame);
}

  %endif
%endfor
