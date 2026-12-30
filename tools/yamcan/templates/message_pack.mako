<%! import math %>
<%! from classes.Types import Signedness %>
<%def name="make_packfn(bus, msg)">
static bool pack_${bus.upper()}_${msg.name}(CAN_data_T *message, const uint8_t counter)
{
  %if msg.from_bridge:
<%
    storage_name = msg.node_ref.name.upper() + '_' + msg.name.split('_')[1] if msg.node_ref.duplicateNode else msg.name
    storage_index = f'[{msg.node_ref.offset}U]' if msg.node_ref.duplicateNode else ''
%>\
    (void)counter;
    if (CANRX_${msg.origin_bus.upper()}_messages.${storage_name}${storage_index}.new_message == false)
    {
        return false;
    }

    *message = CANRX_${msg.origin_bus.upper()}_messages.${storage_name}${storage_index}.raw;
    CANRX_${msg.origin_bus.upper()}_messages.${storage_name}${storage_index}.new_message = false;
  %elif msg.fault_message:
  (void)counter;
  *message = set_fault_message;
  %elif msg.injected_tx:
    (void)counter;
    if (!CANTX_inject_${bus.upper()}_${msg.name}_state.pending)
    {
        return false;
    }
    *message = CANTX_inject_${bus.upper()}_${msg.name}_state.raw;
    CANTX_inject_${bus.upper()}_${msg.name}_state.pending = false;
  %else:
    if (transmit_${msg.name} == false)
    {
        return false;
    }

    %for signal in msg.get_non_val_sigs():
    set_${signal.get_name_nodeless()}(message, ${bus.upper()}, ${msg.node_name}, ${signal.get_name_nodeless()});
    %endfor
    %if msg.counter_sig:
    set_${bus.upper()}_${msg.node_name}_${msg.counter_sig.get_name_nodeless()}(message, counter);
    %else:
    (void)counter;
    %endif
    %if msg.checksum_sig:
    uint32_t checksum = CAN_${bus.upper()}_${msg.name}_CRC;
    for (uint8_t i = 0; i < ${msg.length_bytes}U; i++)
    {
        checksum += message->u8[i];
    }
    set_${bus.upper()}_${msg.node_name}_${msg.checksum_sig.get_name_nodeless()}(message, (uint${(int((msg.checksum_sig.native_representation.bit_width - 1)/8) + 1) * 8}_t)checksum);
    %endif
  %endif

    return true;
}
</%def>

<%def name="make_packtable(bus, msgs, cycle_time)">
const packTable_S ${bus.upper()}_packTable_${cycle_time}ms[] = {
  %for msg in msgs:
<%
  msg_name = msg.node_ref.name.upper() + '_' + msg.name.split('_')[1] if msg.node_ref.duplicateNode else msg.name
%>\
    %if bus in msg.source_buses:
    { &pack_${bus.upper()}_${msg.name}, CAN_${bus.upper()}_${msg_name}_ID, ${msg.length_bytes}U },
    %endif
  %endfor
};
</%def>

<%def name="make_sigpack(bus, signal)">
<%
  bit_width = math.ceil(signal.native_representation.bit_width / 32) * 32

  if signal.is_boolean():
    native_type = "bool"
  elif "float" in signal.datatype.value:
    native_type = f"float{bit_width}_t"
  elif signal.native_representation.range.min < 0:
    native_type = f"int{bit_width}_t"
  else:
    native_type = f"uint{bit_width}_t"
