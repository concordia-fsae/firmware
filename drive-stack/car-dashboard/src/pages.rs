use std::collections::BTreeSet;
use std::convert::Infallible;

use anyhow::{Context, Result};
use chrono::SecondsFormat;
use log::{debug, warn};
use minijinja::{Environment, context};
use serde::Serialize;
use warp::Reply;

use crate::controllers::{
    ControllerCapability, DiagnosticSessionOption, ResetOption, RoutineCapability,
};
use crate::models::{ActiveFault, ControllerStatus, DashboardJob, DashboardSnapshot, LiveSignal};
use crate::responses::render_template_response;
use crate::state::AppState;
use crate::time::now_ms;

#[derive(Debug, Clone, Serialize)]
pub struct ClockResponse {
    pub ok: bool,
    pub unix_ms: u64,
    pub local_time: String,
}
pub async fn handle_home(state: AppState) -> Result<warp::reply::Response, Infallible> {
    debug!("serving dashboard homepage");
    let snapshot = state.snapshot().await;
    let deployable_controllers = state.capabilities.keys().cloned().collect::<BTreeSet<_>>();
    let initial_state_json = serde_json::to_string(&snapshot).unwrap_or_else(|_| {
        serde_json::to_string(&DashboardSnapshot {
            controllers: Vec::new(),
        })
        .unwrap()
    });
    Ok(render_template_response(
        state
            .page_renderer
            .render_home(&snapshot, &deployable_controllers, initial_state_json),
        warp::http::StatusCode::OK,
    ))
}

pub async fn handle_signals(state: AppState) -> Result<warp::reply::Response, Infallible> {
    debug!("serving signal explorer page");
    Ok(render_template_response(
        state
            .page_renderer
            .render_signals(&state.signal_manifest_json),
        warp::http::StatusCode::OK,
    ))
}

pub fn handle_database_redirect(
    host_header: Option<String>,
    database_port: u16,
    viewer_token: Option<&str>,
) -> warp::reply::Response {
    let host = database_host_from_header(host_header.as_deref())
        .unwrap_or_else(|| "localhost".to_string());
    let mut location = format!("http://{}:{}/", host, database_port);
    if let Some(token) = viewer_token {
        location.push_str("?token=");
        location.push_str(&percent_encode_query_value(token));
    }

    let location = match warp::http::HeaderValue::from_str(&location) {
        Ok(value) => value,
        Err(error) => {
            warn!("rejecting database redirect for invalid host header: {error}");
            return warp::reply::with_status(
                "invalid database redirect host",
                warp::http::StatusCode::BAD_REQUEST,
            )
            .into_response();
        }
    };

    let mut response =
        warp::reply::with_status("", warp::http::StatusCode::TEMPORARY_REDIRECT).into_response();
    response
        .headers_mut()
        .insert(warp::http::header::LOCATION, location);
    response
}

pub fn database_host_from_header(host_header: Option<&str>) -> Option<String> {
    let host = host_header?.trim();
    if host.is_empty() {
        return None;
    }

    if host.starts_with('[') {
        let end = host.find(']')?;
        return Some(host[..=end].to_string());
    }

    let colon_count = host.bytes().filter(|byte| *byte == b':').count();
    if colon_count == 1 {
        let (hostname, _) = host.split_once(':')?;
        let hostname = hostname.trim();
        return (!hostname.is_empty()).then(|| hostname.to_string());
    }
    if colon_count > 1 {
        return Some(format!("[{host}]"));
    }

    Some(host.to_string())
}

pub fn percent_encode_query_value(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                encoded.push(byte as char);
            }
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

pub async fn handle_gps(state: AppState) -> Result<warp::reply::Response, Infallible> {
    debug!("serving GPS map page");
    Ok(render_template_response(
        state.page_renderer.render_gps(),
        warp::http::StatusCode::OK,
    ))
}

pub async fn handle_hv_pack(state: AppState) -> Result<warp::reply::Response, Infallible> {
    debug!("serving HV pack page");
    Ok(render_template_response(
        state.page_renderer.render_hv_pack(),
        warp::http::StatusCode::OK,
    ))
}

