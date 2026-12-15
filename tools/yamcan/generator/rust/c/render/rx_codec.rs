//! Render stateless RX codecs, receive types, and the C codec ABI adapters.

use std::fmt::{self, Write as _};

use crate::c::codegen::{
    CChecksum, CDecodeBus, CDecodeContext, CDecodeFrame, CDecodeMacro, CDecodeSupport,
    CDecodedField, CDecoderSymbol, CValueType,
};
use crate::c::render::types::c_literal;
use crate::c::render::{CodecAbi, MessageUnpack, RxTypes};
use crate::network_model::ValueType;

const _READ_LE: &str = r#"// Copy the requested bytes into the low end of a native word.
static inline __attribute__((always_inline)) uint32_t YAMCAN_loadLE32(const uint8_t *payload, unsigned bytes)
{
    uint32_t value = 0;
    __builtin_memcpy(&value, payload, bytes);
#if __BYTE_ORDER__ == __ORDER_BIG_ENDIAN__
    value = __builtin_bswap32(value);
#endif
    return value;
}

static inline __attribute__((always_inline)) uint64_t YAMCAN_loadLE64(const uint8_t *payload, unsigned bytes)
{
    uint64_t value = 0;
    __builtin_memcpy(&value, payload, bytes);
#if __BYTE_ORDER__ == __ORDER_BIG_ENDIAN__
    value = __builtin_bswap64(value);
#endif
    return value;
}

// Read a 1..64 bit field starting at an absolute bit position in the supplied
// payload. The caller supplies every byte spanned by the field.
static inline __attribute__((always_inline)) uint64_t YAMCAN_read_ule(const uint8_t *payload, unsigned bit, unsigned width)
{
    const uint8_t *p = payload + bit / 8U;
    const unsigned shift = bit % 8U;
    const unsigned bytes = (width + 7U) / 8U;
    if (width <= 32U)
    {
        uint32_t bits = bytes == 1U ? p[0] : YAMCAN_loadLE32(p, bytes);
        bits >>= shift;
        if (shift + width > bytes * 8U)
        {
            bits |= (uint32_t)p[bytes] << (bytes * 8U - shift);
        }
        return bits & (UINT32_MAX >> (32U - width));
    }

    uint64_t bits = YAMCAN_loadLE64(p, bytes) >> shift;
    if (shift + width > bytes * 8U)
    {
        bits |= (uint64_t)p[bytes] << (bytes * 8U - shift);
    }
    return bits & (UINT64_MAX >> (64U - width));
}

"#;
const _READ_BE: &str = r#"// Full-width, byte-aligned big-endian wire fields. The pointer may be unaligned.
static inline __attribute__((always_inline)) uint16_t YAMCAN_loadBE16(const uint8_t *payload)
{
    uint16_t value;
    __builtin_memcpy(&value, payload, sizeof(value));
#if __BYTE_ORDER__ == __ORDER_LITTLE_ENDIAN__
    value = __builtin_bswap16(value);
#endif
    return value;
}

static inline __attribute__((always_inline)) uint32_t YAMCAN_loadBE32(const uint8_t *payload)
{
    uint32_t value;
    __builtin_memcpy(&value, payload, sizeof(value));
#if __BYTE_ORDER__ == __ORDER_LITTLE_ENDIAN__
    value = __builtin_bswap32(value);
#endif
    return value;
}

static inline __attribute__((always_inline)) uint64_t YAMCAN_loadBE64(const uint8_t *payload)
{
    uint64_t value;
    __builtin_memcpy(&value, payload, sizeof(value));
#if __BYTE_ORDER__ == __ORDER_LITTLE_ENDIAN__
    value = __builtin_bswap64(value);
#endif
    return value;
}

static inline uint64_t YAMCAN_bigEndianField(uint64_t bits, unsigned width)
{
    unsigned partial = width % 8U;
    if (partial != 0U)
    {
        uint64_t tail = (UINT64_C(1) << partial) - 1U;
        bits = ((bits & ~tail) << (8U - partial)) | (bits & tail);
    }
    uint64_t result = 0;
    for (unsigned i = 0; i < width; i += 8U)
    {
        result = (result << 8U) | (bits & 0xffU);
        bits >>= 8U;
    }
    return result;
}

static inline __attribute__((always_inline)) uint64_t YAMCAN_read_ube(const uint8_t *payload, unsigned bit, unsigned width)
{
    const uint8_t *p = payload + bit / 8U;
    if (bit % 8U == 0U)
    {
        switch (width)
        {
            case 16U: return YAMCAN_loadBE16(p);
            case 32U: return YAMCAN_loadBE32(p);
            case 64U: return YAMCAN_loadBE64(p);
        }
    }
    const uint64_t bits = YAMCAN_read_ule(payload, bit, width);
    switch (width)
    {
        case 16U: return __builtin_bswap16((uint16_t)bits);
        case 32U: return __builtin_bswap32((uint32_t)bits);
        case 64U: return __builtin_bswap64(bits);
        default: return width <= 8U ? bits : YAMCAN_bigEndianField(bits, width);
    }
}

