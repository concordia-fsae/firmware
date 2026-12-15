//! Resolve a YAML signal into its numeric representation and CRC input.

use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::Number;

use crate::network_model::{DiscreteValues, Frame, FrameId, Role, Signal, ValueType, Wire};

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Signedness {
    #[default]
    Unsigned,
    Signed,
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Endianness {
    Big,
    #[default]
    Little,
}

#[derive(Debug, Deserialize)]
struct Range {
    min: Number,
    max: Number,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct NativeRepresentation {
    bit_width: Option<u8>,
    range: Option<Range>,
    resolution: Option<f64>,
    #[serde(default)]
    endianness: Endianness,
    #[serde(default)]
    signedness: Signedness,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct SignalDefinition {
    description: Option<String>,
    unit: Option<String>,
    native_representation: Option<NativeRepresentation>,
    discrete_values: Option<String>,
    #[serde(default)]
    continuous: bool,
    #[serde(default)]
    validation_role: Role,
    pub(crate) template: Option<String>,
}

impl SignalDefinition {
    pub(crate) fn resolve(
        self,
        name: String,
        frame: FrameId,
        tables: &[DiscreteValues],
    ) -> Result<Signal> {
        let mut scale = Number::from(1);
        let mut offset = Number::from(0);
        let mut explicit_range = false;
        let (width, minimum, maximum, endianness, signed) =
            match (self.discrete_values.as_deref(), self.native_representation) {
                (Some(table), None) => {
                    let values = &tables
                        .iter()
                        .find(|entry| entry.name == table)
                        .with_context(|| format!("unknown discrete value table {table:?}"))?
                        .values;
                    let min = values.iter().map(|(_, v)| *v).min().context("empty enum")?;
                    let max = values.iter().map(|(_, v)| *v).max().context("empty enum")?;
                    ensure!(
                        min < max && max > 0,
                        "invalid discrete value range in {table}"
                    );
                    (
                        (64 - (max as u64).leading_zeros()) as u8,
                        Number::from(min),
                        Number::from(max),
                        Endianness::Little,
                        false,
                    )
                }
                (None, Some(rep)) => {
                    let signed = matches!(rep.signedness, Signedness::Signed);
                    let resolution = rep.resolution.filter(|r| *r != 0.0);
                    ensure!(
                        !self.continuous
                            || rep.range.is_some()
                            || (rep.bit_width.is_some() && resolution.is_some()),
                        "continuous signal {name} needs a range or bit width and resolution"
                    );
                    let (width, minimum, maximum) = if let Some(range) = rep.range {
                        explicit_range = true;
                        let min = range.min.as_f64().unwrap();
                        let max = range.max.as_f64().unwrap();
                        ensure!(min < max, "signal {name} has an invalid range");
                        if !signed {
                            offset = range.min.clone();
                        }
                        let span = if signed {
                            2.0 * max.max(min)
                        } else {
                            max - min
                        };
                        let width = if let Some(width) = rep.bit_width {
                            if let Some(resolution) = resolution {
                                if !signed && resolution > 0.0 {
                                    let slots = (2f64.powi(i32::from(width)) - 1.0) * resolution;
                                    let tolerance =
                                        f64::EPSILON * span.abs().max(min.abs()).max(max.abs());
                                    ensure!(
                                        span - slots <= tolerance,
                                        "{name} range does not fit its width and resolution"
                                    );
                                }
                                scale = number(resolution)?;
                            } else {
                                scale = number(span / 2f64.powi(i32::from(width)))?;
                            }
                            width
                        } else {
                            ensure!(
                                resolution.is_none(),
                                "signal {name} with a resolution needs a bit width"
                            );
                            span.log2().ceil() as u8
                        };
                        (width, range.min, range.max)
                    } else {
                        let width = rep
                            .bit_width
                            .with_context(|| format!("signal {name} needs a bit width or range"))?;
                        let resolution = resolution.unwrap_or(1.0);
                        let (min, max) = if signed {
                            let half = 2f64.powi(i32::from(width) - 1) * resolution;
                            (number(-half)?, number(half)?)
                        } else {
                            (
                                Number::from(0),
                                number(2f64.powi(i32::from(width)) * resolution)?,
                            )
                        };
                        (width, min, max)
                    };
                    (width, minimum, maximum, rep.endianness, signed)
                }
                _ => bail!("signal {name} must define exactly one wire representation"),
            };
        ensure!(
            (1..=64).contains(&width),
            "signal {name} has invalid width {width}"
        );
        ensure!(
            self.validation_role != Role::Counter || width <= 8,
            "counter {name} exceeds 8 bits"
        );
        let min = as_int(&minimum, f64::floor);
        let max = as_int(&maximum, f64::ceil);
        let value_signed = signed || (!self.continuous && explicit_range && min < 0);
        let physical_width = if !self.continuous && explicit_range {
            if value_signed {
                (2..128)
                    .find(|&bits| min >= -(1i128 << (bits - 1)) && max < (1i128 << (bits - 1)))
                    .unwrap_or(128)
            } else {
                (128 - max.max(0).leading_zeros()).max(1) as u8
            }
        } else {
            0
        };
        let value_type = value_type(width.max(physical_width), value_signed, self.continuous);
        let clamp = explicit_range
            && value_type != ValueType::Boolean
            && self.discrete_values.is_none()
            && (self.continuous
                || signed
                || minimum.as_f64() != Some(0.0)
                || scale.as_f64() != Some(1.0)
                || as_int(&maximum, f64::floor) < (1i128 << width) - 1);
        let unit = self.unit.unwrap_or_default();
        ensure!(
            unit_names(&unit).is_some(),
            "unknown CAN signal unit {unit:?}"
        );
        Ok(Signal {
            name,
            description: self.description,
            definition_frame: frame,
            unit,
            value_type,
            discrete_values: self.discrete_values,
            role: self.validation_role,
            clamp,
            receivers: Vec::new(),
            wire: Wire {
                start_bit: 0,
                bit_width: width,
                endianness: match endianness {
                    Endianness::Big => 0,
                    Endianness::Little => 1,
                },
                signedness: if signed { '-' } else { '+' },
                scale,
                offset,
                minimum,
                maximum,
            },
        })
    }
}

pub(crate) fn unit_names(value: &str) -> Option<&str> {
    Some(match value {
        "" => "none",
        "V" => "volts",
        "A" => "amps",
        "Ah" => "amp_hours",
        "RPM" => "rpm",
        "%" => "pct",
        "PSI" => "psi",
        "m/s2" => "mps2",
        "m/s" => "mps",
        "B" => "bytes",
        "deg/s" => "dps",
        "m" | "cm" | "min" | "s" | "ms" | "degC" | "mm" | "Nm" | "N" | "deg" | "Hz" | "Wb"
        | "Whr" | "kW" | "km" | "kOhm" => value,
        _ => return None,
    })
}

fn number(value: f64) -> Result<Number> {
    Number::from_f64(value).context("wire number is outside the finite range")
}

fn as_int(value: &Number, round: fn(f64) -> f64) -> i128 {
    value
        .as_i64()
        .map(i128::from)
        .or_else(|| value.as_u64().map(i128::from))
        .unwrap_or_else(|| round(value.as_f64().unwrap()) as i128)
}

fn value_type(width: u8, signed: bool, continuous: bool) -> ValueType {
    if continuous {
        return if width <= 32 {
            ValueType::F32
        } else {
            ValueType::F64
        };
    }
    match (width, signed) {
        (1, false) => ValueType::Boolean,
        (0..=8, false) => ValueType::U8,
        (0..=8, true) => ValueType::I8,
        (9..=16, false) => ValueType::U16,
        (9..=16, true) => ValueType::I16,
        (17..=32, false) => ValueType::U32,
        (17..=32, true) => ValueType::I32,
        (_, false) => ValueType::U64,
        (_, true) => ValueType::I64,
    }
}

const CRC: crc::Crc<u32> = crc::Crc::<u32>::new(&crc::CRC_32_ISO_HDLC);

pub(crate) fn number_string(value: &Number) -> String {
    if !value.is_f64() {
        return value.to_string();
    }
    let text = format!("{:?}", value.as_f64().unwrap());
    if let Some((base, exponent)) = text.split_once('e') {
        let exponent: i32 = exponent.parse().unwrap();
        format!("{base}e{exponent:+03}")
    } else {
        text
    }
}

fn signal_crc(signal: &Signal) -> u32 {
    let mut digest = CRC.digest();
    digest.update(signal.name.as_bytes());
    digest.update(&u32::from(signal.wire.start_bit).to_le_bytes());
    digest.update(&u32::from(signal.wire.bit_width).to_le_bytes());
    let sign = signal.wire.signedness as u8;
    digest.update(&[sign, sign]);
    digest.update(&u32::from(signal.wire.endianness).to_le_bytes());
    digest.update(signal.unit.as_bytes());
    digest.update(number_string(&signal.wire.scale).as_bytes());
    digest.update(number_string(&signal.wire.offset).as_bytes());
    digest.finalize()
}

pub(crate) fn frame_crc(frame: &Frame) -> u32 {
    let mut digest = CRC.digest();
    digest.update(&frame.arbitration_id.to_le_bytes());
    for role in [Role::Counter, Role::Checksum] {
        if let Some(signal) = frame.signals.iter().find(|signal| signal.role == role) {
            digest.update(&signal_crc(signal).to_le_bytes());
        }
    }
    let mut signals: Vec<_> = frame.signals.iter().collect();
    signals.sort_by_key(|signal| signal.wire.start_bit);
    for signal in signals {
        digest.update(&signal_crc(signal).to_le_bytes());
    }
    digest.finalize()
}
