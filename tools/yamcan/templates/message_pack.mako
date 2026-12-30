<%! from classes.Types import Signedness %>
<%def name="make_packfn(bus, msg)">
static bool pack_${bus.upper()}_${msg.name}(CAN_data_T *message, const uint8_t counter)
{
    (void)message;
  %if msg.fault_message:
    (void)counter;
    *message = set_fault_message;
  %elif msg.injected_tx:
    (void)counter;
    if (__atomic_load_n(&CANTX_inject_${bus.upper()}_${msg.name}_state.state, __ATOMIC_ACQUIRE) != CANTX_INJECT_READY)
    {
        return false;
    }
    *message = CANTX_inject_${bus.upper()}_${msg.name}_state.raw;
  %else:
    if (transmit_${msg.name} == false)
    {
        return false;
    }

    %if not msg.counter_sig:
    (void)counter;
    %endif
<%write_payload(bus, msg, scheduled=True)%>\
  %endif

    return true;
}
</%def>

<%def name="make_packtable(bus, msgs, cycle_time)">
static const packTable_S ${bus.upper()}_packTable_${cycle_time}ms[] = {
  %for msg in msgs:
<%
  msg_name = msg.tx_id_name()
  callback = f"YAMCAN_forward_{msg.origin_bus.upper()}_{msg.name}" if msg.from_bridge else f"pack_{bus.upper()}_{msg.name}"
%>\
    %if bus in msg.source_buses:
    { &${callback}, CAN_${bus.upper()}_${msg_name}_ID, ${msg.length_bytes}U },
    %endif
  %endfor
};
</%def>

<%def name="make_field_writer(bus, msg, signal)">
<%
    start = signal.start_bit
    width = signal.native_representation.bit_width
    word = next(n for n in (8, 16, 32, 64) if start // n == (start + width - 1) // n)
    slot = "m->u64" if word == 64 else f"m->u{word}[{start // word}U]"
    shift_type = "uint64_t" if word == 64 else "uint32_t"
    rep = signal.native_representation
    is_float = "float" in signal.datatype.value
    def literal(x):
        return f"{float(x)}f" if is_float else str(int(x))
    # Keep intermediate signed scaled values representable until masked.
    raw_type = ("int" if rep.signedness == Signedness.signed else "uint") + str(word) + "_t"
%>\
static inline __attribute__((always_inline)) void write_${bus.upper()}_${msg.name}_${signal.get_name_nodeless()}(CAN_data_T *m, ${signal.c_type} val)
{
  %if signal.is_boolean():
    ${slot} |= (uint8_t)((val ? 1U : 0U) << ${start % 8}U);
  %else:
    %if signal.should_clamp_pack_input():
      %if is_float or int(rep.range.min) != 0:
    if (val < ${literal(rep.range.min)})
    {
        val = ${literal(rep.range.min)};
    }
      %endif
    if (val > ${literal(rep.range.max)})
    {
        val = ${literal(rep.range.max)};
    }
    %endif
    uint${word}_t bits = (uint${word}_t)(${raw_type})((val - ${literal(signal.offset)}) / ${literal(signal.scale)});
    %if width < word:
    bits &= ${hex((1 << width) - 1)}U;
    %endif
    %if rep.endianness.value == 0 and width > 8:
<%
    swap = next(n for n in (16, 32, 64) if width <= n)
    padding = (8 - width % 8) % 8
%>\
    bits = __builtin_bswap${swap}((uint${swap}_t)bits)${f" >> {swap - width - padding}U" if swap > width + padding else ""};
      %if padding:
    bits = (bits & ${hex((1 << (width % 8)) - 1)}U) | ((bits & ~(uint${word}_t)0xffU) >> ${padding}U);
      %endif
    %endif
    ${slot} |= (uint${word}_t)((${shift_type})bits << ${start % word}U);
  %endif
}
</%def>
\
<%def name="make_transmitstub(message)">
#ifndef transmit_${message.name}
#define transmit_${message.name} true
#endif
</%def>
\
<%def name="write_payload(bus, msg, scheduled=False)">
  %for signal in msg.get_non_val_sigs():
    %if scheduled:
#ifdef tx_${signal.get_name_nodeless()}
    write_${bus.upper()}_${msg.name}_${signal.get_name_nodeless()}(message, tx_${signal.get_name_nodeless()}());
#endif
    %else:
    write_${bus.upper()}_${msg.name}_${signal.get_name_nodeless()}(message, values->${msg.rx_name(signal.name)});
    %endif
  %endfor
  %if msg.counter_sig:
    write_${bus.upper()}_${msg.name}_${msg.counter_sig.get_name_nodeless()}(message, counter);
  %endif
  %if msg.checksum_sig:
    uint32_t checksum = CAN_${bus.upper()}_${msg.name}_CRC;
    for (uint8_t i = 0U; i < ${msg.length_bytes}U; ++i)
    {
        checksum += message->u8[i];
    }
    write_${bus.upper()}_${msg.name}_${msg.checksum_sig.get_name_nodeless()}(message, (${msg.checksum_sig.c_type})checksum);
  %endif
</%def>
