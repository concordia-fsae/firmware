<%namespace file="message_pack.mako" import = "*"/>\
/**
 * MessagePack_generated.c
 * Defines packing functions and packtables for messages
 */

/******************************************************************************
 *                             I N C L U D E S
 ******************************************************************************/

#include "YamcanNetwork.h"
#include "YamcanTx.h"
%if any(msg.from_bridge and not msg.unscheduled for node in nodes for msg in node.messages.values()):
#include "YamcanRx.h"
%endif
#include "YamcanConfig.h"
#include "CANIO_componentSpecific.h"
#include "TemporaryStubbing.h"

/******************************************************************************
 *                     P R I V A T E  F U N C T I O N S
 ******************************************************************************/
\
%for node in nodes:
  %for bus in node.on_buses:
    %for msg in node.messages.values():
      %if bus in msg.source_buses and msg.injected_tx:
static CANTX_injectedMessage_S CANTX_inject_${bus.upper()}_${msg.name}_state;

bool CANTX_inject_${bus.upper()}_${msg.name}(const CAN_data_T *message)
{
    if (CANTX_inject_${bus.upper()}_${msg.name}_state.pending)
    {
        return false;
    }

    CANTX_inject_${bus.upper()}_${msg.name}_state.raw = *message;
    CANTX_inject_${bus.upper()}_${msg.name}_state.pending = true;
    return true;
}

bool CANTX_isInjectionPending_${bus.upper()}_${msg.name}(void)
{
    return CANTX_inject_${bus.upper()}_${msg.name}_state.pending;
}
      %endif
    %endfor
  %endfor
%endfor
%for node in nodes:
  %for bus in node.on_buses:
    %for cycle_time, msgs in node.messages_by_cycle_time().items():
      %for msg in msgs:
        %if bus in msg.source_buses:
<%make_packfn(bus, msg)%>\
        %endif
      %endfor
<%make_packtable(bus, msgs, cycle_time)%>\
    %endfor
  %endfor
  %for bus in node.on_buses:

busTable_S ${bus.upper()}_table[] = {
    %for cycle_time, msgs in node.messages_by_cycle_time().items():
    {
        .packTable = ${bus.upper()}_packTable_${cycle_time}ms,
        .packTableLength = COUNTOF(${bus.upper()}_packTable_${cycle_time}ms),
        .period = ${cycle_time}U,
        .counter = 0U,
        .index = 0U,
        .lastTimestamp = 0U,
    },
    %endfor
};
  %endfor

canTable_S CAN_table[CAN_BUS_COUNT] = {
  %for bus in node.on_buses:
    [CAN_BUS_${bus.upper()}] = {
        .busTable = ${bus.upper()}_table,
        .busTableLength = COUNTOF(${bus.upper()}_table),
    },
  %endfor
};
%endfor

/* Stateless message encoders. Each call initializes the complete payload. */
#include "MessagePack_private.h"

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
    ${encode}_payload(${"values, " if fields else ""}${"counter, " if msg.counter_sig else ""}message);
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
