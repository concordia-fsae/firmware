<%def name="make_packfn(message)">
static bool ${message["pack"]}(CAN_data_T *message, const uint8_t counter)
{
    (void)message;
  %if message["fault"]:
    (void)counter;
    *message = set_fault_message;
  %elif message["injected"]:
    (void)counter;
    if (__atomic_load_n(&${message["injection"]}.state, __ATOMIC_ACQUIRE) != CANTX_INJECT_READY)
    {
        return false;
    }
    *message = ${message["injection"]}.raw;
  %else:
    if (transmit_${message["name"]} == false)
    {
        return false;
    }

    %if not message["counter"]:
    (void)counter;
    %endif
${write_payload(message, scheduled=True)}\
  %endif

    return true;
}
</%def>

<%def name="make_packtable(table)">
static const packTable_S ${table["name"]}[] = {
  %for message in table["messages"]:
    { &${message["callback"]}, ${message["id_macro"]}, ${message["length"]}U },
  %endfor
};
</%def>

<%def name="make_field_writer(field)">
static inline __attribute__((always_inline)) void ${field["name"]}(CAN_data_T *m, ${field["c_type"]} val)
{
  %if field["boolean"]:
    ${field["slot"]} |= (uint8_t)((val ? 1U : 0U) << ${field["bit"]}U);
  %else:
    %if field["minimum"] is not None:
    if (val < ${field["minimum"]})
    {
        val = ${field["minimum"]};
    }
    %endif
    %if field["maximum"] is not None:
    if (val > ${field["maximum"]})
    {
        val = ${field["maximum"]};
    }
    %endif
    uint${field["word"]}_t bits = (uint${field["word"]}_t)(${field["raw_type"]})((val - ${field["offset"]}) / ${field["scale"]});
    %if field["mask"]:
    bits &= ${field["mask"]}U;
    %endif
    %if field["swap"]:
    bits = __builtin_bswap${field["swap"]}((uint${field["swap"]}_t)bits)${field["swap_shift"]};
      %if field["padding"]:
    bits = (bits & ${field["padding_mask"]}U) | ((bits & ~(uint${field["word"]}_t)0xffU) >> ${field["padding"]}U);
      %endif
    %endif
    ${field["slot"]} |= (uint${field["word"]}_t)((${field["shift_type"]})bits << ${field["shift"]}U);
  %endif
}
</%def>
\
<%def name="write_payload(message, scheduled=False)">
  %for writer, accessor, member in message["fields"]:
    %if scheduled:
#ifdef tx_${accessor}
    ${writer}(message, tx_${accessor}());
#endif
    %else:
    ${writer}(message, values->${member});
    %endif
  %endfor
  %if message["counter"]:
    ${message["counter"]}(message, counter);
  %endif
  %if message["checksum"]:
    uint32_t checksum = ${message["crc_macro"]};
    for (uint8_t i = 0U; i < ${message["length"]}U; ++i)
    {
        checksum += message->u8[i];
    }
    ${message["checksum"]}(message, (${message["checksum_type"]})checksum);
  %endif
</%def>
