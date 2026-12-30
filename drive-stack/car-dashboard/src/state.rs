use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use conUDS::modules::uds::UdsWorkerHandle;
use serde::Serialize;
use tokio::sync::{Mutex, RwLock, broadcast, oneshot};

use crate::controllers::ControllerCapability;
use crate::maps::MapStoreConfig;
use crate::models::{
    ActiveFault, ControllerStatus, DashboardJob, DashboardSnapshot, JobsSnapshot, LiveSignal,
    NormalizedUpdate,
};
use crate::notes::InfluxNotesClient;
use crate::pages::PageRenderer;
use crate::signals::SignalSampleBatch;
use crate::time::now_ms;

#[derive(Debug)]
struct ControllerRuntime {
    name: String,
    last_seen_at: Option<Instant>,
    last_seen_ms: Option<u64>,
    faults: Vec<ActiveFault>,
    critical_signals: Vec<LiveSignal>,
}

#[derive(Debug)]
pub struct DashboardStore {
    controllers: BTreeMap<String, ControllerRuntime>,
    offline_timeout: Duration,
}

#[derive(Debug)]
pub struct JobStore {
    jobs: BTreeMap<String, DashboardJob>,
    active_by_controller: BTreeMap<String, String>,
    next_job_id: u64,
}

pub struct TesterPresentHandle {
    pub stop_tx: oneshot::Sender<String>,
}

pub struct DashboardStateUpdate {
    pub snapshot: Arc<DashboardSnapshot>,
    pub json: Arc<str>,
}

pub struct DashboardJobsUpdate {
    pub snapshot: JobsSnapshot,
    pub json: Arc<str>,
}

#[derive(Serialize)]
struct DashboardSnapshotRef<'a> {
    controllers: Vec<&'a ControllerStatus>,
}

pub fn serialize_dashboard_snapshot_for_controllers(
    snapshot: &DashboardSnapshot,
    controller_names: &BTreeSet<String>,
) -> String {
    serialize_filtered_dashboard_snapshot(snapshot, controller_names)
        .unwrap_or_else(|_| "{\"controllers\":[]}".to_string())
}

fn serialize_filtered_dashboard_snapshot(
    snapshot: &DashboardSnapshot,
    controller_names: &BTreeSet<String>,
) -> Result<String> {
    let filtered = DashboardSnapshotRef {
        controllers: snapshot
            .controllers
            .iter()
            .filter(|controller| controller_names.contains(&controller.name))
            .collect(),
    };
    serde_json::to_string(&filtered).context("serializing controller dashboard snapshot")
}

// This module is private; its public members are shared by crate modules only.
#[derive(Clone)]
pub struct AppState {
    pub store: Arc<RwLock<DashboardStore>>,
    pub capabilities: Arc<BTreeMap<String, ControllerCapability>>,
    pub uds_workers: Arc<BTreeMap<String, UdsWorkerHandle>>,
    pub signal_manifest_json: Arc<str>,
    pub state_events: broadcast::Sender<Arc<DashboardStateUpdate>>,
    pub job_events: broadcast::Sender<Arc<DashboardJobsUpdate>>,
    pub signal_events: broadcast::Sender<Arc<SignalSampleBatch>>,
    pub notes_events: broadcast::Sender<String>,
    pub last_state_update: Arc<Mutex<Option<Arc<DashboardStateUpdate>>>>,
    pub last_jobs_update: Arc<Mutex<Option<Arc<DashboardJobsUpdate>>>>,
    pub jobs: Arc<RwLock<JobStore>>,
    pub tester_present: Arc<Mutex<BTreeMap<String, TesterPresentHandle>>>,
    pub map_store: Arc<MapStoreConfig>,
    pub map_store_lock: Arc<Mutex<()>>,
    pub notes_influx: Option<Arc<InfluxNotesClient>>,
    pub notes_bucket: String,
    pub page_renderer: Arc<PageRenderer>,
}

impl DashboardStore {
    pub fn new(controller_names: &[String], offline_timeout: Duration) -> Self {
        let controllers = controller_names
            .iter()
            .map(|name| {
                (
                    name.clone(),
                    ControllerRuntime {
                        name: name.clone(),
                        last_seen_at: None,
                        last_seen_ms: None,
                        faults: Vec::new(),
                        critical_signals: Vec::new(),
                    },
                )
            })
            .collect();

        Self {
            controllers,
            offline_timeout,
        }
    }

    pub fn apply_update(&mut self, update: NormalizedUpdate, now: Instant) {
        let Some(controller) = self.controllers.get_mut(&update.controller) else {
            return;
        };

        controller.last_seen_at = Some(now);
        controller.last_seen_ms = Some(update.seen_at_ms);

        if let Some(active_faults) = update.active_faults {
            controller.faults = active_faults;
        }

        if let Some(critical_signals) = update.critical_signals {
            controller.critical_signals = critical_signals;
        }
    }

    pub fn snapshot(&self, now: Instant) -> DashboardSnapshot {
        let mut controllers = Vec::with_capacity(self.controllers.len());
        for controller in self.controllers.values() {
            let online = controller
                .last_seen_at
                .map(|seen| now.duration_since(seen) < self.offline_timeout)
                .unwrap_or(false);

            controllers.push(ControllerStatus {
                name: controller.name.clone(),
                online,
                last_seen_ms: controller.last_seen_ms,
                faults: controller.faults.clone(),
                critical_signals: controller.critical_signals.clone(),
            });
        }

        DashboardSnapshot { controllers }
    }
}

impl JobStore {
    pub fn new() -> Self {
        Self {
            jobs: BTreeMap::new(),
            active_by_controller: BTreeMap::new(),
            next_job_id: 1,
        }
    }

