//! Render frame packers and transmit schedule files.

use std::fmt::Write as _;

use crate::abi_model::{AbiLayout, AbiScalar, FrameAbi};
use crate::c::CCodegen;
use crate::c::codegen::{CTxFieldWriter, CValueType, TxMessage, TxSchedule, TxTable};
use crate::c::render::types::c_literal;
use crate::c::render::{MessagePack, Schedule};
use crate::network_model::Frame;

fn encoder_parameters(binding: &FrameAbi, values_name: &str, scalars: bool) -> String {
    let mut args = Vec::new();
    if scalars {
        args.extend(
            binding
                .fields()
                .iter()
                .map(|field| format!("{} {}", field.scalar().c_type(), field.member())),
        );
    } else if binding.layout() != AbiLayout::Empty {
        args.push(format!("const CAN_{values_name}_S *values"));
    }
    if binding.has_counter() {
        args.push("uint8_t counter".into());
    }
    args.push("CAN_frame_S *frame".into());
    args.join(", ")
}

pub(super) fn render_encoder_declaration(
    binding: &FrameAbi,
    values_name: &str,
    output: &mut String,
) {
    writeln!(
        output,
        "void {}({});\n",
        binding.native_symbol(),
        encoder_parameters(binding, values_name, false)
    )
    .unwrap();
}

pub(super) fn render_encoder_function(
    binding: &FrameAbi,
    values_name: &str,
    payload: &TxMessage,
    output: &mut String,
) {
    write!(
        output,
        r#"void {}({})
{{
    frame->id = {};
    frame->len = {}U;
    frame->rtr = false;
    frame->bus = CAN_BUS_{};
    CAN_data_T *message = &frame->data;
    message->u64 = 0U;
{}}}

"#,
        binding.native_symbol(),
        encoder_parameters(binding, values_name, false),
        payload.id_macro(),
        payload.length,
        payload.bus,
        payload.render_payload(false)
    )
    .unwrap();
}

fn field_writer_name(bus: &str, message: &str, signal: &str) -> String {
    format!("write_{bus}_{message}_{signal}")
}

impl TxMessage {
    fn prefix(&self) -> String {
        format!("{}_{}", self.bus, self.name)
    }

    fn id_macro(&self) -> String {
        format!("CAN_{}_{}_ID", self.bus, self.id_name)
    }

    fn crc_macro(&self) -> String {
        format!("CAN_{}_CRC", self.prefix())
    }

    fn pack_name(&self) -> String {
        format!("pack_{}", self.prefix())
    }

    fn callback_name(&self) -> String {
        match &self.origin {
            Some(bus) => format!("YAMCAN_forward_{bus}_{}", self.name),
            None => self.pack_name(),
        }
    }

    fn injection_slot(&self) -> String {
        format!("CANTX_inject_{}_state", self.prefix())
    }

    fn writer_name(&self, signal: &str) -> String {
        field_writer_name(&self.bus, &self.name, signal)
    }

    fn render_payload(&self, scheduled: bool) -> String {
        let message = self;
        let mut output = String::new();
        output.push_str(
            r#"
"#,
        );
        for (accessor, member) in &message.fields {
            let writer = message.writer_name(accessor);
            if scheduled {
                write!(
                    output,
                    r#"#ifdef tx_{}
    {}(message, tx_{}());
#endif
"#,
                    accessor, writer, accessor
                )
                .unwrap();
            } else {
                write!(
                    output,
                    r#"    {}(message, values->{});
"#,
                    writer, member
                )
                .unwrap();
            }
        }
        if let Some(counter) = &message.counter {
            write!(
                output,
                r#"    {}(message, counter);
"#,
                message.writer_name(counter)
            )
            .unwrap();
        }
        if let Some(checksum) = &message.checksum {
            write!(
                output,
                r#"    uint32_t checksum = {};
    for (uint8_t i = 0U; i < {}U; ++i)
    {{
        checksum += message->u8[i];
    }}
    {}(message, ({})checksum);
"#,
                message.crc_macro(),
                message.length,
                message.writer_name(&checksum.signal),
                checksum.value_type
            )
            .unwrap();
        }
        output
    }

