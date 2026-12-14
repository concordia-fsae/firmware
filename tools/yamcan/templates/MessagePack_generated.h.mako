<%namespace file="message_pack.mako" import="make_sigpack"/>\
/*
 * MessagePack_generated.h
 * CAN transmit tables, injection API, and signal packing helpers.
 */

#pragma once

/******************************************************************************
 *                             I N C L U D E S
 ******************************************************************************/

#include "YamcanNetwork.h"
#include "lib_atomic.h"
#include "Utility.h"

/******************************************************************************
 *                              E X T E R N S
 ******************************************************************************/
 

%for node in nodes:
extern canTable_S CAN_table[CAN_BUS_COUNT];
%endfor

typedef struct
{
    CAN_data_T raw;
    bool       pending;
} CANTX_injectedMessage_S;

%for node in nodes:
  %for bus in node.on_buses:
    %for msg in node.messages.values():
      %if bus in msg.source_buses and msg.injected_tx:
bool CANTX_inject_${bus.upper()}_${msg.name}(const CAN_data_T *message);
bool CANTX_isInjectionPending_${bus.upper()}_${msg.name}(void);
      %endif
    %endfor
  %endfor
%endfor

/******************************************************************************
 *                         I N L I N E  S E T T E R S
 ******************************************************************************/
<%
seen_sigpacks = set()
%>\

%for node in nodes:
  %for bus in node.on_buses:
    %for msg in node.messages.values():
      %if bus in msg.source_buses:
        %for signal in msg.signal_objs.values():
<%
sigpack_name = f"set_{bus.upper()}_{signal.message_ref.node_name}_{signal.get_name_nodeless()}"
%>\
          %if sigpack_name not in seen_sigpacks:
<%
seen_sigpacks.add(sigpack_name)
%>\
<%make_sigpack(bus, signal)%>\
          %endif
        %endfor
      %endif
    %endfor
  %endfor
%endfor

#include "YamcanNetwork.h"

%for node in nodes:
  %for bus in node.on_buses:
    %for msg in node.messages.values():
      %if bus in msg.source_buses and not msg.from_bridge:
<%
    fields = msg.get_non_val_sigs()
    name = f"CAN_{msg.rx_name()}_S"
    args = ([f"const {name} *values"] if fields else []) + (["uint8_t counter"] if msg.counter_sig else []) + ["CAN_data_T *message"]
%>\
void CANTX_${bus.upper()}_encode_${msg.tx_id_name()}(${", ".join(args)});

      %endif
    %endfor
  %endfor
%endfor
