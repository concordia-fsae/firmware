use std::collections::BTreeMap;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use conUDS::modules::uds::UdsWorkerHandle;
use log::{info, warn};
use tokio::sync::{Mutex, RwLock, broadcast, oneshot};

use yamcan_dashboard::{Backend, Bus, NetworkBus, SocketBinding, Yamcan, YamcanSocketcan};

use crate::Opts;
use crate::controllers::{
    OTA_AGENT_SERVICE_NAME, load_controller_capabilities, tracked_controller_names,
};
use crate::maps::MapStoreConfig;
use crate::notes::{InfluxNotesClient, InfluxNotesConfig};
use crate::pages::PageRenderer;
use crate::signals::{
    SIGNAL_BROADCAST_QUEUE_CAPACITY, SignalSampleBatch, build_signal_manifest,
    controller_update_from_message, decode_signal_message, is_critical_data_message,
};
use crate::state::{AppState, DashboardJobsUpdate, DashboardStateUpdate};
use crate::state::{DashboardStore, JobStore};
use crate::time::now_ms;

const DEFAULT_OFFLINE_TIMEOUT_SECS: u64 = 3;
const DEFAULT_SWEEP_INTERVAL_MS: u64 = 250;

pub struct DashboardRuntime {
    stop_commands: oneshot::Sender<()>,
    commands: std::thread::JoinHandle<Result<()>>,
    state_sweep: tokio::task::JoinHandle<()>,
    can_receiver: tokio::task::JoinHandle<()>,
    http_server: Option<tokio::task::JoinHandle<Result<()>>>,
}

impl DashboardRuntime {
    pub async fn initialize(opts: Opts) -> Result<Self> {
        info!(
            "initializing dashboard with uds_manifest='{}', routine_manifest='{}', deploy_targets_manifest='{}', ota_agent_service_name='{}', can_iface='{}', map_store_dir='{}', port={}",
            opts.uds_manifest,
            opts.routine_manifest,
            opts.deploy_targets_manifest,
            OTA_AGENT_SERVICE_NAME,
            opts.can_iface,
            opts.map_store_dir,
            opts.port
        );
        let capabilities = Arc::new(load_controller_capabilities(
            &opts.uds_manifest,
            &opts.routine_manifest,
            &opts.deploy_targets_manifest,
            &opts.can_iface,
        )?);
        let signal_manifest_json = Arc::<str>::from(
            serde_json::to_string(&build_signal_manifest())
                .context("serializing signal manifest")?,
        );
        let page_renderer = Arc::new(PageRenderer::new()?);
        let controller_names = tracked_controller_names();
        let (workers_ready, uds_workers) = oneshot::channel();
        let (stop_commands, shutdown) = oneshot::channel();
        let command_capabilities = Arc::clone(&capabilities);
        let commands = std::thread::Builder::new()
            .name("dashboard-uds".into())
            .spawn(move || -> Result<()> {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()?;
                runtime.block_on(async move {
                    let workers = command_capabilities
                        .iter()
                        .map(|(name, node)| {
                            let worker = UdsWorkerHandle::new(
                                node.uds_iface.clone(),
                                node.request_id,
                                node.response_id,
                                false,
                            );
                            (name.clone(), worker)
                        })
                        .collect::<BTreeMap<_, _>>();
                    if workers_ready.send(Arc::new(workers)).is_ok() {
                        let _ = shutdown.await;
                    }
                });
                Ok(())
            })
            .context("starting dashboard UDS command thread")?;
        let uds_workers = uds_workers
            .await
            .context("initializing dashboard UDS workers")?;
        info!(
            "loaded {} deployable controller(s) from UDS manifest: {}",
            capabilities.len(),
            capabilities.keys().cloned().collect::<Vec<_>>().join(", ")
        );
        info!(
            "tracking {} controller(s) on the dashboard homepage: {}",
            controller_names.len(),
            controller_names.join(", ")
        );
        let store = Arc::new(RwLock::new(DashboardStore::new(
            &controller_names,
            Duration::from_secs(DEFAULT_OFFLINE_TIMEOUT_SECS),
        )));
        let jobs = Arc::new(RwLock::new(JobStore::new()));
        let map_store = Arc::new(MapStoreConfig {
            root: PathBuf::from(&opts.map_store_dir),
        });
        let (state_events, _) = broadcast::channel::<Arc<DashboardStateUpdate>>(64);
        let (job_events, _) = broadcast::channel::<Arc<DashboardJobsUpdate>>(64);
        let (signal_events, _) = broadcast::channel(SIGNAL_BROADCAST_QUEUE_CAPACITY);
        let (notes_events, _) = broadcast::channel(64);
        let notes_influx = match opts.notes_influx_token.clone() {
            Some(token) => match InfluxNotesClient::new(InfluxNotesConfig {
                url: opts.notes_influx_url.clone(),
                token,
                org: opts.notes_influx_org.clone(),
                bucket: opts.notes_influx_bucket.clone(),
            }) {
                Ok(client) => Some(Arc::new(client)),
                Err(error) => {
                    warn!("Influx notes client disabled: {error}");
                    None
                }
            },
            None => {
                warn!("Influx notes client disabled: --notes-influx-token was not provided");
                None
            }
        };
        let state = AppState {
            store,
            capabilities,
            uds_workers,
            signal_manifest_json,
            state_events,
            job_events,
            signal_events,
            notes_events,
            last_state_update: Arc::new(Mutex::new(None)),
            last_jobs_update: Arc::new(Mutex::new(None)),
            jobs,
            tester_present: Arc::new(Mutex::new(BTreeMap::new())),
            map_store,
            map_store_lock: Arc::new(Mutex::new(())),
            notes_influx,
            notes_bucket: opts.notes_influx_bucket.clone(),
            page_renderer,
        };

        info!("seeding initial dashboard snapshot");
        state.publish_state_if_changed().await?;
        state.publish_jobs_if_changed().await?;

        let state_for_sweep = state.clone();
        let state_sweep = tokio::spawn(async move {
            let mut interval =
                tokio::time::interval(Duration::from_millis(DEFAULT_SWEEP_INTERVAL_MS));
            loop {
                interval.tick().await;
                if state_for_sweep.state_events.receiver_count() == 0 {
                    continue;
                }
                if let Err(e) = state_for_sweep.publish_state_if_changed().await {
                    warn!("failed to publish sweep snapshot: {e}");
                }
            }
        });

        let can_state = state.clone();
        let can_iface = opts.can_iface.clone();
        let can_receiver = tokio::spawn(async move {
            receive_dashboard_can(&can_iface, &can_state).await;
        });
        let http_state = state.clone();
        let http_port = opts.port;
        let database_port = opts.database_port;
        let database_viewer_token = opts.database_viewer_token.clone();
        let http_server = tokio::spawn(async move {
            routes::serve(http_state, http_port, database_port, database_viewer_token).await
        });

        Ok(Self {
            stop_commands,
            commands,
            state_sweep,
            can_receiver,
            http_server: Some(http_server),
        })
    }

