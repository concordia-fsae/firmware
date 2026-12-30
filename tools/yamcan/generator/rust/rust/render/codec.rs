//! Render typed Rust FFI blocks and CAN encode/decode adapters.

use std::fmt::Write as _;

use crate::abi_model::{AbiLayout, AbiScalar, BusAbi, StoreGetterAbi};
use crate::codegen::{Codegen, pascal};
use crate::network_model::{FrameSubscription, Signal};
use crate::rust::codegen::{Decoder, Encoder, received_frames};
use crate::rust::render::Codec;
use crate::rust::render::names::{field_name, message_type_name, signal_type, ty};

impl StoreGetterAbi {
    pub(super) fn render_declaration(&self, output: &mut String) {
        let symbol = self.symbol();
        let scalar = ty(self.scalar());
        let node_parameter = if self.has_node_id() {
            ", node_id: u8"
        } else {
            ""
        };
        writeln!(
            output,
            "    fn {symbol}(val: *mut {scalar}{node_parameter}) -> c_int;"
        )
        .unwrap();
    }
}

impl Decoder {
    fn values_type(&self) -> String {
        format!("{}_Values", self.symbol)
    }

    pub(super) fn render_declaration(&self, output: &mut String) {
        write!(output, "    fn {}(payload: *const u8, len: u8", self.symbol).unwrap();
        match self.layout {
            AbiLayout::Empty => {}
            AbiLayout::Struct => write!(output, ", values: *mut {}", self.values_type()).unwrap(),
            AbiLayout::Scalars => {
                for (index, scalar) in self.fields.iter().enumerate() {
                    write!(output, ", field{index}: *mut {}", ty(*scalar)).unwrap();
                }
            }
        }
        output.push_str(") -> bool;\n");
    }

    pub(super) fn render_values_struct(&self, output: &mut String) {
        if self.fields.is_empty() {
            return;
        }
        writeln!(
            output,
            "#[repr(C)]\n#[derive(Default)]\nstruct {} {{",
            self.values_type()
        )
        .unwrap();
        for (index, scalar) in self.fields.iter().enumerate() {
            writeln!(output, "    field{index}: {},", ty(*scalar)).unwrap();
        }
        output.push_str("}\n");
    }

    fn call_arguments(&self) -> String {
        let mut arguments = String::from("message.data.as_ptr(), message.dlc");
        match self.layout {
            AbiLayout::Empty => {}
            AbiLayout::Struct => arguments.push_str(", &mut values"),
            AbiLayout::Scalars => {
                for index in 0..self.fields.len() {
                    write!(arguments, ", &mut values.field{index}").unwrap();
                }
            }
        }
        arguments
    }
}

impl Encoder {
    fn render_declaration(&self, output: &mut String, indent: &str) {
        let mut parameters = Vec::new();
        match self.layout {
            AbiLayout::Empty => {}
            AbiLayout::Struct => parameters.push(format!(
                "values: *const {}",
                message_type_name(&self.bus, &self.message)
            )),
            AbiLayout::Scalars => {
                for (index, (_, scalar)) in self.fields.iter().enumerate() {
                    let scalar = if matches!(scalar, AbiScalar::EnumI32) {
                        "i32"
                    } else {
                        ty(*scalar)
                    };
                    parameters.push(format!("v{index}: {scalar}"));
                }
            }
        }
        if self.counter {
            parameters.push("counter: u8".into());
        }
        parameters.push("frame: *mut CanFrame".into());
        writeln!(
            output,
            "{indent}fn {}({});",
            self.symbol,
            parameters.join(", ")
        )
        .unwrap();
    }

    pub(super) fn render_impl(&self, output: &mut String, indent: &str) {
        let counter_parameter = if self.counter { ", counter: u8" } else { "" };
        let counter_argument = if self.counter { "counter" } else { "" };
        write!(
            output,
            r#"{indent}impl {} {{
{indent}    pub fn encode(&self{counter_parameter}) -> Message {{
{indent}        Message::from_encoded(Bus::{}, self.encode_frame({counter_argument}))
{indent}    }}

{indent}    pub fn encode_frame(&self{counter_parameter}) -> CanFrame {{
{indent}        unsafe extern "C" {{
"#,
            message_type_name(&self.bus, &self.message),
            pascal(&self.bus)
        )
        .unwrap();
        self.render_declaration(output, &format!("{indent}            "));
        write!(
            output,
            r#"{indent}        }}
{indent}        let mut frame = CanFrame::default();
{indent}        unsafe {{ {}({}); }}
{indent}        frame
{indent}    }}
{indent}}}

"#,
            self.symbol,
            self.call_arguments()
        )
        .unwrap();
    }

    fn call_arguments(&self) -> String {
        let mut arguments = match self.layout {
            AbiLayout::Empty => Vec::new(),
            AbiLayout::Struct => vec!["self".into()],
            AbiLayout::Scalars => self
                .fields
                .iter()
                .map(|(member, scalar)| {
                    if matches!(scalar, AbiScalar::EnumI32) {
                        format!("self.{member}.as_raw()")
                    } else {
                        format!("self.{member}")
                    }
                })
                .collect(),
        };
        if self.counter {
            arguments.push("counter".into());
        }
        arguments.push("&mut frame".into());
        arguments.join(", ")
    }
}

impl Codec {
    pub(super) fn render_decode_preamble(output: &mut String) {
        output.push_str(
            r#"/*
 * rust_decode_generated.rs
 * Generated Rust receive decoders and store accessors.
 */
use core::ffi::c_int;

use super::*;
use crate::yamcan::FrameDecodeError;

"#,
        );
    }

