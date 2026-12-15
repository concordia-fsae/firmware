/* Field writers shared by stateless encoders and scheduled packing. */
#pragma once
#include "MessagePack_generated.h"

<%namespace file="message_pack.mako" import="make_field_writer"/>\
%for bus in tx_buses:
  %for writers in bus["writers"]:
    %for field in writers:
${make_field_writer(field)}\
    %endfor


  %endfor
%endfor
