<%namespace file="message_pack.mako" import = "*"/>\
/*
 * TemporaryStubbing.h
 * Default transmit predicates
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
      %endif
    %endfor
  %endfor
%endfor