    pub(super) fn render_ffi_block_start(output: &mut String) {
        output.push_str("unsafe extern \"C\" {\n");
    }

    pub(super) fn render_ffi_block_end(output: &mut String) {
        output.push_str("}\n\n");
    }

    pub(super) fn render_from_store_impls(
        context: &Codegen,
        output: &mut String,
        bus: BusAbi,
        received: &FrameSubscription,
        name: &str,
    ) {
        let frame = context.frame(received.frame);
        for signal in received.signals(frame) {
            let getter = bus.store_getter(context, frame, signal);
            let store_index = getter
                .node_index()
                .map(|index| format!(", {index}u8"))
                .unwrap_or_default();
            let display_name = context.display_name(frame, &signal.name);
            write!(
                output,
                r#"impl {} {{
    pub fn from_store() -> Self {{
        let mut raw = Default::default();
        unsafe {{ {}(&mut raw{}); }}
        Self({})
    }}
}}
"#,
                signal_type(bus.name(context), name, &display_name),
                getter.symbol(),
                store_index,
                convert_received(signal, "raw".into())
            )
            .unwrap();
        }
    }

    pub(super) fn render_try_from_rx_frame_impl(
        context: &Codegen,
        output: &mut String,
        bus: BusAbi,
        received: &FrameSubscription,
        name: &str,
        decoder: &Decoder,
    ) {
        let frame = context.frame(received.frame);
        let struct_ident = message_type_name(bus.name(context), name);
        write!(output, r#"
impl TryFrom<&RxFrame> for {} {{
    type Error = FrameDecodeError;

    fn try_from(message: &RxFrame) -> Result<Self, Self::Error> {{
        if message.remote || message.error || message.bus != Bus::{} || message.arbitration_id != Self::ID {{
            return Err(FrameDecodeError::MessageType);
        }}
        if message.dlc < Self::LEN || message.dlc > 8 {{
            return Err(FrameDecodeError::Length);
        }}
"#, struct_ident, pascal(bus.name(context))).unwrap();
        if !decoder.fields.is_empty() {
            write!(
                output,
                r#"        let mut values = {}::default();
"#,
                decoder.values_type()
            )
            .unwrap();
        }
        write!(
            output,
            r#"        // The C codec reads at most eight bytes and writes only this frame's fields.
        if !unsafe {{ {}({}) }} {{
            return Err(FrameDecodeError::Checksum);
        }}
        Ok(Self {{
"#,
            decoder.symbol,
            decoder.call_arguments()
        )
        .unwrap();
        for (index, signal) in received.signals(frame).enumerate() {
            write!(
                output,
                r#"            {}: {},
"#,
                field_name(context, frame, signal),
                convert_received(signal, format!("values.field{index}"))
            )
            .unwrap();
        }
        output.push_str(
            r#"        })
    }
}
"#,
        );
    }

    pub(super) fn render_rx_dispatch(context: &Codegen, output: &mut String) {
        output.push_str(
            r#"
impl From<RxFrame> for RxMessage {
    fn from(frame: RxFrame) -> Self {
        match (frame.bus, frame.arbitration_id) {
"#,
        );
        for (bus, _, name) in received_frames(context) {
            let struct_ident = message_type_name(bus.name(context), &name);
            write!(
                output,
                r#"            (Bus::{}, {}::ID) =>
                match {}::try_from(&frame) {{
                    Ok(values) => Self::{}(values, frame),
                    Err(_) => Self::Unhandled(frame),
                }},
"#,
                pascal(bus.name(context)),
                struct_ident,
                struct_ident,
                struct_ident
            )
            .unwrap();
        }
        output.push_str(
            r#"            _ => Self::Unhandled(frame),
        }
    }
}
"#,
        );
    }

    pub(super) fn render_transmitted_signal_decoder(output: &mut String) {
        output.push_str(
            r#"
pub fn decode_transmitted_signal(
    bus: Bus,
    message_id: u32,
    data: [u8; 8],
    signal_name: &str,
) -> Option<f64> {
    crate::yamcan::decode_transmitted_signal(
        Network::tx_signal_descriptors(), bus, message_id, data, signal_name,
    )
}
"#,
        );
    }

    pub(super) fn render_encode_preamble(output: &mut String) {
        output.push_str(
            r#"/*
 * rust_encode_generated.rs
 * Generated Rust transmit encoders.
 */
use super::*;
use super::descriptors::{YAMCAN_MESSAGE_CODECS, YAMCAN_SIGNAL_CODECS};
use super::tx::*;
use crate::yamcan::{CanFrame, Message, MessageDescriptor};

"#,
        );
    }

    pub(super) fn render_transmitted_signal_encoder(output: &mut String) {
        output.push_str(
            r#"
pub fn encode_transmitted_signal(
    bus: Bus,
    message_name: &str,
    data: &mut [u8; 8],
    signal_name: &str,
    value: f64,
) -> Option<MessageDescriptor<Bus>> {
    crate::yamcan::encode_transmitted_signal(
        YAMCAN_SIGNAL_CODECS, YAMCAN_MESSAGE_CODECS, bus, message_name, data, signal_name, value,
    )
}
"#,
        );
    }
}

fn convert_received(signal: &Signal, raw: String) -> String {
    match signal.discrete_values.as_deref() {
        Some(name) => format!("{}::from_raw({raw})", pascal(name)),
        None => raw,
    }
}