pub fn handle_sicko_mode(state: AppState) -> warp::reply::Response {
    debug!("serving Sicko Mode page");
    render_template_response(
        state.page_renderer.render_sicko_mode(),
        warp::http::StatusCode::OK,
    )
}

pub fn handle_clock() -> warp::reply::Response {
    warp::reply::with_status(
        warp::reply::json(&ClockResponse {
            ok: true,
            unix_ms: now_ms(),
            local_time: chrono::Local::now().to_rfc3339_opts(SecondsFormat::Secs, false),
        }),
        warp::http::StatusCode::OK,
    )
    .into_response()
}

pub fn handle_uplot_js() -> warp::reply::Response {
    warp::reply::with_header(
        include_str!("../static/uPlot.iife.min.js"),
        "content-type",
        "application/javascript; charset=utf-8",
    )
    .into_response()
}

pub fn handle_uplot_css() -> warp::reply::Response {
    warp::reply::with_header(
        include_str!("../static/uPlot.min.css"),
        "content-type",
        "text/css; charset=utf-8",
    )
    .into_response()
}

pub fn handle_signal_cache_worker_js() -> warp::reply::Response {
    warp::reply::with_header(
        include_str!("../static/signal-cache-worker.js"),
        "content-type",
        "application/javascript; charset=utf-8",
    )
    .into_response()
}

pub fn handle_sicko_mode_subway_surfers_gif() -> warp::reply::Response {
    warp::reply::with_header(
        include_bytes!("../static/sicko-mode-subway-surfers.gif").as_slice(),
        "content-type",
        "image/gif",
    )
    .into_response()
}

#[derive(Debug, Clone, Serialize)]
struct FaultView {
    signal_name: String,
    has_label: bool,
    label: String,
    value: String,
    source_message: String,
    updated_at_label: String,
}

#[derive(Debug, Clone, Serialize)]
struct SignalView {
    signal_name: String,
    has_label: bool,
    label: String,
    value: String,
    source_message: String,
    updated_at_label: String,
}

#[derive(Debug, Clone, Serialize)]
struct ControllerView {
    name: String,
    slug: String,
    status_class: &'static str,
    status_label: &'static str,
    last_seen_label: String,
    fault_count: usize,
    faults: Vec<FaultView>,
    supports_critical_data: bool,
    critical_signal_count: usize,
    critical_signals: Vec<SignalView>,
    session_options: Vec<SessionOptionView>,
    reset_options: Vec<ResetOptionView>,
    routine_options: Vec<RoutineOptionView>,
    supports_operations: bool,
    supports_manual_recovery: bool,
    requires_manual_recovery: bool,
}

#[derive(Debug, Clone, Serialize)]
struct SessionOptionView {
    key: String,
    label: String,
}

#[derive(Debug, Clone, Serialize)]
struct RoutineOptionView {
    name: String,
    label: String,
    id_hex: String,
}

#[derive(Debug, Clone, Serialize)]
struct ResetOptionView {
    key: String,
    label: String,
}

#[derive(Debug, Clone, Serialize)]
struct JobView {
    id: String,
    operation: String,
    state: String,
    detail: String,
    payload_text: String,
    payload_hex: String,
    created_at_label: String,
    finished_at_label: String,
}

pub struct PageRenderer {
    environment: Environment<'static>,
}

impl PageRenderer {
    pub fn new() -> Result<Self> {
        let mut environment = Environment::new();
        for (name, source) in [
            ("base.html", include_str!("../templates/base.html")),
            ("home.html", include_str!("../templates/home.html")),
            ("signals.html", include_str!("../templates/signals.html")),
            ("gps.html", include_str!("../templates/gps.html")),
            ("hv_pack.html", include_str!("../templates/hv_pack.html")),
            (
                "sicko_mode.html",
                include_str!("../templates/sicko_mode.html"),
            ),
            ("notes.html", include_str!("../templates/notes.html")),
            (
                "controller.html",
                include_str!("../templates/controller.html"),
            ),
            ("error.html", include_str!("../templates/error.html")),
        ] {
            environment
                .add_template(name, source)
                .with_context(|| format!("adding {name} template"))?;
        }
        Ok(Self { environment })
    }