    fn render_packer(&self) -> String {
        let message = self;
        let mut output = String::new();
        output.push_str(&format!(
            r#"
static bool {}(CAN_data_T *message, const uint8_t counter)
{{
    (void)message;
"#,
            message.pack_name()
        ));
        if message.fault {
            output.push_str(
                r#"    (void)counter;
    *message = set_fault_message;
"#,
            );
        } else {
            if message.injected {
                let slot = message.injection_slot();
                write!(
                    output,
                    r#"    (void)counter;
    if (__atomic_load_n(&{}.state, __ATOMIC_ACQUIRE) != CANTX_INJECT_READY)
    {{
        return false;
    }}
    *message = {}.raw;
"#,
                    slot, slot
                )
                .unwrap();
            } else {
                write!(
                    output,
                    r#"    if (transmit_{} == false)
    {{
        return false;
    }}

"#,
                    message.name
                )
                .unwrap();
                if !message.counter.is_some() {
                    output.push_str(
                        r#"    (void)counter;
"#,
                    );
                }
                output.push_str(&message.render_payload(true));
            }
        }
        output.push_str(
            r#"
    return true;
}
"#,
        );
        output
    }

    pub(super) fn render_injection_slot(&self, output: &mut String) {
        writeln!(
            output,
            "static CANTX_injectedMessage_S {};",
            self.injection_slot()
        )
        .unwrap();
    }

    pub(super) fn render_injection_pending(&self, output: &mut String) {
        write!(
            output,
            r#"
bool CANTX_isInjectionPending_{}(void)
{{
    return __atomic_load_n(&{}.state, __ATOMIC_ACQUIRE) != CANTX_INJECT_EMPTY;
}}
"#,
            self.prefix(),
            self.injection_slot()
        )
        .unwrap();
    }
}

impl TxTable {
    fn name(&self, bus: &str) -> String {
        format!("{bus}_packTable_{}ms", self.period)
    }

    pub(super) fn render_pack_functions(&self, output: &mut String, messages: &[TxMessage]) {
        for message in self.messages.iter().map(|&index| &messages[index]) {
            if message.origin.is_none() {
                output.push_str(&message.render_packer());
            }
        }
    }

    pub(super) fn render_pack_table(&self, output: &mut String, bus: &str, messages: &[TxMessage]) {
        writeln!(
            output,
            "\nstatic const packTable_S {}[] = {{",
            self.name(bus)
        )
        .unwrap();
        for message in self.messages.iter().map(|&index| &messages[index]) {
            writeln!(
                output,
                "    {{ &{}, {}, {}U }},",
                message.callback_name(),
                message.id_macro(),
                message.length
            )
            .unwrap();
        }
        output.push_str("};\n");
    }
}

impl TxSchedule {
    pub(super) fn injected(&self) -> impl Iterator<Item = &TxMessage> {
        self.tx_buses
            .iter()
            .flat_map(|bus| &bus.messages)
            .filter(|message| message.injected)
    }

    pub(super) fn render_injection_state_enum(output: &mut String) {
        output.push_str(
            r#"enum {
    CANTX_INJECT_EMPTY,
    CANTX_INJECT_WRITING,
    CANTX_INJECT_READY,
};
"#,
        );
    }

    pub(super) fn render_injection_slot_struct(output: &mut String) {
        output.push_str(
            r#"
typedef struct
{
    CAN_data_T raw;
    uint8_t    state;
} CANTX_injectedMessage_S;
"#,
        );
    }

    pub(super) fn render_inject_payload(output: &mut String) {
        output.push_str(
            r#"
static bool inject_payload(CANTX_injectedMessage_S *slot, const CAN_data_T *data)
{
    uint8_t empty = CANTX_INJECT_EMPTY;
    if (!__atomic_compare_exchange_n(&slot->state, &empty, CANTX_INJECT_WRITING,
                                     false, __ATOMIC_ACQUIRE, __ATOMIC_RELAXED))
    {
        return false;
    }
    slot->raw = *data;
    __atomic_store_n(&slot->state, CANTX_INJECT_READY, __ATOMIC_RELEASE);
    return true;
}
"#,
        );
    }

