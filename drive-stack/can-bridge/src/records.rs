use std::collections::BTreeMap;
use std::fmt::{self, Display, Write};

use serde::Serialize;

use yamcan_generated::{Bus, NetworkBus, RxMessage, SignalMeasurement};

/// An owned received message and the measurements selected for logging.
pub struct LogRecord {
    iface: String,
    bus: Bus,
    message: RxMessage,
    members: Vec<SignalMeasurement>,
}

impl LogRecord {
    pub fn new(iface: String, message: RxMessage, members: Vec<SignalMeasurement>) -> Self {
        Self {
            iface,
            bus: message.bus(),
            message,
            members,
        }
    }
}

/// Human-readable terminal output for one logged frame.
pub struct TerminalRecord<'a>(&'a LogRecord);

impl<'a> From<&'a LogRecord> for TerminalRecord<'a> {
    fn from(record: &'a LogRecord) -> Self {
        Self(record)
    }
}

impl Display for TerminalRecord<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = &self.0.message;
        write!(f, "[")?;
        match message.timestamp() {
            Some((s, ns)) => write!(f, "{}.{}", s, ns / 1_000)?,
            None => write!(f, "-")?,
        }
        write!(f, "] {}:{} ID=", self.0.iface, self.0.bus.as_str())?;
        if message.is_error() {
            write!(f, "{:08X}", message.raw_id())?;
        } else if message.is_extended() {
            write!(f, "{:08X}", message.arbitration_id())?;
        } else {
            write!(f, "{:03X}", message.arbitration_id())?;
        }
        if message.is_extended() {
            write!(f, " EXT")?;
        }
        if message.is_remote() {
            write!(f, " RTR")?;
        }
        if message.is_error() {
            write!(f, " ERR")?;
        }
        write!(f, " DLC={}", message.dlc())?;
        if message.is_remote() {
            return Ok(());
        }
        write!(f, " DATA=")?;
        for (i, byte) in message.payload().iter().enumerate() {
            if i > 0 {
                write!(f, " ")?;
            }
            write!(f, "{byte:02X}")?;
        }
        if let Some(name) = message.name() {
            write!(f, "\n{name}")?;
            if !self.0.members.is_empty() {
                writeln!(f, ":")?;
            }
            for measurement in &self.0.members {
                write!(f, "  {}={measurement}", measurement.signal().name())?;
                if let Some(label) = measurement.label() {
                    write!(f, " ({label})")?;
                }
                if let Some(unit) = measurement.signal().unit().filter(|s| !s.is_empty()) {
                    write!(f, " {unit}")?;
                }
                writeln!(f)?;
            }
        }
        Ok(())
    }
}

/// JSON-lines schema for terminal and journal consumers.
#[derive(Serialize)]
pub struct JsonRecord<'a> {
    bus: JsonBus<'a>,
    data: Vec<String>,
    dlc: u8,
    id: JsonId,
    meas: BTreeMap<&'static str, JsonMeasurement>,
    msg: Option<&'static str>,
    time: Option<f64>,
}

#[derive(Serialize)]
struct JsonBus<'a> {
    iface: &'a str,
    name: &'static str,
}

#[derive(Serialize)]
struct JsonId {
    err: bool,
    ext: bool,
    raw: u32,
    rtr: bool,
    val: u32,
}

#[derive(Serialize)]
#[serde(untagged)]
enum JsonMeasurement {
    Number(Option<serde_json::Number>),
    WithMetadata {
        #[serde(skip_serializing_if = "Option::is_none")]
        label: Option<&'static str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        unit: Option<&'static str>,
        value: Option<serde_json::Number>,
    },
}

impl From<SignalMeasurement> for JsonMeasurement {
    fn from(sample: SignalMeasurement) -> Self {
        let value = match sample {
            SignalMeasurement::I64(_, v) => Some(v.into()),
            SignalMeasurement::U64(_, v) => Some(v.into()),
            _ => serde_json::Number::from_f64(sample.as_f64()),
        };
        let label = sample.label();
        let unit = sample.signal().unit().filter(|s| !s.is_empty());
        if label.is_none() && unit.is_none() {
            Self::Number(value)
        } else {
            Self::WithMetadata { label, unit, value }
        }
    }
}

impl<'a> From<&'a LogRecord> for JsonRecord<'a> {
    fn from(record: &'a LogRecord) -> Self {
        let m = &record.message;
        Self {
            bus: JsonBus {
                iface: &record.iface,
                name: record.bus.as_str(),
            },
            data: m
                .payload()
                .iter()
                .map(|byte| format!("{byte:02X}"))
                .collect(),
            dlc: m.dlc(),
            id: JsonId {
                err: m.is_error(),
                ext: m.is_extended(),
                raw: m.raw_id(),
                rtr: m.is_remote(),
                val: m.arbitration_id(),
            },
            meas: record
                .members
                .iter()
                .map(|s| (s.signal().name(), (*s).into()))
                .collect(),
            msg: m.name(),
            time: m.timestamp().map(|(s, ns)| s as f64 + f64::from(ns) / 1e9),
        }
    }
}

/// The line-protocol representation used for Influx writes, rolling files, and recovery files.
/// The sink supplies the newline that separates records.
pub struct LineProtocolRecord(String);

impl LineProtocolRecord {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&LogRecord> for LineProtocolRecord {
    fn from(record: &LogRecord) -> Self {
        let message = &record.message;
        let is_eff = message.is_extended();
        let is_rtr = message.is_remote();
        let is_err = message.is_error();
        let measurement = message.name().unwrap_or("can_msg");
        let mut out = String::with_capacity(192);

        append_line_key(&mut out, measurement);
        out.push_str(",iface=");
        append_line_key(&mut out, &record.iface);
        out.push_str(",bus_name=");
        append_line_key(&mut out, record.bus.as_str());
        out.push_str(",can_id=");
        let _ = write!(out, "{}", message.arbitration_id());
        out.push_str(",id_err=");
        out.push(if is_err { '1' } else { '0' });
        out.push_str(",id_ext=");
        out.push(if is_eff { '1' } else { '0' });
        out.push_str(",id_rtr=");
        out.push(if is_rtr { '1' } else { '0' });

        out.push(' ');
        out.push_str("dlc=");
        let _ = write!(out, "{}", message.dlc());

        if message.name().is_some() {
            for measurement in &record.members {
                if !measurement.as_f64().is_finite() {
                    continue;
                }
                out.push(',');
                append_line_key(&mut out, measurement.signal().name());
                out.push('=');
                let _ = write!(out, "{}", measurement);
            }
        } else {
            let _ = write!(out, ",raw_id={}i,data=\"", message.raw_id());
            for byte in message.payload() {
                let _ = write!(out, "{byte:02X}");
            }
            out.push('"');
        }

        let (sec, nsec) = message.timestamp().unwrap_or_default();
        let timestamp = sec
            .saturating_mul(1_000_000_000)
            .saturating_add(nsec as u64);
        let _ = write!(out, " {timestamp}");
        Self(out)
    }
}

fn append_line_key(out: &mut String, value: &str) {
    for ch in value.chars() {
        match ch {
            ' ' | ',' | '=' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
}
