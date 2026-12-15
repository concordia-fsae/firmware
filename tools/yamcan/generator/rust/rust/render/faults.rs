//! Render fault identifiers and conversions.

use std::fmt::Write as _;

use crate::codegen::{pascal, sanitize};
use crate::rust::RustCodegen;
use crate::rust::render::Faults;

impl Faults {
    pub(super) fn render_header(output: &mut String) {
        output.push_str(
            r#"/*
 * rust_faults_generated.rs
 * Generated Rust fault identifiers.
 */


"#,
        );
    }

    pub(super) fn render_sent_fault_enum(codegen: &RustCodegen, output: &mut String) {
        output.push_str(
            r#"#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum FmFault {
"#,
        );
        for (fault, index) in &codegen.sent_faults {
            let variant = pascal(fault);
            write!(
                output,
                r#"    {} = {},
"#,
                variant, index
            )
            .unwrap();
        }
        output.push_str(
            r#"}

"#,
        );
    }

    pub(super) fn render_sent_fault_accessors(codegen: &RustCodegen, output: &mut String) {
        output.push_str(
            r#"impl FmFault {
    pub fn from_raw(value: i32) -> Option<Self> {
        match value {
"#,
        );
        for (fault, index) in &codegen.sent_faults {
            let variant = pascal(fault);
            write!(
                output,
                r#"            {} => Some(Self::{}),
"#,
                index, variant
            )
            .unwrap();
        }
        output.push_str(
            r#"            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
"#,
        );
        for (fault, _) in &codegen.sent_faults {
            let variant = pascal(fault);
            write!(
                output,
                r#"            Self::{} => "{}",
"#,
                variant, fault
            )
            .unwrap();
        }
        output.push_str(
            r#"        }
    }

    pub fn as_raw(self) -> i32 {
        self as i32
    }
}

"#,
        );
    }

    pub(super) fn render_try_from_i32_for_fault(output: &mut String) {
        output.push_str(
            r#"impl core::convert::TryFrom<i32> for FmFault {
    type Error = i32;

    fn try_from(value: i32) -> Result<Self, Self::Error> {
        Self::from_raw(value).ok_or(value)
    }
}

"#,
        );
    }

    pub(super) fn render_from_fault_for_i32(output: &mut String) {
        output.push_str(
            r#"impl From<FmFault> for i32 {
    fn from(value: FmFault) -> Self {
        value.as_raw()
    }
}

"#,
        );
    }

    pub(super) fn render_fault_count(codegen: &RustCodegen, output: &mut String) {
        let fault_count = if codegen.sent_faults.is_empty() {
            0
        } else {
            codegen.fault_count
        };
        writeln!(output, "pub const FM_FAULT_COUNT: i32 = {fault_count};").unwrap();
    }

    pub(super) fn render_received_faults(codegen: &RustCodegen, output: &mut String) {
        if !codegen.received_faults.is_empty() {
            output.push_str(
                r#"
pub mod received_fault {
"#,
            );
            for (fault, index) in &codegen.received_faults {
                let fault = sanitize(fault).to_ascii_uppercase();
                writeln!(output, "    pub const {fault}: i32 = {index};").unwrap();
            }
            output.push_str(
                r#"}
"#,
            );
        }
    }
}
