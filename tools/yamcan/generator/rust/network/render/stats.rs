//! Render network bus statistics.

use std::fmt::Write as _;

use serde_json::Number;

use crate::network::codegen::StatsCodegen;
use crate::network::render::StatsFile;
use crate::wire::number_string;

impl StatsFile {
    pub(super) fn render_overview(codegen: &StatsCodegen, output: &mut String) {
        let name = codegen.bus_name.to_ascii_uppercase();
        let usage = codegen.usage();
        let bits_per_second = codegen.bits_per_second;
        let frames_per_second = codegen.frames_per_second;
        let description = if let Some(rate) = codegen.baudrate {
            let pct = number_string(&Number::from_f64(usage * 100.0).unwrap());
            format!("Baudrate: {rate}; Usage: {pct}%")
        } else {
            "Interface Type: virtual; Usage: n/a".into()
        };
        write!(output,
            "CAN Bus Statistics for '{name}'; {description}\nTotal Bits Transmitted/s: {}; Total Messages Transmitted/s: {}\n",
            bits_per_second as u64, frames_per_second as u64
        ).unwrap();
    }

    pub(super) fn render_unscheduled(codegen: &StatsCodegen, output: &mut String) {
        let unscheduled_frames = codegen.unscheduled_frames;
        let unscheduled_bits = codegen.unscheduled_bits;
        if unscheduled_frames > 0 {
            writeln!(output, "Total Bits Unscheduled: {unscheduled_bits}; Total Messages Unscheduled: {unscheduled_frames}").unwrap();
        }
    }

    pub(super) fn render_totals(codegen: &StatsCodegen, output: &mut String) {
        let scheduled_frames = codegen.scheduled_frames;
        writeln!(
            output,
            "Total Nodes: {}; Count Messages: {scheduled_frames}",
            codegen.node_count
        )
        .unwrap();
    }
}