    pub fn create_job(
        &mut self,
        controller: &str,
        operation: String,
        detail: String,
    ) -> Result<DashboardJob> {
        if let Some(active_job_id) = self.active_by_controller.get(controller) {
            return Err(anyhow::anyhow!(
                "controller '{controller}' already has active job '{active_job_id}'"
            ));
        }

        let id = format!("job-{:05}", self.next_job_id);
        self.next_job_id += 1;
        let job = DashboardJob {
            id: id.clone(),
            controller: controller.to_string(),
            operation,
            state: "queued".to_string(),
            detail,
            payload_text: None,
            payload_hex: None,
            created_at_ms: now_ms(),
            started_at_ms: None,
            finished_at_ms: None,
        };
        self.active_by_controller
            .insert(controller.to_string(), id.clone());
        self.jobs.insert(id.clone(), job.clone());
        Ok(job)
    }

    pub fn create_background_job(
        &mut self,
        controller: &str,
        operation: String,
        detail: String,
    ) -> DashboardJob {
        let id = format!("job-{:05}", self.next_job_id);
        self.next_job_id += 1;
        let job = DashboardJob {
            id: id.clone(),
            controller: controller.to_string(),
            operation,
            state: "queued".to_string(),
            detail,
            payload_text: None,
            payload_hex: None,
            created_at_ms: now_ms(),
            started_at_ms: None,
            finished_at_ms: None,
        };
        self.jobs.insert(id, job.clone());
        job
    }

    pub fn mark_started(&mut self, job_id: &str, detail: String) {
        if let Some(job) = self.jobs.get_mut(job_id) {
            job.state = "running".to_string();
            job.detail = detail;
            job.started_at_ms = Some(now_ms());
        }
    }

    pub fn mark_succeeded(
        &mut self,
        job_id: &str,
        detail: String,
        payload_text: Option<String>,
        payload_hex: Option<String>,
    ) {
        if let Some(job) = self.jobs.get_mut(job_id) {
            job.state = "succeeded".to_string();
            job.detail = detail;
            job.payload_text = payload_text;
            job.payload_hex = payload_hex;
            job.finished_at_ms = Some(now_ms());
            if self.active_by_controller.get(&job.controller) == Some(&job.id) {
                self.active_by_controller.remove(&job.controller);
            }
        }
    }

    pub fn mark_failed(
        &mut self,
        job_id: &str,
        detail: String,
        payload_text: Option<String>,
        payload_hex: Option<String>,
    ) {
        if let Some(job) = self.jobs.get_mut(job_id) {
            job.state = "failed".to_string();
            job.detail = detail;
            job.payload_text = payload_text;
            job.payload_hex = payload_hex;
            job.finished_at_ms = Some(now_ms());
            if self.active_by_controller.get(&job.controller) == Some(&job.id) {
                self.active_by_controller.remove(&job.controller);
            }
        }
    }

    pub fn snapshot(&self) -> JobsSnapshot {
        let mut jobs = self.jobs.values().cloned().collect::<Vec<_>>();
        jobs.sort_by(|a, b| {
            b.created_at_ms
                .cmp(&a.created_at_ms)
                .then_with(|| a.id.cmp(&b.id))
        });
        JobsSnapshot { jobs }
    }
}

impl AppState {
    pub async fn snapshot(&self) -> DashboardSnapshot {
        let store = self.store.read().await;
        store.snapshot(Instant::now())
    }

    pub async fn state_payload(
        &self,
        controller_names: Option<&BTreeSet<String>>,
    ) -> Result<String> {
        let update = self.last_state_update.lock().await.clone();
        if let Some(update) = update {
            return match controller_names {
                Some(controller_names) => {
                    serialize_filtered_dashboard_snapshot(&update.snapshot, controller_names)
                }
                None => Ok(update.json.to_string()),
            };
        }

        let snapshot = self.snapshot().await;
        match controller_names {
            Some(controller_names) => {
                serialize_filtered_dashboard_snapshot(&snapshot, controller_names)
            }
            None => serde_json::to_string(&snapshot).context("serializing dashboard snapshot"),
        }
    }

    pub async fn jobs_snapshot(&self) -> JobsSnapshot {
        let jobs = self.jobs.read().await;
        jobs.snapshot()
    }

    pub async fn jobs_payload(&self) -> Result<String> {
        let update = self.last_jobs_update.lock().await.clone();
        if let Some(update) = update {
            return Ok(update.json.to_string());
        }
        serde_json::to_string(&self.jobs_snapshot().await).context("serializing jobs snapshot")
    }

    pub async fn publish_state_if_changed(&self) -> Result<()> {
        let snapshot = Arc::new(self.snapshot().await);
        let mut last_update = self.last_state_update.lock().await;
        if last_update
            .as_ref()
            .map_or(true, |update| update.snapshot.as_ref() != snapshot.as_ref())
        {
            let payload = serde_json::to_string(snapshot.as_ref())
                .context("serializing dashboard snapshot")?;
            let update = Arc::new(DashboardStateUpdate {
                snapshot,
                json: Arc::from(payload),
            });
            *last_update = Some(Arc::clone(&update));
            let _ = self.state_events.send(update);
        }
        Ok(())
    }

    pub async fn publish_jobs_if_changed(&self) -> Result<()> {
        let snapshot = self.jobs_snapshot().await;
        let mut last_update = self.last_jobs_update.lock().await;
        if last_update
            .as_ref()
            .map_or(true, |update| update.snapshot != snapshot)
        {
            let payload = serde_json::to_string(&snapshot).context("serializing jobs snapshot")?;
            let update = Arc::new(DashboardJobsUpdate {
                snapshot,
                json: Arc::from(payload),
            });
            *last_update = Some(Arc::clone(&update));
            let _ = self.job_events.send(update);
        }
        Ok(())
    }
}
