//! Render the RX storage, its accessors, and its shared layout.

use std::fmt::Write as _;

use crate::c::codegen::{
    CDecoderSymbol, CEntry, CPayloadRead, CReceivedFrame, CStoreBus, CStoreContext, CStoreField,
    CStoredMessage, PayloadOffset,
};
use crate::c::render::{RxStore, YamcanShared};

impl CPayloadRead {
    fn source_expression(&self) -> String {
        let data = if self.retained_raw {
            "entry->raw.u8"
        } else {
            "entry->payload"
        };
        match self.offset {
            PayloadOffset::Start => data.into(),
            PayloadOffset::Byte(offset) => format!("({data} + {offset}U)"),
            PayloadOffset::SignalBit => format!("({data} + bit / 8U)"),
        }
    }

    fn decoded_value(&self, decoder: &CDecoderSymbol, payload: &str, shift: u8) -> String {
        let call = format!("{decoder}({payload}, {shift}U)");
        if self.seen {
            format!("seen ? {call} : 0")
        } else {
            call
        }
    }
}

fn node_arg(duplicate: bool) -> &'static str {
    if duplicate { ", uint8_t nodeId" } else { "" }
}

fn health_arg(duplicate: bool) -> &'static str {
    if duplicate { "uint8_t nodeId" } else { "void" }
}

fn node_index(duplicate: bool) -> &'static str {
    if duplicate { "[nodeId]" } else { "" }
}

fn node_array(count: Option<u32>) -> String {
    count.map(|count| format!("[{count}U]")).unwrap_or_default()
}

fn reader_name(bus: &str, member: &str) -> String {
    format!("CANRX_{bus}_readField_{member}")
}

impl CStoredMessage {
    fn values_type(&self, bus: &str) -> String {
        format!("CANRX_{bus}_{}_values_S", self.name)
    }

    fn values_parameter(&self, bus: &str) -> String {
        if self.has_fields {
            format!("{} *val", self.values_type(bus))
        } else {
            format!("uint8_t payload[{}U]", self.length)
        }
    }

    fn store_slot(&self) -> String {
        format!("msgrx->{}{}", self.name, node_index(self.duplicate))
    }
}

impl CStoreField {
    fn cache_slot(&self, duplicate: bool) -> String {
        format!("msgrx->signal_{}{}", self.member, node_index(duplicate))
    }
}

impl CEntry {
    fn render_payload_read(&self, bus: &str, read: &CPayloadRead) -> String {
        let record = self;
        let mut output = String::new();
        write!(
            output,
            r#"    uint32_t irq = YAMCAN_startRead();
{}    memcpy(payload, {}, {}U);
"#,
            record.render_entry(bus),
            read.source_expression(),
            read.length
        )
        .unwrap();
        if read.seen {
            output.push_str(
                r#"    bool seen = entry->seen;
"#,
            );
        }
        write!(
            output,
            r#"    CANRX_MESSAGE_health_E health = YAMCAN_finishRead(irq, &entry->timestamp, {}U);
"#,
            record.timeout
        )
        .unwrap();
        output
    }

    fn render_entry(&self, bus: &str) -> String {
        let name = &self.name;
        let index = node_index(self.duplicate);
        let slot = format!("CANRX_{bus}_messages.{name}{index}");
        let entry = if self.duplicate {
            format!("CANRX_{bus}_entry_{name}(nodeId)")
        } else {
            format!("&{slot}")
        };
        let mut output = String::new();
        write!(
            output,
            r#"    __typeof__({}) *entry = {};
"#,
            slot, entry
        )
        .unwrap();
        output
    }
}