%>\
%if signal.discrete_values:
__attribute__((always_inline)) static inline void set_${bus.upper()}_${signal.message_ref.node_name}_${signal.get_name_nodeless()}(CAN_data_T* m, CAN_${signal.discrete_values.name}_E val)
{
%else:
__attribute__((always_inline)) static inline void set_${bus.upper()}_${signal.message_ref.node_name}_${signal.get_name_nodeless()}(CAN_data_T* m, ${native_type} val)
{
%endif
<%
      sb = signal.start_bit
      eb = signal.start_bit + (signal.native_representation.bit_width - 1)

      # determine how to access the relevant parts of the message for stuffing this signal
      idx_s = sb // 8
      idx_e = eb // 8
      span = idx_e - idx_s
      dtype = 8 + (8 * span)
      dtype = 32 if dtype == 24 else 64 if dtype > 32 else dtype

      # handle critical boundaries, overriding the above
      if sb < 32 and eb >= 32:
        dtype = 64
      elif sb < 16 and eb >= 16:
        dtype = 32
        idx_s = 0
      elif sb < 48 and eb >= 48:
        dtype = 32
        idx_s = 1
      elif sb < 8 and eb >= 8:
        dtype = 16
        idx_s = 0
      elif sb < 40 and eb >= 40:
        dtype = 16
        idx_s = 2
      elif sb < 56 and eb >= 56:
        dtype = 16
        idx_s = 3
      elif dtype == 16:
        idx_s = int(idx_s/2)
%>\
%if signal.is_boolean():
    atomicOrU8(&m->u8[${int(signal.start_bit / 8)}U], (uint${dtype}_t)((val ? 1U : 0U) << ${signal.start_bit % 8}U));
%elif "float" in signal.datatype.value or "int" in signal.datatype.value: # Handles both int and uint
    %if signal.native_representation.signedness == Signedness.unsigned:
    uint${dtype}_t tmp_${signal.name};
    %else:
    int${dtype}_t tmp_${signal.name};
    %endif
    %if signal.should_clamp_pack_input():
      %if "float" in signal.datatype.value:
    if (val < ${float(signal.native_representation.range.min)}f)
    {
        val = ${float(signal.native_representation.range.min)}f;
    }
    else if (val > ${float(signal.native_representation.range.max)}f)
    {
        val = ${float(signal.native_representation.range.max)}f;
    }
      %elif "int" in signal.datatype.value:
        %if int(signal.native_representation.range.min) != 0:
    if (val < ${int(signal.native_representation.range.min)})
    {
        val = ${int(signal.native_representation.range.min)};
    }
    else if (val > ${int(signal.native_representation.range.max)})
    {
        val = ${int(signal.native_representation.range.max)};
    }
        %else:
    if (val > ${int(signal.native_representation.range.max)})
    {
        val = ${int(signal.native_representation.range.max)};
    }
        %endif
      %endif
    %endif
    %if "float" in signal.datatype.value:
    tmp_${signal.name} = (${'u' if signal.native_representation.signedness == Signedness.unsigned else ''}int${dtype}_t)((val - ${float(signal.offset)}f) / ${float(signal.scale)}f);
    %elif "int" in signal.datatype.value:
    tmp_${signal.name} = (${'u' if signal.native_representation.signedness == Signedness.unsigned else ''}int${dtype}_t)((val - ${int(signal.offset)}) / ${int(signal.scale)});
    %endif
    %if signal.native_representation.signedness == Signedness.signed:
    uint${dtype}_t tmp_${signal.name}_u = (uint${dtype}_t)tmp_${signal.name};
    tmp_${signal.name}_u = (uint${dtype}_t)((tmp_${signal.name}_u & ${2**(signal.native_representation.bit_width - 1) - 1}U) |
        ((tmp_${signal.name} < 0) ? (1U << ${(signal.native_representation.bit_width - 1)}U) : 0U));
    tmp_${signal.name} = (int${dtype}_t)tmp_${signal.name}_u;
    %endif
    %if signal.native_representation.endianness.value == 0 and signal.native_representation.bit_width > 8:
    reverse_bytes((uint8_t*)&tmp_${signal.name}, ${int(signal.native_representation.bit_width / 8)}U);
    tmp_${signal.name} = ((tmp_${signal.name} & (${'u' if signal.native_representation.signedness == Signedness.unsigned else ''}int${dtype}_t)(~(255U))) >> ${(8 - signal.native_representation.bit_width % 8) % 8}U) | (int${dtype}_t)((tmp_${signal.name} & ${(2**(8 - (signal.native_representation.bit_width % 8))) - 1}U));
    %endif
    %if dtype == 64:
    atomicOrU64(&m->u64, (uint64_t)(tmp_${signal.name} & ${(2**signal.native_representation.bit_width) - 1}U) << ${signal.start_bit}U);
    %else: 
    atomicOrU${dtype}(&m->u${dtype}[${idx_s}], (uint${dtype}_t)((uint${dtype}_t)(tmp_${signal.name}) & ${(2**signal.native_representation.bit_width) - 1}U) << ${signal.start_bit % dtype}U);
    %endif 
%else:
    (void)m;
    (void)val;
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
<%def name="make_sigstub(signal)">
#ifndef set_${signal.get_name_nodeless()}
#define set_${signal.get_name_nodeless()}(m,b,n,s) set(m,b,n,s, 0U); unsent_signal(m)
#endif
</%def>
\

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