    pub fn render_home(
        &self,
        snapshot: &DashboardSnapshot,
        deployable_controllers: &BTreeSet<String>,
        initial_state_json: String,
    ) -> Result<String> {
        let controllers = snapshot
            .controllers
            .iter()
            .map(|status| {
                ControllerView::from_summary_status(
                    status,
                    deployable_controllers.contains(&status.name),
                )
            })
            .collect::<Vec<_>>();
        let deployable_controllers_json = serde_json::to_string(deployable_controllers)
            .context("serializing deployable controllers")?;

        self.environment
            .get_template("home.html")
            .context("loading home.html template")?
            .render(context! {
                page_title => "Dashboard",
                controllers => controllers,
                initial_state_json => initial_state_json,
                deployable_controllers_json => deployable_controllers_json,
            })
            .context("rendering home.html template")
    }

    pub fn render_signals(&self, initial_manifest_json: &str) -> Result<String> {
        self.environment
            .get_template("signals.html")
            .context("loading signals.html template")?
            .render(context! {
                page_title => "Signal Explorer",
                initial_manifest_json => initial_manifest_json,
            })
            .context("rendering signals.html template")
    }

    pub fn render_gps(&self) -> Result<String> {
        self.environment
            .get_template("gps.html")
            .context("loading gps.html template")?
            .render(context! {
                page_title => "GPS Map",
            })
            .context("rendering gps.html template")
    }

    pub fn render_hv_pack(&self) -> Result<String> {
        self.environment
            .get_template("hv_pack.html")
            .context("loading hv_pack.html template")?
            .render(context! {
                page_title => "HV Pack",
            })
            .context("rendering hv_pack.html template")
    }

    pub fn render_sicko_mode(&self) -> Result<String> {
        self.environment
            .get_template("sicko_mode.html")
            .context("loading sicko_mode.html template")?
            .render(context! {
                page_title => "Sicko Mode",
            })
            .context("rendering sicko_mode.html template")
    }

    pub fn render_notes(&self) -> Result<String> {
        self.environment
            .get_template("notes.html")
            .context("loading notes.html template")?
            .render(context! {
                page_title => "Notes",
            })
            .context("rendering notes.html template")
    }

    pub fn render_controller(
        &self,
        status: &ControllerStatus,
        capability: &ControllerCapability,
        initial_controller_json: String,
        initial_jobs_json: String,
    ) -> Result<String> {
        let controller = ControllerView::from_status(status, capability);
        let page_title = format!("{} Controller", controller.name);

        self.environment
            .get_template("controller.html")
            .context("loading controller.html template")?
            .render(context! {
                page_title => page_title,
                controller => controller,
                initial_controller_json => initial_controller_json,
                initial_jobs_json => initial_jobs_json,
            })
            .context("rendering controller.html template")
    }

    pub fn render_not_found(&self, controller_name: &str) -> Result<String> {
        self.environment
            .get_template("error.html")
            .context("loading error.html template")?
            .render(context! {
                page_title => "Controller Not Found",
                heading => "Unknown Controller",
                message => format!(
                    "The controller '{}' is not part of the deployable dashboard set.",
                    controller_name
                ),
            })
            .context("rendering error.html template")
    }
}

impl ControllerView {
    fn from_summary_status(status: &ControllerStatus, supports_operations: bool) -> Self {
        Self {
            name: status.name.clone(),
            slug: status.name.clone(),
            status_class: if status.online { "online" } else { "offline" },
            status_label: if status.online { "ONLINE" } else { "OFFLINE" },
            last_seen_label: age_label(status.last_seen_ms),
            fault_count: status.faults.len(),
            faults: status.faults.iter().map(FaultView::from_fault).collect(),
            supports_critical_data: controller_supports_critical_data(&status.name),
            critical_signal_count: status.critical_signals.len(),
            critical_signals: status
                .critical_signals
                .iter()
                .map(SignalView::from_signal)
                .collect(),
            session_options: Vec::new(),
            reset_options: Vec::new(),
            routine_options: Vec::new(),
            supports_operations,
            supports_manual_recovery: false,
            requires_manual_recovery: false,
        }
    }

