/* Field writers shared by stateless encoders and scheduled packing. */
#pragma once
#include "MessagePack_generated.h"

<%namespace file="message_pack.mako" import="make_field_writer"/>\
%for node in nodes:
  %for bus in node.on_buses:
    %for msg in node.messages.values():
      %if bus in msg.source_buses and not msg.from_bridge:
        %for signal in msg.signal_objs.values():
<%make_field_writer(bus, msg, signal)%>\
        %endfor


      %endif
    %endfor
  %endfor
%endfor
