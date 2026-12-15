//! Render the DBC file for one bus.

use std::fmt::Write as _;

use crate::network::codegen::DbcCodegen;
use crate::network::render::DbcFile;
use crate::network_model::{DiscreteValues, Frame, Network, Signal};
use crate::wire::number_string;

fn render_frame(codegen: &DbcCodegen, network: &Network, frame: &Frame, output: &mut String) {
    let id = if frame.arbitration_id > 0x7ff {
        u64::from(frame.arbitration_id) + 0x8000_0000
    } else {
        u64::from(frame.arbitration_id)
    };
    write!(
        output,
        r#"BO_ {} {}: {} {}
"#,
        id,
        frame.name,
        frame.payload_length,
        frame.name.split_once('_').unwrap().0
    )
    .unwrap();
    for signal in &frame.signals {
        render_signal(codegen, network, signal, output);
    }
    output.push_str(
        r#"
"#,
    );
}

fn render_signal(codegen: &DbcCodegen, network: &Network, signal: &Signal, output: &mut String) {
    let wire = &signal.wire;
    let start = u32::from(wire.start_bit);
    let start = if wire.endianness == 0 {
        7 - (start % 8) + (start / 7) * 8
    } else {
        start
    };
    let receivers = signal
        .receivers
        .iter()
        .map(|node| {
            network.nodes[codegen.node_ids[node.as_str()]]
                .alias
                .to_ascii_uppercase()
        })
        .collect::<Vec<_>>()
        .join(",");
    let receivers = if receivers.is_empty() {
        "Vector__XXX"
    } else {
        &receivers
    };
    write!(
        output,
        r#"   SG_ {} : {}|{}@{}{} ({},{}) [{}|{}] "{}" {}
"#,
        signal.name,
        start,
        wire.bit_width,
        wire.endianness,
        wire.signedness,
        number_string(&wire.scale),
        number_string(&wire.offset),
        number_string(&wire.minimum),
        number_string(&wire.maximum),
        signal.unit,
        receivers
    )
    .unwrap();
}

impl DbcFile {
    pub(super) fn render_header(output: &mut String) {
        output.push_str(
            r#"
VERSION ""

NS_ :
	NS_DESC_
	CM_
	BA_DEF_
	BA_
	VAL_
	CAT_DEF_
	CAT_
	FILTER
	BA_DEF_DEF_
	EV_DATA_
	ENVVAR_DATA_
	SGTYPE_
	SGTYPE_VAL_
	BA_DEF_SGTYPE_
	BA_SGTYPE_
	SIG_TYPE_REF_
	VAL_TABLE_
	SIG_GROUP_
	SIG_VALTYPE_
	SIGTYPE_VALTYPE_
	BO_TX_BU_
	BA_DEF_REL_
	BA_REL_
	BA_DEF_DEF_REL_
	BU_SG_REL_
	BU_EV_REL_
	BU_BO_REL_
	SG_MUL_VAL_

BS_:

"#,
        );
    }

    pub(super) fn render_node_list(codegen: &DbcCodegen, network: &Network, output: &mut String) {
        let bus = codegen.bus(network);
        let nodes = bus
            .nodes
            .iter()
            .map(|name| name.to_ascii_uppercase())
            .collect::<Vec<_>>()
            .join(" ");
        writeln!(output, "BU_: {nodes}\n").unwrap();
    }

    pub(super) fn render_value_tables(output: &mut String, value_tables: &[(&str, String)]) {
        for (name, values) in value_tables.iter() {
            write!(
                output,
                r#"VAL_TABLE_ {} {};
"#,
                name, values
            )
            .unwrap();
        }
        output.push_str(
            r#"
"#,
        );
    }

    pub(super) fn render_frames(codegen: &DbcCodegen, network: &Network, output: &mut String) {
        let bus = codegen.bus(network);
        for frame in bus.frames.iter().map(|&id| &network.frames[id]) {
            render_frame(codegen, network, frame, output);
        }
    }

    pub(super) fn render_comments(codegen: &DbcCodegen, network: &Network, output: &mut String) {
        let bus = codegen.bus(network);
        write!(
            output,
            r#"
CM_ "{}";

"#,
            bus.description
        )
        .unwrap();
        for name in &bus.nodes {
            write!(
                output,
                r#"CM_ BU_ {} "{}";
"#,
                name.to_ascii_uppercase(),
                network.nodes[codegen.node_ids[name.as_str()]].description
            )
            .unwrap();
        }
        output.push_str(
            r#"
"#,
        );
        for frame in bus.frames.iter().map(|&id| &network.frames[id]) {
            write!(
                output,
                r#"CM_ BO_ {} "{}";
"#,
                frame.arbitration_id, frame.description
            )
            .unwrap();
        }
        output.push_str(
            r#"
"#,
        );
        for (id, signal) in codegen.signals(network) {
            write!(
                output,
                r#"CM_ SG_ {} {} "{}";
"#,
                id,
                signal.name,
                signal.description.as_deref().unwrap_or("None")
            )
            .unwrap();
        }
        output.push_str(
            r#"
"#,
        );
        output.push_str(
            &r#"
"#
            .repeat(bus.frames.len()),
        );
    }

    pub(super) fn render_signal_values(
        codegen: &DbcCodegen,
        network: &Network,
        output: &mut String,
        value_tables: &[(&str, String)],
    ) {
        output.push_str(
            r#"
"#,
        );
        for (id, signal) in codegen.signals(network) {
            let Some(table) = &signal.discrete_values else {
                continue;
            };
            let (_, values) = value_tables
                .iter()
                .find(|(name, _)| *name == table)
                .unwrap();
            write!(
                output,
                r#"VAL_ {} {} {};
"#,
                id, signal.name, values
            )
            .unwrap();
        }
        output.push_str(
            r#"
"#,
        );
    }

    pub(super) fn value_tables(tables: &[DiscreteValues]) -> Vec<(&str, String)> {
        tables
            .iter()
            .map(|table| {
                let values = table
                    .values
                    .iter()
                    .map(|(name, value)| format!("{value} \"{name}\""))
                    .collect::<Vec<_>>()
                    .join(" ");
                (table.name.as_str(), values)
            })
            .collect()
    }
}
