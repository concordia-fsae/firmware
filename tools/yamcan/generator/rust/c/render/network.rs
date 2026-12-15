//! Render the node's CAN network definitions and message types.

use std::fmt::Write as _;

use crate::c::codegen::CValueType;
use crate::c::render::Network;
use crate::codegen::Codegen;

impl Network {
    pub(super) fn render_defines_header_preamble(output: &mut String) {
        output.push_str(
            r#"/*
 * NetworkDefines_generated.h
 * Node specific Network deifnitions
 */

 #pragma once

/******************************************************************************
 *                             I N C L U D E S
 ******************************************************************************/

#include "YamcanTypes.h"

/*****************************************************V*************************
 *                              D E F I N E S
 ******************************************************************************/

// Network Properties
"#,
        );
    }

    pub(super) fn render_duplicate_nodes(context: &Codegen, output: &mut String) {
        let first_duplicate = context
            .received()
            .map(|frame| context.sender(frame))
            .find(|sender| sender.duplicate_index.is_some());
        if let Some(sender) = first_duplicate {
            let group = sender.name.to_ascii_uppercase();
            output.push_str(
                r#"typedef enum
{
"#,
            );
            for index in 0..sender.duplicate_count.unwrap() {
                write!(
                    output,
                    r#"    CAN_DUPLICATENODE_{group}{index},
"#
                )
                .unwrap();
            }
            write!(
                output,
                r#"    CAN_DUPLICATENODE_{group}_COUNT,
}} CAN_DUPLICATENODE_{group}_E;
"#
            )
            .unwrap();
        }
    }

    pub(super) fn render_node_properties(context: &Codegen, output: &mut String) {
        output.push_str(
            r#"
// Node Properties
"#,
        );
        if let Some(node_offset) = context.node().duplicate_index {
            write!(
                output,
                r#"#define CAN_NODE_OFFSET {node_offset}
"#
            )
            .unwrap();
        }
    }

    pub(super) fn render_bus_enum(context: &Codegen, output: &mut String) {
        output.push_str(
            r#"typedef enum
{
"#,
        );
        for bus in context.buses() {
            let name = bus.name(context).to_ascii_uppercase();
            write!(
                output,
                r#"    CAN_BUS_{},
"#,
                name
            )
            .unwrap();
        }
        output.push_str("    CAN_BUS_COUNT,\n} CAN_bus_E;\n\n");
    }

    pub(super) fn render_bus_config(context: &Codegen, output: &mut String) {
        output.push_str("static const CAN_busConfig_T CAN_busConfig[CAN_BUS_COUNT] = {\n");
        for bus in context.buses() {
            let name = bus.name(context).to_ascii_uppercase();
            if bus.baudrate(context).is_none() {
                write!(
                    output,
                    r#"    [CAN_BUS_{}] = {{ }},
"#,
                    name
                )
                .unwrap();
            } else {
                write!(
                    output,
                    r#"    [CAN_BUS_{}] = {{ .baudrate = {}, }},
"#,
                    name,
                    match bus.baudrate(context) {
                        Some(500_000) => "CAN_BAUDRATE_500KBIT",
                        Some(1_000_000) => "CAN_BAUDRATE_1MBIT",
                        _ => unreachable!("unsupported baud rate"),
                    }
                )
                .unwrap();
            }
        }
        output.push_str(
            r#"};
"#,
        );
    }

    pub(super) fn render_frame_ids(context: &Codegen, output: &mut String) {
        for bus in context.buses() {
            let name = bus.name(context).to_ascii_uppercase();
            write!(
                output,
                r#"
// {}
// Transmission ID's
"#,
                name
            )
            .unwrap();
            for frame in bus.transmitted(context) {
                write!(
                    output,
                    r#"#define CAN_{name}_{}_ID {:#x}U
#define CAN_{name}_{}_CRC {:#x}U
"#,
                    context.tx_name(frame),
                    frame.arbitration_id,
                    frame.name,
                    frame.wire_crc
                )
                .unwrap();
            }
            output.push_str(
                r#"// Reception ID's
"#,
            );
            for frame in context
                .received()
                .filter(|frame| frame.transmits_on(bus.name(context)))
            {
                write!(
                    output,
                    r#"#define CAN_{name}_{}_ID {:#x}U
#define CAN_{name}_{}_CRC {:#x}U
"#,
                    frame.name, frame.arbitration_id, frame.name, frame.wire_crc
                )
                .unwrap();
            }
        }
    }
    pub(super) fn render_types_header_preamble(output: &mut String) {
        output.push_str(
            r#"
/*
 * NetworkTypes_generated.h
 * Network message values, signal enums, and fault bit positions.
 */

#pragma once

#include "LIB_Types.h"

"#,
        );
    }

    pub(super) fn render_received_fault_defines(context: &Codegen, output: &mut String) {
        let faults_received = context.received_faults();
        if !faults_received.is_empty() {
            output.push_str(
                r#"
/******************************************************************************
 *                              D E F I N E S
 ******************************************************************************/
"#,
            );
            for (_, faults) in &faults_received {
                output.push_str(
                    r#"
"#,
                );
                for (fault, index) in faults.iter() {
                    write!(
                        output,
                        r#"#define FM_FAULT_{} {}
"#,
                        fault.to_ascii_uppercase(),
                        index
                    )
                    .unwrap();
                }
            }
        }
    }

    pub(super) fn render_fault_enum(context: &Codegen, output: &mut String) {
        let faults_received = context.received_faults();
        let faults_sent = context.sent_faults().collect::<Vec<_>>();
        let fault_count = faults_sent
            .last()
            .map(|(_, index)| *index + 1)
            .or_else(|| {
                faults_received
                    .last()
                    .and_then(|(_, group)| group.last())
                    .map(|(_, index)| *index + 1)
            })
            .unwrap_or(0);
        let has_faults = context
            .transmitted()
            .any(|frame| frame.fault_message && !frame.forwarded);
        output.push_str(
            r#"
/******************************************************************************
 *                             T Y P E D E F S
 ******************************************************************************/

"#,
        );
        if has_faults {
            output.push_str(
                r#"
typedef enum
{
"#,
            );
            for (fault, index) in faults_sent.iter() {
                write!(
                    output,
                    r#"    FM_FAULT_{} = {},
"#,
                    fault.to_ascii_uppercase(),
                    index
                )
                .unwrap();
            }
            write!(
                output,
                r#"    FM_FAULT_COUNT = {},
}} FM_fault_E;
"#,
                fault_count
            )
            .unwrap();
        }
    }

    pub(super) fn render_signal_enums(context: &Codegen, output: &mut String) {
        for table in &context.network().discrete_values {
            let group = table.name.to_ascii_uppercase();
            output.push_str(
                r#"
typedef enum
{
"#,
            );
            for (label, value) in &table.values {
                write!(
                    output,
                    r#"    CAN_{group}_{label} = {value}U,
"#
                )
                .unwrap();
            }
            write!(
                output,
                r#"}} CAN_{}_E;
"#,
                table.name
            )
            .unwrap();
        }
    }

    pub(super) fn render_message_types(context: &Codegen, output: &mut String) {
        output.push_str(
            r#"
"#,
        );
        for frame in context.transmitted().filter(|frame| !frame.forwarded) {
            let mut fields = frame.value_fields().peekable();
            if fields.peek().is_none() {
                continue;
            }
            output.push_str(
                r#"typedef struct
{
"#,
            );
            for field in fields {
                write!(
                    output,
                    r#"    {} {};
"#,
                    CValueType::from(field),
                    context.rx_name(frame, &field.name)
                )
                .unwrap();
            }
            write!(
                output,
                r#"}} CAN_{}_S;

"#,
                context.rx_name(frame, &frame.name)
            )
            .unwrap();
        }
    }
}