"#;
const _SIGN_EXTEND: &str = r#"// GCC and Clang use arithmetic right shift for signed values.
static inline __attribute__((always_inline)) int64_t YAMCAN_signExtend(uint64_t bits, unsigned width)
{
    if (width <= 32U)
    {
        const unsigned shift = 32U - width;
        return (int32_t)((uint32_t)bits << shift) >> shift;
    }
    const unsigned shift = 64U - width;
    return (int64_t)(bits << shift) >> shift;
}

"#;

impl CDecodeMacro {
    fn expressions(&self) -> (String, String) {
        let wire = &self.wire;
        let c_type = &self.c_type;
        let signed = wire.is_signed();
        let endian = if wire.endianness == 0 { "be" } else { "le" };
        let width = wire.bit_width;
        let mut raw = format!("YAMCAN_read_u{endian}((payload), (bit), {width}U)");
        if signed {
            raw = format!("YAMCAN_signExtend({raw}, {width}U)");
        }
        let bits = [8, 16, 32, 64]
            .into_iter()
            .find(|&bits| width <= bits)
            .unwrap();
        let wire_type = format!("{}{bits}_t", if signed { "int" } else { "uint" });
        let raw = format!("(({wire_type}){raw})");
        let mut value = if self.checksum {
            format!("({wire_type})(raw)")
        } else {
            raw.clone()
        };
        if matches!(c_type, CValueType::Scalar(ValueType::F32 | ValueType::F64)) {
            value = format!("({c_type})({value})");
        }
        let boolean = self.value_type == ValueType::Boolean;
        let floating = self.value_type.is_float();
        let scale = if boolean {
            "1".into()
        } else {
            c_literal(&wire.scale, floating)
        };
        let bias = if boolean {
            "0".into()
        } else {
            c_literal(&wire.offset, floating)
        };
        if scale != "1" {
            value = format!("{value} * ({scale})");
        }
        if bias != "0" {
            value = format!("{value} + ({bias})");
        }
        (raw, format!("(({c_type})({value}))"))
    }
}

impl fmt::Display for CDecoderSymbol {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(formatter, "CANRX_{}_decode_", self.bus)?;
        if let Some(message) = &self.message {
            write!(formatter, "{message}_")?;
        }
        formatter.write_str(&self.signal)
    }
}

impl CChecksum {
    pub(super) fn expression(&self, payload: &str) -> String {
        let checksum = &self.descriptor;
        let mut terms = vec![format!("CAN_{}_{}_CRC", self.bus, self.frame)];
        for byte in 0..checksum.payload_length {
            let keep = (checksum.payload_mask >> (8 * byte)) & 0xff;
            if keep != 0 {
                let value = format!("{payload}[{byte}U]");
                terms.push(if keep == 0xff {
                    value
                } else {
                    format!("({value} & {keep:#04x}U)")
                });
            }
        }
        format!("(({}) & {}U)", terms.join(" + "), checksum.field.raw_mask())
    }
}

impl CDecodedField {
    fn raw_expression(&self, payload: &str) -> String {
        format!("{}_raw({payload}, {}U)", self.decoder, self.start_bit)
    }

    fn value_expression(&self, payload: &str) -> String {
        if self.checksum {
            format!("{}_fromRaw({})", self.decoder, self.raw_expression(payload))
        } else {
            format!("{}({payload}, {}U)", self.decoder, self.start_bit)
        }
    }
}

impl CDecodeSupport {
    pub(super) fn render_decoder_macros(&self, output: &mut String) {
        let decoders = self;
        for definition in decoders.macros.iter() {
            let name = &definition.name;
            let (raw, value) = definition.expressions();
            if definition.checksum {
                write!(
                    output,
                    r#"#define {}_raw(payload, bit) {}
#define {}_fromRaw(raw) {}
"#,
                    name, raw, name, value
                )
                .unwrap();
            } else {
                write!(
                    output,
                    r#"#define {}(payload, bit) {}
"#,
                    name, value
                )
                .unwrap();
            }
        }
        output.push_str(
            r#"
"#,
        );
    }

    pub(super) fn render_bit_reader_functions(&self, output: &mut String) {
        let decoders = self;
        let helpers = [
            (decoders.read_le, decoders.read_le_lazy, _READ_LE),
            (decoders.read_be, decoders.read_be_lazy, _READ_BE),
            (
                decoders.sign_extend,
                decoders.sign_extend_lazy,
                _SIGN_EXTEND,
            ),
        ];
        for (needed, lazy_only, source) in helpers.iter() {
            if *needed {
                if *lazy_only {
                    output.push_str(
                        r#"#if YAMCAN_RX_DECODE_MODE == YAMCAN_RX_DECODE_LAZY
"#,
                    );
                }
                output.push_str(source);
                if *lazy_only {
                    output.push_str(
                        r#"#endif
"#,
                    );
                }
            }
        }
    }
}

