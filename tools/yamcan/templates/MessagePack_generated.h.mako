/* Stateless encoders for network message values. */
#pragma once

#include "YamcanNetwork.h"

%for node in nodes:
  %for bus in node.on_buses:
    %for msg in node.messages.values():
      %if bus in msg.source_buses and not msg.from_bridge:
<%
    fields = msg.get_non_val_sigs()
    name = f"CAN_{msg.rx_name()}_S"
    args = ([f"const {name} *values"] if fields else []) + (["uint8_t counter"] if msg.counter_sig else []) + ["CAN_frame_S *frame"]
%>\
void CANTX_${bus.upper()}_encode_${msg.tx_id_name()}(${", ".join(args)});

      %endif
    %endfor
  %endfor
%endfor