    pub async fn wait(&mut self) -> Result<()> {
        let result = {
            let http_server = self
                .http_server
                .as_mut()
                .context("dashboard HTTP server was already stopped")?;
            http_server.await
        };
        self.http_server.take();
        result.context("dashboard HTTP server task panicked")??;
        Ok(())
    }

    pub async fn shutdown(self) -> Result<()> {
        let _ = self.stop_commands.send(());
        let http_server_result = if let Some(http_server) = self.http_server {
            http_server.abort();
            Some(http_server.await)
        } else {
            None
        };
        self.state_sweep.abort();
        self.can_receiver.abort();
        let state_sweep_result = self.state_sweep.await;
        let receive_result = self.can_receiver.await;
        let command_result = self
            .commands
            .join()
            .map_err(|_| anyhow::anyhow!("dashboard UDS thread panicked"))?;
        for result in [state_sweep_result, receive_result] {
            match result {
                Err(error) if !error.is_cancelled() => return Err(error.into()),
                _ => {}
            }
        }
        match http_server_result {
            Some(Ok(Err(error))) => return Err(error),
            Some(Err(error)) if !error.is_cancelled() => return Err(error.into()),
            _ => {}
        }
        command_result?;
        Ok(())
    }
}

async fn receive_dashboard_can(iface: &str, state: &AppState) {
    loop {
        if let Err(error) = receive_dashboard_frames(iface, state).await {
            warn!(
                "dashboard CAN receive on {}: {error}; retrying in one second",
                Bus::Veh.as_str()
            );
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

async fn receive_dashboard_frames(iface: &str, state: &AppState) -> io::Result<()> {
    let socket = YamcanSocketcan::open(Bus::Veh, &SocketBinding::new(iface))?;
    let mut yamcan = Yamcan::new()?.add_backend(socket)?;
    yamcan.set_nonblocking(true);
    let yamcan = tokio::io::unix::AsyncFd::new(yamcan)?;
    loop {
        let message = yamcan
            .async_io(tokio::io::Interest::READABLE, |yamcan| {
                yamcan.recv().map_err(io::Error::from)
            })
            .await?;
        let timestamp = now_ms();
        let has_signal_subscribers = state.signal_events.receiver_count() > 0;
        let measurements = if has_signal_subscribers || is_critical_data_message(&message) {
            Some(message.measurements())
        } else {
            None
        };
        if let Some(update) =
            controller_update_from_message(&message, timestamp, measurements.as_deref())
        {
            state
                .store
                .write()
                .await
                .apply_update(update, Instant::now());
        }
        if has_signal_subscribers {
            if let Some(measurements) = measurements.as_deref() {
                if let Some(event) = decode_signal_message(measurements, timestamp) {
                    let _ = state.signal_events.send(Arc::new(SignalSampleBatch {
                        events: vec![event],
                    }));
                }
            }
        }
    }
}

#[path = "routes.rs"]
mod routes;