impl CDecodeFrame {
    fn kind(&self, bus: &CDecodeBus) -> String {
        format!("{}_FRAME_{}", bus.prefix(), self.name)
    }

    fn id_macro(&self, bus: &CDecodeBus) -> String {
        format!("CAN_{}_{}_ID", bus.upper, self.name)
    }

    fn unpack_name(&self, bus: &CDecodeBus) -> String {
        format!(
            "{}_unpack_{}",
            bus.prefix(),
            self.values_name.as_deref().unwrap_or("None")
        )
    }

    fn value_type(&self, bus: &CDecodeBus) -> Option<String> {
        self.values_name
            .as_deref()
            .map(|name| bus.values_type(name))
    }

    fn values_arg(&self, bus: &CDecodeBus) -> String {
        self.value_type(bus)
            .map(|ty| format!(", {ty} *values"))
            .unwrap_or_default()
    }

    pub(super) fn render_unpack_declaration(&self, output: &mut String, bus: &CDecodeBus) {
        if self.unpacker {
            write!(
                output,
                r#"void {}(const uint8_t payload[{}U], {} *values);
"#,
                self.unpack_name(bus),
                self.length,
                self.value_type(bus).as_deref().unwrap_or("None")
            )
            .unwrap();
        }
    }

    pub(super) fn render_decode_declaration(&self, output: &mut String, bus: &CDecodeBus) {
        write!(
            output,
            r#"bool {}(const uint8_t *payload, uint8_t len{});
"#,
            self.decode,
            self.values_arg(bus)
        )
        .unwrap();
    }