impl CStoreContext {
    pub(super) fn render_health_at_current_time(&self, output: &mut String) {
        if self.has_received {
            output.push_str(r#"static CANRX_MESSAGE_health_E CANRX_healthAtCurrentTime(uint32_t timestamp, uint32_t timeout)
{
    return CANRX_healthFromTimestamp(timestamp, YAMCAN_GET_TIME_MS(), timeout);
}

"#);
        }
    }

    pub(super) fn render_finish_read(&self, output: &mut String) {
        if self.has_snapshot {
            output.push_str(r#"static CANRX_MESSAGE_health_E YAMCAN_finishRead(uint32_t irq, const uint32_t *timestamp_ms, uint32_t timeout)
{
    const uint32_t timestamp = __atomic_load_n(timestamp_ms, __ATOMIC_RELAXED);
    CANRX_MESSAGE_health_E health = CANRX_healthFromTimestamp(timestamp, YAMCAN_GET_TIME_MS(), timeout);
    YAMCAN_PREEMPT_ENABLE(irq);
    return health;
}
"#);
        }
    }

    pub(super) fn render_health_from_timestamp(output: &mut String) {
        output.push_str(r#"
/******************************************************************************
 *                       P U B L I C  F U N C T I O N S
 ******************************************************************************/

inline __attribute__((always_inline)) CANRX_MESSAGE_health_E CANRX_healthFromTimestamp(uint32_t timestamp_ms, uint32_t now_ms, uint32_t timeout_ms)
{
    return timestamp_ms < (now_ms - timeout_ms) ? CANRX_MESSAGE_MIA : CANRX_MESSAGE_VALID;
}

"#);
    }

    pub(super) fn render_health_getters(&self, output: &mut String) {
        let rx_store_buses = &self.rx_store_buses;
        output.push_str(
            r#"
"#,
        );
        for bus in rx_store_buses.iter() {
            for message in bus.stored.iter() {
                write!(
                    output,
                    r#"
CANRX_MESSAGE_health_E CANRX_{}_getHealth_{}({})
{{
{}    const uint32_t timestamp = __atomic_load_n(&entry->timestamp, __ATOMIC_RELAXED);
    return CANRX_healthAtCurrentTime(timestamp, {}U);
}}
"#,
                    bus.upper,
                    message.name,
                    health_arg(message.duplicate),
                    message.location.render_entry(&bus.upper),
                    message.location.timeout
                )
                .unwrap();
            }
        }
    }

    pub(super) fn render_store_functions(&self, output: &mut String) {
        let rx_store_buses = &self.rx_store_buses;
        output.push_str(
            r#"
"#,
        );
        for bus in rx_store_buses.iter() {
            for message in bus.stored.iter() {
                write!(
                    output,
                    r#"
static void CANRX_{}_store_{}(CANRX_{}_messages_S* msgrx, const CAN_data_T *const m{})
{{
"#,
                    bus.upper,
                    message.name,
                    bus.upper,
                    node_arg(message.duplicate)
                )
                .unwrap();
                if message.unused_payload {
                    output.push_str(
                        r#"    UNUSED(m);
"#,
                    );
                }
                output.push_str(
                    r#"    uint32_t irq = YAMCAN_PREEMPT_DISABLE();
"#,
                );
                if message.validate {
                    output.push_str(
                        r#"    bool valid = true;
"#,
                    );
                }
                if let Some(counter) = &message.counter {
                    write!(
                        output,
                        r#"
    uint8_t oldCount = {};
    const {} newCount = {}(m->u8, {}U);
    YAMCAN_CACHE_STORE({}, newCount);
    if (!((newCount == oldCount + 1) ||
          ((oldCount == {}U) && (newCount == 0U))))
    {{
        valid = false;
    }}
"#,
                        counter.cache_slot(message.duplicate),
                        counter.c_type,
                        counter.decoder,
                        counter.bit,
                        counter.cache_slot(message.duplicate),
                        counter.mask
                    )
                    .unwrap();
                }
                if let Some(checksum) = &message.checksum {
                    write!(
                        output,
                        r#"
    const uint64_t received_checksum = {}_raw(m->u8, {}U);
    YAMCAN_CACHE_STORE({}, {}_fromRaw(received_checksum));
    if (received_checksum != {})
    {{
        valid = false;
    }}
"#,
                        checksum.decoder,
                        checksum.bit,
                        checksum.cache_slot(message.duplicate),
                        checksum.decoder,
                        message
                            .expected_checksum
                            .as_ref()
                            .expect("missing checksum descriptor")
                            .expression("m->u8")
                    )
                    .unwrap();
                }
                output.push_str(
                    r#"
"#,
                );
                if message.validate {
                    output.push_str(
                        r#"    if (!valid)
    {
        YAMCAN_PREEMPT_ENABLE(irq);
        return;
    }
"#,
                    );
                }
                output.push_str(
                    r#"
"#,
                );
                if message.has_fields {
                    if message.read.seen {
                        write!(
                            output,
                            r#"#if YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_LAZY
    {}.seen = true;
#endif
"#,
                            message.store_slot()
                        )
                        .unwrap();
                    }
                    if !message.raw {
                        write!(
                            output,
                            r#"#if YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_LAZY
    memcpy({}.payload, m->u8, {}U);
#endif
"#,
                            message.store_slot(),
                            message.length
                        )
                        .unwrap();
                    }
                    write!(
                        output,
                        r#"#if YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_EAGER
    CANRX_{}_{}_values_S values;
    CANRX_{}_unpack_{}(m->u8, &values);
"#,
                        bus.upper, message.name, bus.upper, message.name
                    )
                    .unwrap();
                    for member in message.members.iter() {
                        write!(
                            output,
                            r#"    YAMCAN_CACHE_STORE({}.values.{}, values.{});
"#,
                            message.store_slot(),
                            member,
                            member
                        )
                        .unwrap();
                    }
                    output.push_str(
                        r#"#endif
"#,
                    );
                }
                for field in message.multi_source.iter() {
                    write!(
                        output,
                        r#"    YAMCAN_CACHE_STORE({}, {}(m->u8, {}U));
"#,
                        field.cache_slot(message.duplicate),
                        field.decoder,
                        field.bit
                    )
                    .unwrap();
                }
                write!(
                    output,
                    r#"    __atomic_store_n(&{}.timestamp, YAMCAN_GET_TIME_MS(), __ATOMIC_RELAXED);
"#,
                    message.store_slot()
                )
                .unwrap();
                if message.raw {
                    write!(
                        output,
                        r#"    {}.raw = *m;
"#,
                        message.store_slot()
                    )
                    .unwrap();
                }
                if message.bridged {
                    write!(
                        output,
                        r#"    __atomic_store_n(&{}.new_message, true, __ATOMIC_RELAXED);
"#,
                        message.store_slot()
                    )
                    .unwrap();
                }
                output.push_str(
                    r#"    YAMCAN_PREEMPT_ENABLE(irq);
}
"#,
                );
            }
        }
    }

    pub(super) fn render_store_dispatch(&self, output: &mut String) {
        let rx_store_buses = &self.rx_store_buses;
        output.push_str(
            r#"
void CANRX_storeFrame(const CAN_frame_S *message)
{
    if (message->rtr || message->len > sizeof(message->data))
    {
        return;
    }
"#,
        );
        for bus in rx_store_buses.iter() {
            if !bus.frames.is_empty() {
                write!(
                    output,
                    r#"    if (message->bus == CAN_BUS_{})
    {{
        switch (message->id)
        {{
"#,
                    bus.upper
                )
                .unwrap();
                for frame in bus.frames.iter() {
                    write!(
                        output,
                        r#"            case {}:
                if (message->len >= {}U)
                {{
                    CANRX_{}_store_{}(&CANRX_{}_messages, &message->data{});
                }}
                return;
"#,
                        frame.id_macro(&bus.upper),
                        frame.length,
                        bus.upper,
                        frame.store,
                        bus.upper,
                        frame.index_arg()
                    )
                    .unwrap();
                }
                output.push_str(
                    r#"            default:
                break;
        }
    }
"#,
                );
            }
        }
        output.push_str(
            r#"}

"#,
        );
    }
}

impl CStoreBus {
    fn prefix(&self) -> String {
        format!("CANRX_{}", self.upper)
    }

    pub(super) fn render_duplicate_entry_accessor(
        &self,
        output: &mut String,
        message: &CStoredMessage,
    ) {
        if message.duplicate {
            write!(
                output,
                r#"static __typeof__({}_messages.{}[0]) *{}_entry_{}(uint8_t nodeId)
{{
    return &{}_messages.{}[nodeId];
}}
"#,
                self.prefix(),
                message.name,
                self.prefix(),
                message.name,
                self.prefix(),
                message.name
            )
            .unwrap();
        }
    }

    pub(super) fn render_lazy_signal_readers(&self, output: &mut String, message: &CStoredMessage) {
        for reader in message.readers.iter() {
            write!(
                output,
                r#"#if YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_LAZY
static CANRX_MESSAGE_health_E {}({} *val, unsigned bit{})
{{
    uint8_t payload[1];
{}    const uint8_t bits = (uint8_t)(payload[0] >> (bit % 8U));
    *val = {};
    return health;
}}
#endif
"#,
                reader_name(&self.upper, &reader.member),
                reader.c_type,
                node_arg(message.duplicate),
                message
                    .location
                    .render_payload_read(&self.upper, &reader.read),
                reader.read.decoded_value(&reader.decoder, "&bits", 0)
            )
            .unwrap();
        }
    }

    pub(super) fn render_message_getter(&self, output: &mut String, message: &CStoredMessage) {
        if message.has_fields {
            write!(
                output,
                r#"CANRX_MESSAGE_health_E {}_getMessage_{}({}_{}_values_S *val{})
{{
#if YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_LAZY
    uint8_t payload[{}U];
{}"#,
                self.prefix(),
                message.name,
                self.prefix(),
                message.name,
                node_arg(message.duplicate),
                message.length,
                message
                    .location
                    .render_payload_read(&self.upper, &message.read)
            )
            .unwrap();
            if message.read.seen {
                write!(
                    output,
                    r#"    if (!seen)
    {{
        *val = ({}_{}_values_S){{0}};
        return health;
    }}
"#,
                    self.prefix(),
                    message.name
                )
                .unwrap();
            }
            write!(
                output,
                r#"    {}_unpack_{}(payload, val);
    return health;
#else
    uint32_t irq = YAMCAN_startRead();
{}    *val = entry->values;
    return YAMCAN_finishRead(irq, &entry->timestamp, {}U);
#endif
}}
"#,
                self.prefix(),
                message.name,
                message.location.render_entry(&self.upper),
                message.location.timeout
            )
            .unwrap();
        } else {
            if message.raw {
                write!(
                    output,
                    r#"CANRX_MESSAGE_health_E {}_getMessage_{}(uint8_t payload[{}U]{})
{{
{}    return health;
}}
"#,
                    self.prefix(),
                    message.name,
                    message.length,
                    node_arg(message.duplicate),
                    message
                        .location
                        .render_payload_read(&self.upper, &message.read)
                )
                .unwrap();
            }
        }
    }

    pub(super) fn render_signal_getters(&self, output: &mut String) {
        output.push('\n');
        for getter in self.getters.iter() {
            write!(
                output,
                r#"
CANRX_MESSAGE_health_E {}({} * const val{})
{{
"#,
                getter.abi.symbol(),
                getter.c_type,
                node_arg(getter.abi.has_node_id())
            )
            .unwrap();
            if getter.deferred {
                output.push_str(
                    r#"#if YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_LAZY
"#,
                );
                if let Some(reader) = &getter.reader {
                    let node_arg = if getter.abi.has_node_id() {
                        ", nodeId"
                    } else {
                        ""
                    };
                    write!(
                        output,
                        r#"    return {}(val, {}U{node_arg});
"#,
                        reader_name(&self.upper, reader),
                        getter.start_bit
                    )
                    .unwrap();
                } else {
                    write!(
                        output,
                        r#"    uint8_t payload[{}U];
{}    *val = {};
    return health;
"#,
                        getter.read.length,
                        getter
                            .location
                            .render_payload_read(&self.upper, &getter.read),
                        getter
                            .read
                            .decoded_value(&getter.decoder, "payload", getter.decode_shift)
                    )
                    .unwrap();
                }
                output.push_str(
                    r#"#else
"#,
                );
            }
            let cache = if getter.deferred {
                format!("entry->values.{}", getter.abi.member())
            } else {
                format!(
                    "{}_messages.signal_{}{}",
                    self.prefix(),
                    getter.abi.member(),
                    node_index(getter.abi.has_node_id())
                )
            };
            write!(
                output,
                r#"{}    if (YAMCAN_CACHE_LOCK_FREE({}))
    {{
        __atomic_load(&{}, val, __ATOMIC_RELAXED);
        return CANRX_healthAtCurrentTime(__atomic_load_n(&entry->timestamp, __ATOMIC_RELAXED), {}U);
    }}
    uint32_t irq = YAMCAN_startRead();
    *val = {};
    return YAMCAN_finishRead(irq, &entry->timestamp, {}U);
"#,
                getter.location.render_entry(&self.upper),
                cache,
                cache,
                getter.location.timeout,
                cache,
                getter.location.timeout
            )
            .unwrap();
            if getter.deferred {
                output.push_str(
                    r#"#endif
"#,
                );
            }
            output.push_str(
                r#"}
"#,
            );
        }
    }
}

impl RxStore {
    pub(super) fn render_source_preamble(output: &mut String) {
        output.push_str(
            r#"/*
 * RxStore_generated.c
 * Retained RX state, stream validation, and accessors.
 */

/******************************************************************************
 *                             I N C L U D E S
 ******************************************************************************/

#include "YamcanRxStore.h"
#include "YamcanRx_private.h"
#include "YamcanUnpack.h"
#include "YamcanConfig.h"
#include "CANIO_componentSpecific.h"
#include <string.h>

/******************************************************************************
 *                          P R I V A T E  D E F I N E S
 ******************************************************************************/

"#,
        );
        output.push_str(
            r#"
"#,
        );
    }

    pub(super) fn render_header_preamble(output: &mut String) {
        output.push_str(
            r#"/*
 * RxStore_generated.h
 * CAN receive accessors and dispatch declarations.
 */

#pragma once

/******************************************************************************
 *                             I N C L U D E S
 ******************************************************************************/

#include "YamcanNetwork.h"
#include "Utility.h"
#include "YamcanShared.h"

/******************************************************************************
 *                              D E F I N E S
 ******************************************************************************/

"#,
        );
    }

    pub(super) fn render_message_storage_aliases(
        store_context: &CStoreContext,
        output: &mut String,
    ) {
        let context = store_context;
        let rx_store_buses = &context.rx_store_buses;
        for bus in rx_store_buses.iter() {
            write!(
                output,
                r#"#define {}_messages (g_yamcan->{}_messages)
"#,
                bus.prefix(),
                bus.name
            )
            .unwrap();
        }
    }

    pub(super) fn render_health_getter_declarations(
        store_context: &CStoreContext,
        output: &mut String,
    ) {
        let context = store_context;
        let rx_store_buses = &context.rx_store_buses;
        output.push_str(
            r#"
/******************************************************************************
 *            P U B L I C  F U N C T I O N  P R O T O T Y P E S
 ******************************************************************************/

// Message health
"#,
        );
        for bus in rx_store_buses.iter() {
            for message in bus.stored.iter() {
                write!(
                    output,
                    r#"CANRX_MESSAGE_health_E {}_getHealth_{}({});
"#,
                    bus.prefix(),
                    message.name,
                    health_arg(message.duplicate)
                )
                .unwrap();
            }
        }
    }

    pub(super) fn render_message_getter_declarations(
        store_context: &CStoreContext,
        output: &mut String,
    ) {
        let context = store_context;
        let rx_store_buses = &context.rx_store_buses;
        output.push_str(
            r#"
// Message getters
"#,
        );
        for bus in rx_store_buses.iter() {
            for message in bus.stored.iter() {
                if message.has_getter {
                    write!(
                        output,
                        r#"CANRX_MESSAGE_health_E {}_getMessage_{}({}{});
"#,
                        bus.prefix(),
                        message.name,
                        message.values_parameter(&bus.upper),
                        node_arg(message.duplicate)
                    )
                    .unwrap();
                }
            }
        }
    }

    pub(super) fn render_signal_getter_declarations(
        store_context: &CStoreContext,
        output: &mut String,
    ) {
        let context = store_context;
        let rx_store_buses = &context.rx_store_buses;
        output.push_str(
            r#"
// Signal getters
"#,
        );
        for bus in rx_store_buses.iter() {
            for getter in bus.getters.iter() {
                write!(
                    output,
                    r#"CANRX_MESSAGE_health_E {}({} * const val{});
"#,
                    getter.abi.symbol(),
                    getter.c_type,
                    node_arg(getter.abi.has_node_id())
                )
                .unwrap();
            }
        }
    }

    pub(super) fn render_store_declaration(output: &mut String) {
        output.push_str(
            r#"
// Store an incoming frame using its received DLC.
void CANRX_storeFrame(const CAN_frame_S *message);
"#,
        );
    }

    pub(super) fn render_inline_accessors_heading(output: &mut String) {
        output.push_str(
            r#"
/******************************************************************************
 *                       I N L I N E  A C C E S S O R S
 ******************************************************************************/
"#,
        );
    }
}

impl CReceivedFrame {
    fn id_macro(&self, bus: &str) -> String {
        format!("CAN_{bus}_{}_ID", self.name)
    }

    fn index_arg(&self) -> String {
        self.duplicate_index
            .map(|index| format!(", {index}"))
            .unwrap_or_default()
    }

    fn slot(&self, bus: &str) -> String {
        let index = node_array(self.duplicate_index);
        format!("CANRX_{bus}_messages.{}{index}", self.store)
    }

    pub(super) fn render_raw_message_getter(&self, output: &mut String, bus: &str) {
        if self.raw {
            write!(
                output,
                r#"
static inline CAN_data_T* CANRX_{}_rawMessage_{}(void)
{{
    return &{}.raw;
}}
"#,
                bus,
                self.name,
                self.slot(bus)
            )
            .unwrap();
        }
    }

    pub(super) fn render_bridge_waiting_getter(&self, output: &mut String, bus: &str) {
        if self.bridged {
            write!(
                output,
                r#"
static inline bool CANRX_{}_rawBridgeWaiting_{}(void)
{{
    return __atomic_load_n(&{}.new_message, __ATOMIC_RELAXED);
}}
"#,
                bus,
                self.name,
                self.slot(bus)
            )
            .unwrap();
        }
    }

    pub(super) fn render_bridge_waiting_setter(&self, output: &mut String, bus: &str) {
        if self.bridged {
            write!(
                output,
                r#"
static inline void CANRX_{}_setRawBridgeWaiting_{}(bool val)
{{
    __atomic_store_n(&{}.new_message, val, __ATOMIC_RELAXED);
}}
"#,
                bus,
                self.name,
                self.slot(bus)
            )
            .unwrap();
        }
    }
}

impl YamcanShared {
    pub(super) fn render_header(output: &mut String) {
        output.push_str(r#"/*
 * YamcanShared.h
 * Shared memory layout for yamcan RX state.
 */

#pragma once

/******************************************************************************
 *                             I N C L U D E S
 ******************************************************************************/

#include <assert.h>
#include <stdint.h>

#include "YamcanConfig.h"
#include "RxTypes_generated.h"

#ifndef YAMCAN_SHARED_SECTION
#define YAMCAN_SHARED_SECTION
#endif

/******************************************************************************
 *                           S H A R E D  S T A T E
 ******************************************************************************/

static_assert(YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_EAGER || YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_LAZY,
              "Select an RX decode mode in YamcanConfig.h");

"#);
    }

    pub(super) fn render_bus_storage_types(store_context: &CStoreContext, output: &mut String) {
        let context = store_context;
        let rx_store_buses = &context.rx_store_buses;
        for bus in rx_store_buses.iter() {
            output.push_str(
                r#"typedef struct
{
"#,
            );
            for signal in bus.getters.iter().filter(|getter| !getter.deferred) {
                write!(
                    output,
                    r#"    {} signal_{}{}; // [{}] {}
"#,
                    signal.c_type,
                    signal.abi.member(),
                    node_array(signal.duplicate_count),
                    signal.unit,
                    signal.description.as_deref().unwrap_or("None")
                )
                .unwrap();
            }
            for message in bus.stored.iter() {
                output.push_str(
                    r#"    struct {
        uint32_t timestamp;
"#,
                );
                if message.has_fields {
                    if message.read.seen {
                        output.push_str(
                            r#"#if YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_LAZY
        bool seen;
#endif
"#,
                        );
                    }
                    write!(
                        output,
                        r#"#if YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_EAGER
        {} values;
#endif
"#,
                        message.values_type(&bus.upper)
                    )
                    .unwrap();
                    if !message.raw {
                        write!(
                            output,
                            r#"#if YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_LAZY
        uint8_t payload[{}U];
#endif
"#,
                            message.length
                        )
                        .unwrap();
                    }
                }
                if message.raw {
                    output.push_str(
                        r#"        CAN_data_T raw;
"#,
                    );
                }
                if message.bridged {
                    output.push_str(
                        r#"        bool new_message;
"#,
                    );
                }
                write!(
                    output,
                    r#"    }} {}{};
"#,
                    message.name,
                    node_array(message.duplicate_count)
                )
                .unwrap();
            }
            write!(
                output,
                r#"}} CANRX_{}_messages_S;
"#,
                bus.upper
            )
            .unwrap();
        }
    }

    pub(super) fn render_shared_state_struct(store_context: &CStoreContext, output: &mut String) {
        let context = store_context;
        let rx_store_buses = &context.rx_store_buses;
        output.push_str(
            r#"
typedef struct {
    uint32_t seq;
"#,
        );
        for bus in rx_store_buses.iter() {
            write!(
                output,
                r#"    CANRX_{}_messages_S {}_messages;
"#,
                bus.upper, bus.name
            )
            .unwrap();
        }
        output.push_str("} YamcanShared;\n");
    }

    pub(super) fn render_shared_state_extern(output: &mut String) {
        output.push_str(
            r#"
extern YamcanShared *g_yamcan;
"#,
        );
    }

    pub(super) fn render_shared_init_declarations(output: &mut String) {
        output.push_str(
            r#"
void YAMCAN_shared_init_static(void);
int YAMCAN_shared_init_shm(const char *name);
"#,
        );
    }
}
