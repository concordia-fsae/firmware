use std::collections::BTreeSet;
use std::convert::Infallible;
use std::sync::Arc;

use log::{info, warn};
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;
use warp::Reply;
use warp::sse::Event;

use yamcan_dashboard::{Network, NetworkBus, RxMessage};

use crate::models::{ActiveFault, LiveSignal, NormalizedUpdate};
use crate::state::AppState;

pub const SUPPORTED_CONTROLLERS: &[&str] = &[
    "bmsb", "bmsw0", "bmsw1", "bmsw2", "bmsw3", "bmsw4", "bmsw5", "bmsw6", "bmsw7", "sws",
    "vcfront", "vcrear", "vcpdu", "pm100dx",
];

pub const SIGNAL_BROADCAST_QUEUE_CAPACITY: usize = 8;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SignalPlotKind {
    Numeric,
    Boolean,
    Enum,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SignalManifestEntry {
    pub id: String,
    pub bus: String,
    pub message_name: String,
    pub message_id: u32,
    pub signal_name: String,
    pub unit: Option<String>,
    pub kind: SignalPlotKind,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SignalManifestResponse {
    pub signals: Vec<SignalManifestEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SignalSample {
    pub signal_id: String,
    pub signal_name: String,
    pub value: f64,
    pub label: Option<String>,
    pub unit: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SignalSampleEvent {
    pub timestamp_ms: u64,
    pub bus: String,
    pub message_name: String,
    pub message_id: u32,
    pub samples: Vec<SignalSample>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SignalSampleBatch {
    pub events: Vec<SignalSampleEvent>,
}

#[derive(Serialize)]
struct SignalSampleBatchRef<'a> {
    events: Vec<SignalSampleEventRef<'a>>,
}

#[derive(Serialize)]
struct SignalSampleEventRef<'a> {
    timestamp_ms: u64,
    bus: &'a str,
    message_name: &'a str,
    message_id: u32,
    samples: Vec<&'a SignalSample>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct SignalEventQuery {
    #[serde(default)]
    pub signals: String,
}

pub async fn handle_signal_manifest(state: AppState) -> Result<warp::reply::Response, Infallible> {
    Ok(warp::reply::with_status(
        warp::reply::with_header(
            state.signal_manifest_json.to_string(),
            "content-type",
            "application/json",
        ),
        warp::http::StatusCode::OK,
    )
    .into_response())
}

pub fn signal_events_reply(state: AppState, selected_ids: BTreeSet<String>) -> impl Reply {
    info!(
        "signal SSE client connected with {} requested signal(s); shared stream subscribers will become {}",
        selected_ids.len(),
        state.signal_events.receiver_count() + 1
    );
    let selected_ids = Arc::new(selected_ids);
    let stream = futures::stream::unfold(
        (state.signal_events.subscribe(), selected_ids),
        |(mut rx, selected_ids)| async move {
            loop {
                let payload = match rx.recv().await {
                    Ok(batch) => serialize_signal_sample_events(batch.as_ref(), &selected_ids),
                    Err(broadcast::error::RecvError::Lagged(skipped)) => {
                        warn!("signal SSE client lagged behind by {skipped} batch(es)");
                        continue;
                    }
                    Err(broadcast::error::RecvError::Closed) => {
                        return None;
                    }
                };

                let Some(payload) = payload else {
                    continue;
                };
                return Some((
                    Ok::<Event, Infallible>(Event::default().event("signal-sample").data(payload)),
                    (rx, selected_ids),
                ));
            }
        },
    );

    warp::sse::reply(warp::sse::keep_alive().stream(stream))
}

fn serialize_signal_sample_events(
    batch: &SignalSampleBatch,
    selected_ids: &BTreeSet<String>,
) -> Option<String> {
    let events = batch
        .events
        .iter()
        .filter_map(|event| {
            let samples = event
                .samples
                .iter()
                .filter(|sample| {
                    selected_ids.is_empty() || selected_ids.contains(&sample.signal_id)
                })
                .collect::<Vec<_>>();
            if samples.is_empty() {
                return None;
            }
            Some(SignalSampleEventRef {
                timestamp_ms: event.timestamp_ms,
                bus: &event.bus,
                message_name: &event.message_name,
                message_id: event.message_id,
                samples,
            })
        })
        .collect::<Vec<_>>();

    if events.is_empty() {
        return None;
    }
    Some(
        serde_json::to_string(&SignalSampleBatchRef { events })
            .unwrap_or_else(|_| "{\"events\":[]}".to_string()),
    )
}

pub fn controller_update_from_message(
    message: &RxMessage,
    seen_at_ms: u64,
    measurements: Option<&[yamcan_dashboard::SignalMeasurement]>,
) -> Option<NormalizedUpdate> {
    let sender = message.sender()?;
    let controller = SUPPORTED_CONTROLLERS
        .iter()
        .copied()
        .find(|name| name.eq_ignore_ascii_case(sender))?;
    let source_message = message.name()?;
    let active_faults = message.active_faults().map(|members| {
        let mut faults: Vec<_> = members
            .into_iter()
            .map(|fault| ActiveFault {
                signal_name: fault.signal().name().to_owned(),
                label: fault.label().map(str::to_owned),
                value: fault.to_string(),
                source_message: source_message.to_owned(),
                updated_at_ms: seen_at_ms,
            })
            .collect();
        faults.sort_by(|a, b| a.signal_name.cmp(&b.signal_name));
        faults
    });
    let critical_signals = if is_critical_data_message(message) {
        let computed_measurements;
        let measurements = match measurements {
            Some(measurements) => measurements,
            None => {
                computed_measurements = message.measurements();
                &computed_measurements
            }
        };
        let mut signals: Vec<_> = measurements
            .iter()
            .map(|sample| LiveSignal {
                signal_name: sample.signal().name().to_owned(),
                label: sample.label().map(str::to_owned),
                value: match sample.label() {
                    Some(label) => label.to_owned(),
                    None => match sample {
                        yamcan_dashboard::SignalMeasurement::F64(_, value)
                            if value.fract().abs() >= f64::EPSILON =>
                        {
                            format!("{value:.3}")
                        }
                        _ => sample.to_string(),
                    },
                },
                source_message: source_message.to_owned(),
                updated_at_ms: seen_at_ms,
            })
            .collect();
        signals.sort_by(|a, b| a.signal_name.cmp(&b.signal_name));
        Some(signals)
    } else {
        None
    };
    Some(NormalizedUpdate {
        controller: controller.to_owned(),
        seen_at_ms,
        active_faults,
        critical_signals,
    })
}

pub fn is_critical_data_message(message: &RxMessage) -> bool {
    matches!(
        message,
        RxMessage::VehBMSBCriticalData(..)
            | RxMessage::VehBmsw0CriticalData(..)
            | RxMessage::VehBmsw1CriticalData(..)
            | RxMessage::VehBmsw2CriticalData(..)
            | RxMessage::VehBmsw3CriticalData(..)
            | RxMessage::VehBmsw4CriticalData(..)
            | RxMessage::VehBmsw5CriticalData(..)
            | RxMessage::VehBmsw6CriticalData(..)
            | RxMessage::VehBmsw7CriticalData(..)
    )
}

pub fn build_signal_manifest() -> SignalManifestResponse {
    let mut signals = Network::signal_descriptors()
        .iter()
        .map(|descriptor| SignalManifestEntry {
            id: descriptor.fqid.to_string(),
            bus: descriptor.bus.as_str().to_string(),
            message_name: descriptor.message_name.to_string(),
            message_id: descriptor.message_id,
            signal_name: descriptor.signal_name.to_string(),
            unit: descriptor.unit.map(str::to_string),
            kind: map_signal_kind(descriptor.kind),
        })
        .collect::<Vec<_>>();
    signals.sort_by(|a, b| {
        a.bus
            .cmp(&b.bus)
            .then_with(|| a.message_name.cmp(&b.message_name))
            .then_with(|| a.signal_name.cmp(&b.signal_name))
    });
    SignalManifestResponse { signals }
}

fn map_signal_kind(kind: yamcan_dashboard::SignalKind) -> SignalPlotKind {
    match kind {
        yamcan_dashboard::SignalKind::Numeric => SignalPlotKind::Numeric,
        yamcan_dashboard::SignalKind::Boolean => SignalPlotKind::Boolean,
        yamcan_dashboard::SignalKind::Enum => SignalPlotKind::Enum,
    }
}

pub fn decode_signal_message(
    members: &[yamcan_dashboard::SignalMeasurement],
    timestamp_ms: u64,
) -> Option<SignalSampleEvent> {
    let source = members.first()?.signal().descriptor();
    let samples = members
        .iter()
        .map(|sample| {
            let descriptor = sample.signal().descriptor();
            SignalSample {
                signal_id: descriptor.fqid.to_owned(),
                signal_name: descriptor.signal_name.to_owned(),
                value: sample.as_f64(),
                label: sample.label().map(str::to_owned),
                unit: descriptor.unit.map(str::to_owned),
            }
        })
        .collect();
    Some(SignalSampleEvent {
        timestamp_ms,
        bus: source.bus.as_str().to_owned(),
        message_name: source.message_name.to_owned(),
        message_id: source.message_id,
        samples,
    })
}
