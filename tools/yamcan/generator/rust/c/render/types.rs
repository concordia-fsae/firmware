//! C spellings for value types, ABI scalars, and numeric literals.

use std::fmt;

use serde_json::Number;

use crate::abi_model::AbiScalar;
use crate::c::codegen::CValueType;
use crate::wire::number_string;

impl fmt::Display for CValueType {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Scalar(value) => formatter.write_str(value.name()),
            Self::Discrete(name) => write!(formatter, "CAN_{name}_E"),
        }
    }
}

impl AbiScalar {
    pub(super) fn c_type(self) -> &'static str {
        match self {
            Self::Value(value) => value.name(),
            Self::EnumI32 => "int32_t",
        }
    }
}

pub(super) fn c_literal(value: &Number, floating: bool) -> String {
    if floating {
        format!(
            "{}f",
            number_string(&Number::from_f64(value.as_f64().unwrap()).unwrap())
        )
    } else if value.is_f64() {
        (value.as_f64().unwrap() as i128).to_string()
    } else {
        value.to_string()
    }
}