    fn from_status(status: &ControllerStatus, capability: &ControllerCapability) -> Self {
        Self {
            name: status.name.clone(),
            slug: status.name.clone(),
            status_class: if status.online { "online" } else { "offline" },
            status_label: if status.online { "ONLINE" } else { "OFFLINE" },
            last_seen_label: age_label(status.last_seen_ms),
            fault_count: status.faults.len(),
            faults: status.faults.iter().map(FaultView::from_fault).collect(),
            supports_critical_data: controller_supports_critical_data(&status.name),
            critical_signal_count: status.critical_signals.len(),
            critical_signals: status
                .critical_signals
                .iter()
                .map(SignalView::from_signal)
                .collect(),
            session_options: capability
                .sessions
                .iter()
                .map(SessionOptionView::from_option)
                .collect(),
            reset_options: capability
                .resets
                .iter()
                .map(ResetOptionView::from_option)
                .collect(),
            routine_options: capability
                .routines
                .iter()
                .map(RoutineOptionView::from_routine)
                .collect(),
            supports_operations: true,
            supports_manual_recovery: capability.supports_manual_recovery,
            requires_manual_recovery: capability.requires_manual_recovery,
        }
    }
}

impl SessionOptionView {
    fn from_option(option: &DiagnosticSessionOption) -> Self {
        Self {
            key: option.key.clone(),
            label: option.label.clone(),
        }
    }
}

impl RoutineOptionView {
    fn from_routine(routine: &RoutineCapability) -> Self {
        Self {
            name: routine.name.clone(),
            label: routine.label.clone(),
            id_hex: routine.id_hex.clone(),
        }
    }
}

impl ResetOptionView {
    fn from_option(option: &ResetOption) -> Self {
        Self {
            key: option.key.clone(),
            label: option.label.clone(),
        }
    }
}

impl JobView {
    #[allow(dead_code)]
    fn from_job(job: &DashboardJob) -> Self {
        Self {
            id: job.id.clone(),
            operation: job.operation.clone(),
            state: job.state.clone(),
            detail: job.detail.clone(),
            payload_text: job.payload_text.clone().unwrap_or_default(),
            payload_hex: job.payload_hex.clone().unwrap_or_default(),
            created_at_label: age_label(Some(job.created_at_ms)),
            finished_at_label: age_label(job.finished_at_ms),
        }
    }
}

impl FaultView {
    fn from_fault(fault: &ActiveFault) -> Self {
        Self {
            signal_name: fault.signal_name.clone(),
            has_label: fault.label.is_some(),
            label: fault.label.clone().unwrap_or_default(),
            value: fault.value.clone(),
            source_message: fault.source_message.clone(),
            updated_at_label: age_label(Some(fault.updated_at_ms)),
        }
    }
}

impl SignalView {
    fn from_signal(signal: &LiveSignal) -> Self {
        Self {
            signal_name: signal.signal_name.clone(),
            has_label: signal.label.is_some(),
            label: signal.label.clone().unwrap_or_default(),
            value: signal.value.clone(),
            source_message: signal.source_message.clone(),
            updated_at_label: age_label(Some(signal.updated_at_ms)),
        }
    }
}

fn controller_supports_critical_data(controller_name: &str) -> bool {
    controller_name == "bmsb" || controller_name.starts_with("bmsw")
}

fn age_label(timestamp_ms: Option<u64>) -> String {
    let Some(timestamp_ms) = timestamp_ms else {
        return "Never".to_string();
    };

    let now_ms = js_safe_now_ms();
    let diff_ms = now_ms.saturating_sub(timestamp_ms);
    if diff_ms < 1_000 {
        return "just now".to_string();
    }

    let secs = diff_ms / 1_000;
    if secs < 60 {
        return format!("{secs}s ago");
    }

    let mins = secs / 60;
    if mins < 60 {
        return format!("{mins}m ago");
    }

    let hours = mins / 60;
    format!("{hours}h ago")
}

fn js_safe_now_ms() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};

    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
