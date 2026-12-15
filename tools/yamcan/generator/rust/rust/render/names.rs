//! Rust names and scalar spellings shared across generated files.

use crate::abi_model::{AbiScalar, suffix};
use crate::codegen::{Codegen, pascal, sanitize};
use crate::network_model::{Frame, Signal, ValueType};

pub(super) fn signal_type(bus: &str, message: &str, display_name: &str) -> String {
    format!(
        "{}_{}_SIGNAL",
        format!("{}_{message}", bus).to_ascii_uppercase(),
        sanitize(display_name).to_ascii_uppercase()
    )
}

pub(super) fn signal_variant(bus: &str, message: &str, signal: &Signal) -> String {
    pascal(&format!("{}_{message}_{}", bus, suffix(&signal.name)))
}

pub(super) fn field_name(context: &Codegen, frame: &Frame, signal: &Signal) -> String {
    let sender = context.sender(frame);
    sanitize(if sender.duplicate_index.is_some() {
        suffix(&signal.name)
    } else {
        &signal.name
    })
}

pub(super) fn message_type_name(bus: &str, message: &str) -> String {
    pascal(&format!("{bus}_{message}"))
}
pub(super) fn ty(scalar: AbiScalar) -> &'static str {
    let AbiScalar::Value(value) = scalar else {
        return "c_int";
    };
    match value {
        ValueType::F32 => "f32",
        ValueType::F64 => "f64",
        ValueType::U8 => "u8",
        ValueType::U16 => "u16",
        ValueType::U32 => "u32",
        ValueType::U64 => "u64",
        ValueType::I8 => "i8",
        ValueType::I16 => "i16",
        ValueType::I32 => "i32",
        ValueType::I64 => "i64",
        ValueType::Boolean => "bool",
    }
}
