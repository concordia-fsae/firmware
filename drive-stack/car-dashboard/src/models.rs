use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct DashboardJob {
    pub id: String,
    pub controller: String,
    pub operation: String,
    pub state: String,
    pub detail: String,
    pub payload_text: Option<String>,
    pub payload_hex: Option<String>,
    pub created_at_ms: u64,
    pub started_at_ms: Option<u64>,
    pub finished_at_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct JobsSnapshot {
    pub jobs: Vec<DashboardJob>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ActiveFault {
    pub signal_name: String,
    pub label: Option<String>,
    pub value: String,
    pub source_message: String,
    pub updated_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LiveSignal {
    pub signal_name: String,
    pub label: Option<String>,
    pub value: String,
    pub source_message: String,
    pub updated_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ControllerStatus {
    pub name: String,
    pub online: bool,
    pub last_seen_ms: Option<u64>,
    pub faults: Vec<ActiveFault>,
    pub critical_signals: Vec<LiveSignal>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DashboardSnapshot {
    pub controllers: Vec<ControllerStatus>,
}

#[derive(Debug)]
pub struct NormalizedUpdate {
    pub controller: String,
    pub seen_at_ms: u64,
    pub active_faults: Option<Vec<ActiveFault>>,
    pub critical_signals: Option<Vec<LiveSignal>>,
}
