<%namespace file="message_pack.mako" import = "*"/>\
/*
 * TemporaryStubbing.h
 * Signal packing function definitions - stubbed
 */


#include "YamcanTx.h"

/*******************************************************************************
 *                              D E F I N E S
 ******************************************************************************/

%for node in nodes:
  %for bus in node.on_buses:
    %for msg in node.messages.values():
      %if bus in msg.source_buses:
<%make_transmitstub(msg)%>\
        %for signal in msg.signal_objs.values():
<%make_sigstub(signal)%>\
        %endfor
      %endif
    %endfor
  %endfor
%endfor