    pub(super) fn render_cantx_inject(&self, output: &mut String) {
        let has_injection = self.has_injection;
        output.push_str(
            r#"bool CANTX_inject(const CAN_frame_S *message)
{
"#,
        );
        if has_injection {
            output.push_str(
                r#"    if (message->rtr)
    {
        return false;
    }
"#,
            );
            for message in self.injected() {
                write!(
                    output,
                    r#"    if (message->bus == CAN_BUS_{} && message->id == {} &&
        message->len == {}U)
    {{
        return inject_payload(&{}, &message->data);
    }}
"#,
                    message.bus,
                    message.id_macro(),
                    message.length,
                    message.injection_slot()
                )
                .unwrap();
            }
        } else {
            output.push_str(
                r#"    (void)message;
"#,
            );
        }
        output.push_str(
            r#"    return false;
}

"#,
        );
    }

    pub(super) fn render_forward_readers(&self, output: &mut String) {
        let forwarded = &self.forwarded;
        for (bus, name) in forwarded.iter() {
            write!(
                output,
                r#"static bool YAMCAN_forward_{}_{}(CAN_data_T *message, uint8_t counter)
{{
    (void)counter;
    if (!CANRX_get_bridgeWaiting({}, {}))
    {{
        return false;
    }}

    uint32_t irq = YAMCAN_PREEMPT_DISABLE();
    // The TX scheduler is the sole consumer. RX can only publish a newer frame.
    *message = *CANRX_get_rawMessage({}, {});
    CANRX_set_bridgeWaiting({}, {}, false);
    YAMCAN_PREEMPT_ENABLE(irq);
    return true;
}}

"#,
                bus, name, bus, name, bus, name, bus, name
            )
            .unwrap();
        }
    }

    pub(super) fn render_retry_forward(&self, output: &mut String) {
        let tx_buses = &self.tx_buses;
        output.push_str(
            r#"static void retry_forward(CAN_bus_E bus, uint32_t id)
{
    // RX retains the latest raw frame. Re-arm its slot without overwriting it.
"#,
        );
        for dest in tx_buses.iter() {
            if !dest.retry.is_empty() {
                write!(
                    output,
                    r#"    if (bus == CAN_BUS_{})
    {{
        switch (id)
        {{
"#,
                    dest.name
                )
                .unwrap();
                for message in dest.retry.iter().map(|&index| &dest.messages[index]) {
                    write!(
                        output,
                        r#"        case {}:
            CANRX_set_bridgeWaiting({}, {}, true);
            break;
"#,
                        message.id_macro(),
                        message.origin.as_deref().unwrap_or("None"),
                        message.name
                    )
                    .unwrap();
                }
                output.push_str(
                    r#"        default:
            break;
        }
    }
"#,
                );
            }
        }
        output.push_str(
            r#"    (void)bus;
    (void)id;
}

"#,
        );
    }

    pub(super) fn render_bus_schedule_tables(&self, output: &mut String) {
        let tx_buses = &self.tx_buses;
        for bus in tx_buses.iter() {
            write!(
                output,
                r#"
static busTable_S {}_table[] = {{
"#,
                bus.name
            )
            .unwrap();
            for table in bus.tables.iter() {
                let name = table.name(&bus.name);
                write!(
                    output,
                    r#"    {{
        .packTable = {},
        .packTableLength = COUNTOF({}),
        .period = {}U,
        .counter = 0U,
        .index = 0U,
        .lastTimestamp = 0U,
    }},
"#,
                    name, name, table.period
                )
                .unwrap();
            }
            output.push_str(
                r#"};
"#,
            );
        }
    }

    pub(super) fn render_can_schedule_table(&self, output: &mut String) {
        let tx_buses = &self.tx_buses;
        output.push_str(
            r#"
static const canTable_S CAN_table[CAN_BUS_COUNT] = {
"#,
        );
        for bus in tx_buses.iter() {
            write!(
                output,
                r#"    [CAN_BUS_{}] = {{
        .busTable = {}_table,
        .busTableLength = COUNTOF({}_table),
    }},
"#,
                bus.name, bus.name, bus.name
            )
            .unwrap();
        }
        output.push_str("};\n");
    }

    pub(super) fn render_accept_injection(&self, output: &mut String) {
        output.push_str(
            r#"
// Only the scheduler consumes injected commands. Producers may publish again
// once the transport accepts the pending payload.
static void accept_injection(CAN_bus_E bus, uint32_t id)
{
"#,
        );
        for message in self.injected() {
            write!(
                output,
                r#"    if (bus == CAN_BUS_{} && id == {})
    {{
        __atomic_store_n(&{}.state, CANTX_INJECT_EMPTY, __ATOMIC_RELEASE);
    }}
"#,
                message.bus,
                message.id_macro(),
                message.injection_slot()
            )
            .unwrap();
        }
        output.push_str(
            r#"    (void)bus;
    (void)id;
}

"#,
        );
    }

    pub(super) fn render_cantx_init(&self, output: &mut String) {
        output.push_str(
            r#"void CANTX_init(uint32_t now_ms)
{
    for (CAN_bus_E bus = 0U; bus < CAN_BUS_COUNT; bus++)
    {
        for (uint8_t i = 0U; i < CAN_table[bus].busTableLength; ++i)
        {
            busTable_S *table = &CAN_table[bus].busTable[i];
            table->index = 0U;
            table->counter = 0U;
            table->lastTimestamp = now_ms;
        }
    }
"#,
        );
        for message in self.injected() {
            write!(
                output,
                r#"    __atomic_store_n(&{}.state, CANTX_INJECT_EMPTY, __ATOMIC_RELEASE);
"#,
                message.injection_slot()
            )
            .unwrap();
        }
        output.push_str(
            r#"}

"#,
        );
    }

    pub(super) fn render_cantx_step(output: &mut String) {
        output.push_str(
            r#"bool CANTX_step(CAN_bus_E bus, uint32_t now_ms)
{
    CAN_frame_S message;
    busTable_S *table = YAMCAN_nextScheduledFrame(CAN_table, bus, now_ms, &message);
    if (table == NULL)
    {
        return false;
    }
    const uint32_t id = message.id;
    if (!YAMCAN_TX_SUBMIT(&message))
    {
        retry_forward(bus, id);
        return false;
    }
    accept_injection(bus, id);
    ++table->index;
    return true;
}
"#,
        );
    }
}

impl CTxFieldWriter {
    fn render_function(&self, output: &mut String, bus: &str, message: &str) {
        let field = self;
        output.push_str(&format!(
            r#"
static inline __attribute__((always_inline)) void {}(CAN_data_T *m, {} val)
{{
"#,
            field_writer_name(bus, message, &field.signal),
            field.c_type
        ));
        let word = field.word;
        let slot = if word == 64 {
            "m->u64".into()
        } else {
            format!("m->u{word}[{}U]", field.word_index)
        };
        if field.boolean {
            write!(
                output,
                r#"    {} |= (uint8_t)((val ? 1U : 0U) << {}U);
"#,
                slot, field.bit
            )
            .unwrap();
        } else {
            for (bound, comparison) in [(&field.minimum, "<"), (&field.maximum, ">")] {
                if let Some(bound) = bound {
                    let bound = c_literal(bound, field.floating);
                    write!(
                        output,
                        r#"    if (val {} {})
    {{
        val = {};
    }}
"#,
                        comparison, bound, bound
                    )
                    .unwrap();
                }
            }
            let raw_type = format!("{}{word}_t", if field.signed { "int" } else { "uint" });
            let offset = c_literal(&field.offset, field.floating);
            let scale = c_literal(&field.scale, field.floating);
            write!(
                output,
                r#"    uint{}_t bits = (uint{}_t)({})((val - {}) / {});
"#,
                word, word, raw_type, offset, scale
            )
            .unwrap();
            if let Some(mask) = field.mask {
                writeln!(output, "    bits &= {mask:#x}U;").unwrap();
            }
            if let Some(swap) = field.swap {
                let shift = if field.swap_shift > 0 {
                    format!(" >> {}U", field.swap_shift)
                } else {
                    String::new()
                };
                writeln!(
                    output,
                    "    bits = __builtin_bswap{swap}((uint{swap}_t)bits){shift};"
                )
                .unwrap();
                if let Some(mask) = field.padding_mask {
                    writeln!(
                        output,
                        "    bits = (bits & {mask:#x}U) | ((bits & ~(uint{word}_t)0xffU) >> {}U);",
                        field.padding
                    )
                    .unwrap();
                }
            }
            let shift_type = if word == 64 { "uint64_t" } else { "uint32_t" };
            write!(
                output,
                r#"    {} |= (uint{}_t)(({})bits << {}U);
"#,
                slot, word, shift_type, field.shift
            )
            .unwrap();
        }
        output.push_str(
            r#"}
"#,
        );
    }
}

pub(super) fn render_encoder_adapter(
    binding: &FrameAbi,
    values_name: &str,
    frame: &Frame,
    output: &mut String,
) {
    if let Some(adapter) = binding.adapter_symbol() {
        let args = encoder_parameters(binding, values_name, true);
        write!(
            output,
            r#"void {}({})
{{
    const CAN_{values_name}_S values = {{
"#,
            adapter, args
        )
        .unwrap();
        for field in binding.fields() {
            let member = field.member();
            let initializer = if matches!(field.scalar(), AbiScalar::EnumI32) {
                format!(
                    ".{member} = ({}){member}",
                    CValueType::from(field.signal(frame))
                )
            } else {
                format!(".{member} = {member}")
            };
            write!(
                output,
                r#"        {},
"#,
                initializer
            )
            .unwrap();
        }
        write!(
            output,
            r#"    }};
    {}(&values, {}frame);
}}

"#,
            binding.native_symbol(),
            if binding.has_counter() {
                "counter, "
            } else {
                ""
            }
        )
        .unwrap();
    }
}

impl MessagePack {
    pub(super) fn render_source_preamble(output: &mut String) {
        output.push_str(
            r#"/* Stateless message encoders. Each call initializes the complete payload. */
#include "MessagePack_private.h"


"#,
        );
    }
    pub(super) fn render_public_header_preamble(output: &mut String) {
        output.push_str(
            r#"/* Stateless encoders for network message values. */
#pragma once

#include "YamcanNetwork.h"

"#,
        );
    }
    pub(super) fn render_private_header_preamble(output: &mut String) {
        output.push_str(
            r#"/* Field writers shared by stateless encoders and scheduled packing. */
#pragma once
#include "MessagePack_generated.h"

"#,
        );
    }

    pub(super) fn render_field_writers(codegen: &CCodegen, output: &mut String) {
        for bus in &codegen.schedule.tx_buses {
            for group in &bus.writers {
                for field in &group.fields {
                    field.render_function(output, &bus.name, &group.message);
                }
                output.push_str("\n\n");
            }
        }
    }
}

impl Schedule {
    pub(super) fn render_source_preamble(output: &mut String) {
        output.push_str(
            r#"/**
 * TxSchedule_generated.c
 * Application bindings, injection slots, and transmit schedule.
 */

/******************************************************************************
 *                             I N C L U D E S
 ******************************************************************************/

#include "YamcanConfig.h"

#ifdef YAMCAN_TX_SUBMIT
#include "MessagePack_private.h"
#include "YamcanTx.h"
#include "YamcanRxStore.h"
#include "CANIO_componentSpecific.h"
#include "YamcanTx_private.h"
#include "TemporaryStubbing.h"

/******************************************************************************
 *                  I N J E C T E D   M E S S A G E S
 ******************************************************************************/
"#,
        );
    }

    pub(super) fn render_submit_guard_end(output: &mut String) {
        output.push_str("#endif // YAMCAN_TX_SUBMIT\n");
    }

    pub(super) fn render_stubbing_header_preamble(output: &mut String) {
        output.push_str(
            r#"/*
 * TemporaryStubbing.h
 * Default transmit predicates
 */


#include "YamcanTx.h"

/*******************************************************************************
 *                              D E F I N E S
 ******************************************************************************/

"#,
        );
    }

    pub(super) fn render_transmit_predicates(schedule: &TxSchedule, output: &mut String) {
        let tx_buses = &schedule.tx_buses;
        for bus in tx_buses.iter() {
            for message in bus.messages.iter() {
                write!(
                    output,
                    r#"
#ifndef transmit_{}
#define transmit_{} true
#endif
"#,
                    message.name, message.name
                )
                .unwrap();
            }
        }
    }
    pub(super) fn render_header_preamble(output: &mut String) {
        output.push_str(
            r#"/*
 * TxSchedule_generated.h
 * Scheduled transmit and injection.
 */

#pragma once

/******************************************************************************
 *                             I N C L U D E S
 ******************************************************************************/

#include "YamcanConfig.h"

#ifdef YAMCAN_TX_SUBMIT
#include "YamcanNetwork.h"
#include "Utility.h"

"#,
        );
    }

    pub(super) fn render_scheduler_declarations(output: &mut String) {
        output.push_str(
            r#"/******************************************************************************
 *                      S C H E D U L E R   A P I
 ******************************************************************************/


void CANTX_init(uint32_t now_ms);
// True when the transport accepted one frame on this bus.
bool CANTX_step(CAN_bus_E bus, uint32_t now_ms);
bool CANTX_inject(const CAN_frame_S *message);

"#,
        );
    }

    pub(super) fn render_pending_declarations(schedule: &TxSchedule, output: &mut String) {
        for message in schedule.injected() {
            write!(
                output,
                r#"bool CANTX_isInjectionPending_{}(void);
"#,
                message.prefix()
            )
            .unwrap();
        }
    }
}