    pub(super) fn render_unpack_function(&self, output: &mut String, bus: &CDecodeBus) {
        if self.unpacker {
            write!(
                output,
                r#"void {}(const uint8_t payload[{}U], {} *values)
{{
"#,
                self.unpack_name(bus),
                self.length,
                self.value_type(bus).as_deref().unwrap_or("None")
            )
            .unwrap();
            for field in &self.assignments {
                write!(
                    output,
                    r#"    values->{} = {};
"#,
                    field.member,
                    field.value_expression("payload")
                )
                .unwrap();
            }
            output.push_str(
                r#"}

"#,
            );
        }
    }

    pub(super) fn render_decode_function(&self, output: &mut String, bus: &CDecodeBus) {
        write!(
            output,
            r#"bool {}(const uint8_t *payload, uint8_t len{})
{{
    if (len < {}U || len > 8U)
    {{
        return false;
    }}
"#,
            self.decode,
            self.values_arg(bus),
            self.length
        )
        .unwrap();
        if let Some(checksum) = &self.checksum {
            let received = format!("{}_raw(payload, {}U)", checksum.decoder, checksum.start_bit);
            let expected = checksum.expected.expression("payload");
            write!(
                output,
                r#"    const uint64_t checksum = {};
    if (checksum != {})
    {{
        return false;
    }}
"#,
                received, expected
            )
            .unwrap();
        }
        if self.values_name.is_none() && self.checksum.is_none() {
            output.push_str(
                r#"    (void)payload;
"#,
            );
        }
        if self.values_name.is_some() {
            write!(
                output,
                r#"    {}(payload, values);
"#,
                self.unpack_name(bus)
            )
            .unwrap();
        }
        output.push_str(
            r#"    return true;
}

"#,
        );
    }

    pub(super) fn render_adapter(&self, output: &mut String, bus: &CDecodeBus) {
        if let Some(shim) = &self.shim {
            let parameters = self
                .assignments
                .iter()
                .map(|field| format!("{} *{}", field.scalar.c_type(), field.member))
                .collect::<Vec<_>>()
                .join(", ");
            write!(
                output,
                r#"bool {}(const uint8_t *payload, uint8_t len,
        {})
{{
    {} values;
    if (!{}(payload, len, &values))
    {{
        return false;
    }}
"#,
                shim,
                parameters,
                self.value_type(bus).as_deref().unwrap_or("None"),
                self.decode
            )
            .unwrap();
            for field in &self.assignments {
                write!(
                    output,
                    r#"    *{} = values.{};
"#,
                    field.member, field.member
                )
                .unwrap();
            }
            output.push_str(
                r#"    return true;
}

"#,
            );
        }
    }
}

impl CDecodeBus {
    fn prefix(&self) -> String {
        format!("CANRX_{}", self.upper)
    }

    fn values_type(&self, name: &str) -> String {
        format!("{}_{name}_values_S", self.prefix())
    }

    pub(super) fn render_id_lists(&self, output: &mut String) {
        write!(
            output,
            r#"
static const uint16_t {}_standardIds[] = {{
"#,
            self.prefix()
        )
        .unwrap();
        for message in self.messages.iter().filter(|message| !message.extended) {
            write!(
                output,
                r#"    {},
"#,
                message.id_macro(self)
            )
            .unwrap();
        }
        write!(
            output,
            r#"}};
static const uint32_t {}_extendedIds[] = {{
"#,
            self.prefix()
        )
        .unwrap();
        for message in self.messages.iter().filter(|message| message.extended) {
            write!(
                output,
                r#"    {},
"#,
                message.id_macro(self)
            )
            .unwrap();
        }
        output.push_str(
            r#"};
"#,
        );
    }

    pub(super) fn render_message_kind_enum(&self, output: &mut String) {
        write!(
            output,
            r#"typedef enum
{{
    {}_UNKNOWN = -1,
"#,
            self.prefix()
        )
        .unwrap();
        for message in self.messages.iter() {
            write!(
                output,
                r#"    {} = {},
"#,
                message.kind(self),
                message.id_macro(self)
            )
            .unwrap();
        }
        write!(
            output,
            r#"}} {}_kind_E;

"#,
            self.prefix()
        )
        .unwrap();
    }

    pub(super) fn render_identify_declaration(&self, output: &mut String) {
        writeln!(
            output,
            "{}_kind_E {}_identify(uint32_t id);\n",
            self.prefix(),
            self.prefix()
        )
        .unwrap();
    }

    pub(super) fn render_unpack_and_decode_declarations_heading(&self, output: &mut String) {
        output.push_str(
            r#"// unpack requires a complete payload. decodeFrame also checks DLC and checksum.

"#,
        );
    }

    pub(super) fn render_identify(&self, output: &mut String) {
        write!(
            output,
            r#"{}_kind_E {}_identify(uint32_t id)
{{
    switch (id)
    {{
"#,
            self.prefix(),
            self.prefix()
        )
        .unwrap();
        for message in self.messages.iter() {
            write!(
                output,
                r#"        case {}:
"#,
                message.kind(self)
            )
            .unwrap();
        }
        if !self.messages.is_empty() {
            write!(
                output,
                r#"            return ({}_kind_E)id;
"#,
                self.prefix()
            )
            .unwrap();
        }
        write!(
            output,
            r#"        default:
            return {}_UNKNOWN;
    }}
}}

"#,
            self.prefix()
        )
        .unwrap();
    }
}

impl MessageUnpack {
    pub(super) fn render_source_preamble(output: &mut String) {
        output.push_str(
            r#"/*
 * MessageUnpack_generated.c
 * Stateless frame identification and payload decoding.
 */

#include "MessageUnpack_generated.h"

"#,
        );
    }
    pub(super) fn render_header_preamble(output: &mut String) {
        output.push_str(
            r#"/*
 * MessageUnpack_generated.h
 * Stateless frame identification and payload decoding.
 */

#pragma once

#include "RxTypes_generated.h"

"#,
        );
    }

    pub(super) fn render_id_lists(decode_context: &CDecodeContext, output: &mut String) {
        output.push_str(
            r#"/******************************************************************************
 *                        R E C E I V E  I D  L I S T S
 ******************************************************************************/
"#,
        );
        let rx_codec_buses = &decode_context.rx_codec_buses;
        for bus in rx_codec_buses {
            bus.render_id_lists(output);
        }
    }
}

impl RxTypes {
    pub(super) fn render_header(output: &mut String) {
        output.push_str(
            r#"/*
 * RxTypes_generated.h
 * Decoded frame values and accepted message snapshots for this receiver.
 */

#pragma once

#include "YamcanNetwork.h"

"#,
        );
    }

    pub(super) fn render_value_types(decode_context: &CDecodeContext, output: &mut String) {
        let rx_codec_buses = &decode_context.rx_codec_buses;
        for bus in rx_codec_buses.iter() {
            for (name, members) in bus.layouts.iter() {
                output.push_str(
                    r#"typedef struct
{
"#,
                );
                for (c_type, member) in members.iter() {
                    write!(
                        output,
                        r#"    {} {};
"#,
                        c_type, member
                    )
                    .unwrap();
                }
                write!(
                    output,
                    r#"}} {};

"#,
                    bus.values_type(name)
                )
                .unwrap();
            }
        }
    }
}

impl CodecAbi {
    pub(super) fn render_header(output: &mut String) {
        output.push_str(
            r#"/* Scalar adapters for codec layouts that vary by compiler, such as C enums. */
#include "MessagePack_generated.h"
#include "MessageUnpack_generated.h"

"#,
        );
    }
}
