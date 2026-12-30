/*
 * RxTypes_generated.h
 * Decoded frame values and accepted message snapshots for this receiver.
 */

#pragma once

#include "YamcanNetwork.h"

%for node in nodes:
  %for bus in node.on_buses:
<% layouts, _ = node.rx_value_layouts(bus) %>\
    %for name, members in layouts.items():
typedef struct
{
      %for c_type, member in members:
    ${c_type} ${member};
      %endfor
} CANRX_${bus.upper()}_${name};

    %endfor
  %endfor
%endfor
