use std::collections::BTreeMap;
use std::convert::Infallible;
use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use anyhow::{Context, Result};
use conUDS::FlashStatus;
use conUDS::SupportedResetTypes;
use conUDS::config::Config as UdsConfig;
use conUDS::modules::uds::{
    DiagnosticSessionKind, DiagnosticSessionResponse, RoutineControlAction, RoutineControlResponse,
};
use futures::StreamExt;
use log::{debug, info, warn};
use net_detec::{Client as MdnsClient, DiscoveryFilter};
use reqwest::StatusCode as HttpStatusCode;
use serde::{Deserialize, Serialize};
use tokio::io::AsyncWriteExt;
use tokio::sync::oneshot;
use warp::multipart::{FormData, Part};
use warp::{Buf, Reply};

use crate::models::{ControllerStatus, DashboardJob, JobsSnapshot};
use crate::responses::{json_error_response, render_template_response};
use crate::signals::SUPPORTED_CONTROLLERS;
use crate::state::{AppState, TesterPresentHandle};

const OTA_AGENT_DISCOVERY_TIMEOUT_SECS: u64 = 2;
pub const OTA_AGENT_SERVICE_NAME: &str = "_ota-agent._tcp.local.";

#[derive(Debug, Deserialize)]
pub struct UdsManifest {
    pub nodes: BTreeMap<String, UdsNode>,
}

#[derive(Debug, Deserialize)]
pub struct UdsNode {
    pub request_id: u32,
    pub response_id: u32,
}

#[derive(Debug, Deserialize)]
pub struct DeployTargetsManifest {
    pub targets: BTreeMap<String, DeployTargetConfig>,
}

#[derive(Debug, Deserialize)]
pub struct DeployTargetConfig {
    pub kind: String,
    #[serde(default)]
    pub requires_manual_recovery: bool,
}

#[derive(Debug, Clone)]
pub struct ControllerCapability {
    pub name: String,
    pub request_id: u32,
    pub response_id: u32,
    pub uds_iface: String,
    pub supports_manual_recovery: bool,
    pub requires_manual_recovery: bool,
    pub sessions: Vec<DiagnosticSessionOption>,
    pub resets: Vec<ResetOption>,
    pub routines: Vec<RoutineCapability>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct DiagnosticSessionOption {
    pub key: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct RoutineCapability {
    pub name: String,
    pub label: String,
    pub id_hex: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ResetOption {
    pub key: String,
    pub label: String,
}

#[derive(Debug, Serialize)]
pub struct TesterPresentStateResponse {
    pub ok: bool,
    pub enabled: bool,
    pub job_id: Option<String>,
    pub job: Option<DashboardJob>,
}

#[derive(Debug, Serialize)]
pub struct CurrentSessionResponse {
    pub ok: bool,
    pub session_key: String,
    pub session_label: String,
    pub session_value: u8,
}

#[derive(Debug, Deserialize)]
pub struct SessionActionRequest {
    pub session: String,
}

#[derive(Debug, Deserialize)]
pub struct RoutineActionRequest {
    pub payload_hex: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ResetActionRequest {
    pub reset: String,
}

#[derive(Debug, Serialize)]
pub struct ActionAcceptedResponse {
    pub ok: bool,
    pub job_id: String,
    pub job: DashboardJob,
}

#[derive(Debug, Deserialize)]
pub struct OtaAgentRecoverReply {
    pub status: String,
    pub node: String,
}

#[derive(Debug, Deserialize)]
pub struct OtaAgentErrorReply {
    pub error: Option<String>,
}

pub struct FlashUpload {
    pub path: PathBuf,
    pub display_name: String,
}

pub async fn handle_controller(
    controller_name: String,
    state: AppState,
) -> Result<warp::reply::Response, Infallible> {
    let controller_name = controller_name.to_ascii_lowercase();
    debug!("serving controller page for '{controller_name}'");
    let snapshot = state.snapshot().await;
    let Some(controller) = snapshot
        .controllers
        .iter()
        .find(|controller| controller.name == controller_name)
    else {
        return Ok(render_template_response(
            state.page_renderer.render_not_found(&controller_name),
            warp::http::StatusCode::NOT_FOUND,
        ));
    };
    let Some(capability) = state.capabilities.get(&controller_name) else {
        return Ok(render_template_response(
            state.page_renderer.render_not_found(&controller_name),
            warp::http::StatusCode::NOT_FOUND,
        ));
    };

    let initial_controller_json = serde_json::to_string(controller).unwrap_or_else(|_| {
        serde_json::to_string(&ControllerStatus {
            name: controller_name.clone(),
            online: false,
            last_seen_ms: None,
            faults: Vec::new(),
            critical_signals: Vec::new(),
        })
        .unwrap()
    });
    let initial_jobs_json = serde_json::to_string(&state.jobs_snapshot().await)
        .unwrap_or_else(|_| serde_json::to_string(&JobsSnapshot { jobs: Vec::new() }).unwrap());

    Ok(render_template_response(
        state.page_renderer.render_controller(
            controller,
            capability,
            initial_controller_json,
            initial_jobs_json,
        ),
        warp::http::StatusCode::OK,
    ))
}

pub async fn handle_current_session(
    controller_name: String,
    state: AppState,
) -> Result<warp::reply::Response, Infallible> {
    let controller_name = controller_name.to_ascii_lowercase();
    if !state.capabilities.contains_key(&controller_name) {
        return Ok(json_error_response(
            warp::http::StatusCode::NOT_FOUND,
            "unknown controller",
        ));
    }
    let Some(worker) = state.uds_workers.get(&controller_name).cloned() else {
        return Ok(json_error_response(
            warp::http::StatusCode::BAD_GATEWAY,
            "UDS worker unavailable for controller",
        ));
    };

    let result = worker.read_current_session().await;

    let session = match result {
        Ok(session) => session,
        Err(error) => {
            return Ok(json_error_response(
                warp::http::StatusCode::BAD_GATEWAY,
                &error.to_string(),
            ));
        }
    };

    Ok(json_current_session_response(CurrentSessionResponse {
        ok: true,
        session_key: session.key().to_string(),
        session_label: session.label().to_string(),
        session_value: session.raw_value(),
    }))
}

pub async fn handle_enter_session(
    controller_name: String,
    request: SessionActionRequest,
    state: AppState,
) -> Result<warp::reply::Response, Infallible> {
    let controller_name = controller_name.to_ascii_lowercase();
    let session = match parse_session_key(&request.session) {
        Ok(session) => session,
        Err(error) => {
            return Ok(json_error_response(
                warp::http::StatusCode::BAD_REQUEST,
                &error.to_string(),
            ));
        }
    };

    let Some(capability) = state.capabilities.get(&controller_name).cloned() else {
        return Ok(json_error_response(
            warp::http::StatusCode::NOT_FOUND,
            "unknown controller",
        ));
    };

    if !capability
        .sessions
        .iter()
        .any(|option| option.key == request.session)
    {
        return Ok(json_error_response(
            warp::http::StatusCode::BAD_REQUEST,
            "unsupported diagnostic session for controller",
        ));
    }

    let detail = format!("Queued diagnostic session {}", request.session);
    let job = match create_job(&state, &controller_name, "enter-session", detail).await {
        Ok(job) => job,
        Err(error) => {
            return Ok(json_error_response(
                warp::http::StatusCode::CONFLICT,
                &error.to_string(),
            ));
        }
    };

    let state_for_job = state.clone();
    let job_id = job.id.clone();
    tokio::spawn(async move {
        run_session_job(state_for_job, capability, job_id, session).await;
    });

    Ok(json_success_response(ActionAcceptedResponse {
        ok: true,
        job_id: job.id.clone(),
        job,
    }))
}

pub async fn handle_routine_action(
    controller_name: String,
    routine_name: String,
    action_name: String,
    request: RoutineActionRequest,
    state: AppState,
) -> Result<warp::reply::Response, Infallible> {
    let controller_name = controller_name.to_ascii_lowercase();
    let action = match parse_routine_action(&action_name) {
        Ok(action) => action,
        Err(error) => {
            return Ok(json_error_response(
                warp::http::StatusCode::BAD_REQUEST,
                &error.to_string(),
            ));
        }
    };
    let Some(capability) = state.capabilities.get(&controller_name).cloned() else {
        return Ok(json_error_response(
            warp::http::StatusCode::NOT_FOUND,
            "unknown controller",
        ));
    };
    let Some(routine) = capability
        .routines
        .iter()
        .find(|routine| routine.name == routine_name)
        .cloned()
    else {
        return Ok(json_error_response(
            warp::http::StatusCode::BAD_REQUEST,
            "unsupported routine for controller",
        ));
    };

    let payload = match parse_hex_payload(request.payload_hex.as_deref()) {
        Ok(payload) => payload,
        Err(error) => {
            return Ok(json_error_response(
                warp::http::StatusCode::BAD_REQUEST,
                &error.to_string(),
            ));
        }
    };

    let detail = format!("Queued routine {} {}", action.label(), routine.name);
    let job = match create_job(
        &state,
        &controller_name,
        routine_operation_key(action),
        detail,
    )
    .await
    {
        Ok(job) => job,
        Err(error) => {
            return Ok(json_error_response(
                warp::http::StatusCode::CONFLICT,
                &error.to_string(),
            ));
        }
    };

    let state_for_job = state.clone();
    let job_id = job.id.clone();
    tokio::spawn(async move {
        run_routine_job(state_for_job, capability, job_id, routine, action, payload).await;
    });

    Ok(json_success_response(ActionAcceptedResponse {
        ok: true,
        job_id: job.id.clone(),
        job,
    }))
}

pub async fn handle_reset_controller(
    controller_name: String,
    request: ResetActionRequest,
    state: AppState,
) -> Result<warp::reply::Response, Infallible> {
    let controller_name = controller_name.to_ascii_lowercase();
    let reset_type = match parse_reset_key(&request.reset) {
        Ok(reset_type) => reset_type,
        Err(error) => {
            return Ok(json_error_response(
                warp::http::StatusCode::BAD_REQUEST,
                &error.to_string(),
            ));
        }
    };

    let Some(capability) = state.capabilities.get(&controller_name).cloned() else {
        return Ok(json_error_response(
            warp::http::StatusCode::NOT_FOUND,
            "unknown controller",
        ));
    };

    if !capability
        .resets
        .iter()
        .any(|option| option.key == request.reset)
    {
        return Ok(json_error_response(
            warp::http::StatusCode::BAD_REQUEST,
            "unsupported reset type for controller",
        ));
    }

    let detail = format!("Queued {} reset", request.reset);
    let job = match create_job(&state, &controller_name, "ecu-reset", detail).await {
        Ok(job) => job,
        Err(error) => {
            return Ok(json_error_response(
                warp::http::StatusCode::CONFLICT,
                &error.to_string(),
            ));
        }
    };

    let state_for_job = state.clone();
    let job_id = job.id.clone();
    tokio::spawn(async move {
        run_reset_job(state_for_job, capability, job_id, reset_type).await;
    });

    Ok(json_success_response(ActionAcceptedResponse {
        ok: true,
        job_id: job.id.clone(),
        job,
    }))
}

pub async fn handle_flash_controller(
    controller_name: String,
    form: FormData,
    state: AppState,
) -> Result<warp::reply::Response, Infallible> {
    let controller_name = controller_name.to_ascii_lowercase();
    let Some(capability) = state.capabilities.get(&controller_name).cloned() else {
        return Ok(json_error_response(
            warp::http::StatusCode::NOT_FOUND,
            "unknown controller",
        ));
    };

    let upload = match receive_flash_upload(form).await {
        Ok(upload) => upload,
        Err(error) => {
            return Ok(json_error_response(
                warp::http::StatusCode::BAD_REQUEST,
                &error.to_string(),
            ));
        }
    };

    let detail = format!("Queued flash {}", upload.display_name);
    let job = match create_job(&state, &controller_name, "flash-ecu", detail).await {
        Ok(job) => job,
        Err(error) => {
            let _ = fs::remove_file(&upload.path);
            return Ok(json_error_response(
                warp::http::StatusCode::CONFLICT,
                &error.to_string(),
            ));
        }
    };

    let state_for_job = state.clone();
    let job_id = job.id.clone();
    tokio::spawn(async move {
        run_flash_job(
            state_for_job,
            capability,
            job_id,
            upload.path,
            upload.display_name,
        )
        .await;
    });

    Ok(json_success_response(ActionAcceptedResponse {
        ok: true,
        job_id: job.id.clone(),
        job,
    }))
}

pub async fn handle_recover_controller(
    controller_name: String,
    state: AppState,
) -> Result<warp::reply::Response, Infallible> {
    let controller_name = controller_name.to_ascii_lowercase();
    let Some(capability) = state.capabilities.get(&controller_name).cloned() else {
        return Ok(json_error_response(
            warp::http::StatusCode::NOT_FOUND,
            "unknown controller",
        ));
    };

    if !capability.supports_manual_recovery {
        return Ok(json_error_response(
            warp::http::StatusCode::BAD_REQUEST,
            "manual recovery is not configured for this controller",
        ));
    }

    let detail = if capability.requires_manual_recovery {
        "Queued required manual recovery".to_string()
    } else {
        "Queued baseline recovery".to_string()
    };
    let job = match create_job(&state, &controller_name, "manual-recovery", detail).await {
        Ok(job) => job,
        Err(error) => {
            return Ok(json_error_response(
                warp::http::StatusCode::CONFLICT,
                &error.to_string(),
            ));
        }
    };

    let state_for_job = state.clone();
    let job_id = job.id.clone();
    tokio::spawn(async move {
        run_manual_recovery_job(state_for_job, capability, job_id).await;
    });

    Ok(json_success_response(ActionAcceptedResponse {
        ok: true,
        job_id: job.id.clone(),
        job,
    }))
}

pub async fn handle_controller_jobs(
    controller_name: String,
    state: AppState,
) -> Result<warp::reply::Response, Infallible> {
    let controller_name = controller_name.to_ascii_lowercase();
    if !state.capabilities.contains_key(&controller_name) {
        return Ok(json_error_response(
            warp::http::StatusCode::NOT_FOUND,
            "unknown controller",
        ));
    }

    let snapshot = state.jobs_snapshot().await;
    Ok(json_jobs_response(snapshot))
}

pub async fn handle_start_tester_present(
    controller_name: String,
    state: AppState,
) -> Result<warp::reply::Response, Infallible> {
    let controller_name = controller_name.to_ascii_lowercase();
    let Some(capability) = state.capabilities.get(&controller_name).cloned() else {
        return Ok(json_error_response(
            warp::http::StatusCode::NOT_FOUND,
            "unknown controller",
        ));
    };

    {
        let tester_present = state.tester_present.lock().await;
        if tester_present.contains_key(&controller_name) {
            return Ok(json_error_response(
                warp::http::StatusCode::CONFLICT,
                "persistent tester present is already active for this controller",
            ));
        }
    }

    let job = {
        let mut jobs = state.jobs.write().await;
        jobs.create_background_job(
            &controller_name,
            "tester-present".to_string(),
            "Queued persistent tester present".to_string(),
        )
    };
    if let Err(error) = state.publish_jobs_if_changed().await {
        return Ok(json_error_response(
            warp::http::StatusCode::INTERNAL_SERVER_ERROR,
            &error.to_string(),
        ));
    }

    let (stop_tx, stop_rx) = oneshot::channel();
    {
        let mut tester_present = state.tester_present.lock().await;
        tester_present.insert(controller_name.clone(), TesterPresentHandle { stop_tx });
    }

    let state_for_job = state.clone();
    let job_id = job.id.clone();
    tokio::spawn(async move {
        run_tester_present_job(state_for_job, capability, job_id, stop_rx).await;
    });

    Ok(json_success_response(ActionAcceptedResponse {
        ok: true,
        job_id: job.id.clone(),
        job,
    }))
}

pub async fn handle_send_tester_present(
    controller_name: String,
    state: AppState,
) -> Result<warp::reply::Response, Infallible> {
    let controller_name = controller_name.to_ascii_lowercase();
    let Some(capability) = state.capabilities.get(&controller_name).cloned() else {
        return Ok(json_error_response(
            warp::http::StatusCode::NOT_FOUND,
            "unknown controller",
        ));
    };

    let job = match create_job(
        &state,
        &controller_name,
        "tester-present-request",
        "Queued tester present with response".to_string(),
    )
    .await
    {
        Ok(job) => job,
        Err(error) => {
            return Ok(json_error_response(
                warp::http::StatusCode::CONFLICT,
                &error.to_string(),
            ));
        }
    };

    let state_for_job = state.clone();
    let job_id = job.id.clone();
    tokio::spawn(async move {
        run_tester_present_request_job(state_for_job, capability, job_id).await;
    });

    Ok(json_success_response(ActionAcceptedResponse {
        ok: true,
        job_id: job.id.clone(),
        job,
    }))
}

pub async fn handle_stop_tester_present(
    controller_name: String,
    state: AppState,
) -> Result<warp::reply::Response, Infallible> {
    let controller_name = controller_name.to_ascii_lowercase();
    if !state.capabilities.contains_key(&controller_name) {
        return Ok(json_error_response(
            warp::http::StatusCode::NOT_FOUND,
            "unknown controller",
        ));
    }

    let handle = {
        let mut tester_present = state.tester_present.lock().await;
        tester_present.remove(&controller_name)
    };

    let Some(handle) = handle else {
        return Ok(json_error_response(
            warp::http::StatusCode::CONFLICT,
            "persistent tester present is not active for this controller",
        ));
    };

    let job = {
        let mut jobs = state.jobs.write().await;
        jobs.create_background_job(
            &controller_name,
            "tester-present-stop".to_string(),
            "Queued stop persistent tester present".to_string(),
        )
    };
    if let Err(error) = state.publish_jobs_if_changed().await {
        return Ok(json_error_response(
            warp::http::StatusCode::INTERNAL_SERVER_ERROR,
            &error.to_string(),
        ));
    }

    let _ = handle.stop_tx.send(job.id.clone());
    Ok(json_tester_present_state_response(
        TesterPresentStateResponse {
            ok: true,
            enabled: false,
            job_id: Some(job.id.clone()),
            job: Some(job),
        },
        warp::http::StatusCode::OK,
    ))
}

pub async fn handle_tester_present_state(
    controller_name: String,
    state: AppState,
) -> Result<warp::reply::Response, Infallible> {
    let controller_name = controller_name.to_ascii_lowercase();
    if !state.capabilities.contains_key(&controller_name) {
        return Ok(json_error_response(
            warp::http::StatusCode::NOT_FOUND,
            "unknown controller",
        ));
    }

    let enabled = {
        let tester_present = state.tester_present.lock().await;
        tester_present.contains_key(&controller_name)
    };

    Ok(json_tester_present_state_response(
        TesterPresentStateResponse {
            ok: true,
            enabled,
            job_id: None,
            job: None,
        },
        warp::http::StatusCode::OK,
    ))
}

pub fn load_controller_capabilities(
    uds_manifest: &str,
    routine_manifest: &str,
    deploy_targets_manifest: &str,
    can_iface: &str,
) -> Result<BTreeMap<String, ControllerCapability>> {
    debug!(
        "loading controller capabilities from uds_manifest='{}' routine_manifest='{}' deploy_targets_manifest='{}'",
        uds_manifest, routine_manifest, deploy_targets_manifest
    );
    let config = UdsConfig::new(uds_manifest, routine_manifest)?;
    let manual_recovery = load_manual_recovery_config(deploy_targets_manifest)?;
    let mut capabilities = BTreeMap::new();
    for (name, node) in config.nodes {
        let controller_name = name.to_ascii_lowercase();
        if node.request_id == 0 || node.response_id == 0 {
            continue;
        }
        if !is_supported_controller(&controller_name) {
            info!("ignoring unsupported controller '{controller_name}' from UDS manifest");
            continue;
        }

        let routines = node
            .routines
            .into_iter()
            .map(|(routine_name, routine)| RoutineCapability {
                label: humanize_identifier(&routine_name),
                name: routine_name,
                id_hex: format!("0x{:04X}", routine.id),
            })
            .collect::<Vec<_>>();

        capabilities.insert(
            controller_name.clone(),
            ControllerCapability {
                name: controller_name.clone(),
                request_id: node.request_id,
                response_id: node.response_id,
                uds_iface: can_iface.to_string(),
                supports_manual_recovery: manual_recovery.contains_key(&controller_name),
                requires_manual_recovery: manual_recovery
                    .get(&controller_name)
                    .copied()
                    .unwrap_or(false),
                sessions: default_session_options(),
                resets: default_reset_options(),
                routines,
            },
        );
    }
    Ok(capabilities)
}

fn load_manual_recovery_config(manifest_path: &str) -> Result<BTreeMap<String, bool>> {
    let raw = match fs::read_to_string(manifest_path) {
        Ok(raw) => raw,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            warn!(
                "deploy targets manifest '{}' not found; manual recovery controls disabled",
                manifest_path
            );
            return Ok(BTreeMap::new());
        }
        Err(error) => {
            return Err(error)
                .with_context(|| format!("reading deploy targets manifest '{}'", manifest_path));
        }
    };

    let manifest: DeployTargetsManifest = serde_yaml::from_str(&raw)
        .with_context(|| format!("parsing deploy targets manifest '{}'", manifest_path))?;

    Ok(manifest
        .targets
        .into_iter()
        .filter_map(|(node, target)| {
            if target.kind == "uds" {
                Some((node.to_ascii_lowercase(), target.requires_manual_recovery))
            } else {
                None
            }
        })
        .collect())
}

pub fn is_supported_controller(controller_name: &str) -> bool {
    SUPPORTED_CONTROLLERS.contains(&controller_name)
}

pub fn tracked_controller_names() -> Vec<String> {
    SUPPORTED_CONTROLLERS
        .iter()
        .map(|controller| controller.to_string())
        .collect()
}

pub fn default_session_options() -> Vec<DiagnosticSessionOption> {
    vec![
        DiagnosticSessionOption {
            key: "default".to_string(),
            label: "Default".to_string(),
        },
        DiagnosticSessionOption {
            key: "extended".to_string(),
            label: "Extended".to_string(),
        },
        DiagnosticSessionOption {
            key: "programming".to_string(),
            label: "Programming".to_string(),
        },
        DiagnosticSessionOption {
            key: "safety-system".to_string(),
            label: "Safety Diagnostic".to_string(),
        },
    ]
}

fn default_reset_options() -> Vec<ResetOption> {
    vec![
        ResetOption {
            key: "hard".to_string(),
            label: "Hard".to_string(),
        },
        ResetOption {
            key: "soft".to_string(),
            label: "Soft".to_string(),
        },
    ]
}

fn humanize_identifier(value: &str) -> String {
    if value.is_empty() {
        return String::new();
    }

    let mut out = String::with_capacity(value.len() + 4);
    let mut previous_was_lower = false;
    for ch in value.chars() {
        if ch == '_' || ch == '-' {
            out.push(' ');
            previous_was_lower = false;
            continue;
        }
        if ch.is_uppercase() && previous_was_lower {
            out.push(' ');
        }
        if out.is_empty() {
            out.push(ch.to_ascii_uppercase());
        } else {
            out.push(ch);
        }
        previous_was_lower = ch.is_ascii_lowercase();
    }
    out
}

fn parse_session_key(session: &str) -> Result<DiagnosticSessionKind> {
    match session {
        "default" => Ok(DiagnosticSessionKind::Default),
        "extended" => Ok(DiagnosticSessionKind::Extended),
        "programming" => Ok(DiagnosticSessionKind::Programming),
        "safety-system" => Ok(DiagnosticSessionKind::SafetySystem),
        _ => Err(anyhow::anyhow!(
            "unsupported diagnostic session '{session}'"
        )),
    }
}

fn parse_routine_action(action: &str) -> Result<RoutineControlAction> {
    match action {
        "start" => Ok(RoutineControlAction::Start),
        "stop" => Ok(RoutineControlAction::Stop),
        "result" | "get-result" => Ok(RoutineControlAction::GetResult),
        _ => Err(anyhow::anyhow!("unsupported routine action '{action}'")),
    }
}

fn routine_operation_key(action: RoutineControlAction) -> &'static str {
    match action {
        RoutineControlAction::Start => "routine-start",
        RoutineControlAction::Stop => "routine-stop",
        RoutineControlAction::GetResult => "routine-result",
    }
}

fn routine_action_present_participle(action: RoutineControlAction) -> &'static str {
    match action {
        RoutineControlAction::Start => "Starting",
        RoutineControlAction::Stop => "Stopping",
        RoutineControlAction::GetResult => "Getting result for",
    }
}

fn parse_hex_payload(input: Option<&str>) -> Result<Option<Vec<u8>>> {
    let Some(input) = input.map(str::trim) else {
        return Ok(None);
    };
    if input.is_empty() {
        return Ok(None);
    }

    let normalized = input.replace([' ', '\n', '\r', '\t', ','], "");
    if normalized.len() % 2 != 0 {
        return Err(anyhow::anyhow!(
            "routine payload must contain an even number of hex digits"
        ));
    }

    let mut bytes = Vec::with_capacity(normalized.len() / 2);
    for chunk in normalized.as_bytes().chunks(2) {
        let text = std::str::from_utf8(chunk)?;
        bytes.push(
            u8::from_str_radix(text, 16)
                .with_context(|| format!("invalid hex byte '{text}' in routine payload"))?,
        );
    }
    Ok(Some(bytes))
}

fn parse_reset_key(reset: &str) -> Result<SupportedResetTypes> {
    match reset {
        "hard" => Ok(SupportedResetTypes::Hard),
        "soft" => Ok(SupportedResetTypes::Soft),
        _ => Err(anyhow::anyhow!("unsupported reset type '{reset}'")),
    }
}

async fn receive_flash_upload(form: FormData) -> Result<FlashUpload> {
    let mut parts = form;
    while let Some(part_result) = parts.next().await {
        let part = part_result?;
        if part.name() != "firmware" {
            continue;
        }
        return save_flash_upload(part).await;
    }

    Err(anyhow::anyhow!("firmware file is required"))
}

async fn save_flash_upload(part: Part) -> Result<FlashUpload> {
    let filename = part
        .filename()
        .map(str::to_string)
        .ok_or_else(|| anyhow::anyhow!("firmware filename is required"))?;
    let display_name = sanitize_upload_name(&filename);
    if display_name.is_empty() {
        return Err(anyhow::anyhow!("firmware filename is invalid"));
    }

    static NEXT_UPLOAD_ID: AtomicU64 = AtomicU64::new(0);
    let temp_name = format!(
        "dashboard-flash-{}-{}-{}",
        std::process::id(),
        NEXT_UPLOAD_ID.fetch_add(1, Ordering::Relaxed),
        display_name
    );
    let path = std::env::temp_dir().join(temp_name);
    let mut file = tokio::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .await
        .with_context(|| format!("creating firmware upload '{}'", path.display()))?;

    let mut total_bytes = 0usize;
    let mut stream = part.stream();
    let write_result: Result<()> = async {
        while let Some(chunk_result) = stream.next().await {
            let chunk = chunk_result?;
            let bytes = chunk.chunk();
            total_bytes = total_bytes.saturating_add(bytes.len());
            file.write_all(bytes).await?;
        }
        file.flush().await?;
        Ok(())
    }
    .await;

    if let Err(error) = write_result {
        drop(file);
        let _ = tokio::fs::remove_file(&path).await;
        return Err(error).with_context(|| format!("writing firmware upload '{}'", path.display()));
    }

    if total_bytes == 0 {
        drop(file);
        let _ = tokio::fs::remove_file(&path).await;
        return Err(anyhow::anyhow!("firmware upload is empty"));
    }

    Ok(FlashUpload { path, display_name })
}

fn sanitize_upload_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    base.chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '.' || ch == '-' || ch == '_' {
                ch
            } else {
                '_'
            }
        })
        .collect()
}

async fn create_job(
    state: &AppState,
    controller_name: &str,
    operation: &str,
    detail: String,
) -> Result<DashboardJob> {
    let job = {
        let mut jobs = state.jobs.write().await;
        jobs.create_job(controller_name, operation.to_string(), detail)?
    };
    state.publish_jobs_if_changed().await?;
    Ok(job)
}

async fn run_session_job(
    state: AppState,
    capability: ControllerCapability,
    job_id: String,
    session: DiagnosticSessionKind,
) {
    let Some(worker) = state.uds_workers.get(&capability.name).cloned() else {
        let mut jobs = state.jobs.write().await;
        jobs.mark_failed(
            &job_id,
            "UDS worker unavailable for controller".to_string(),
            None,
            None,
        );
        let _ = state.publish_jobs_if_changed().await;
        return;
    };
    info!(
        "starting session job '{}' for controller='{}' session='{:?}' on iface='{}'",
        job_id, capability.name, session, capability.uds_iface
    );
    {
        let mut jobs = state.jobs.write().await;
        jobs.mark_started(
            &job_id,
            format!("Entering {} session", session_key_label(session)),
        );
    }
    let _ = state.publish_jobs_if_changed().await;

    let result = worker.enter_diagnostic_session(session).await;

    match result {
        Ok(response) => {
            let (detail, payload_hex) = format_session_response(response);
            {
                let mut jobs = state.jobs.write().await;
                jobs.mark_succeeded(&job_id, detail, None, payload_hex);
            }
        }
        Err(error) => {
            let mut jobs = state.jobs.write().await;
            jobs.mark_failed(&job_id, error.to_string(), None, None);
        }
    }

    let _ = state.publish_jobs_if_changed().await;
}

async fn run_routine_job(
    state: AppState,
    capability: ControllerCapability,
    job_id: String,
    routine: RoutineCapability,
    action: RoutineControlAction,
    payload: Option<Vec<u8>>,
) {
    let Some(worker) = state.uds_workers.get(&capability.name).cloned() else {
        let mut jobs = state.jobs.write().await;
        jobs.mark_failed(
            &job_id,
            "UDS worker unavailable for controller".to_string(),
            None,
            None,
        );
        let _ = state.publish_jobs_if_changed().await;
        return;
    };
    info!(
        "starting routine {} job '{}' for controller='{}' routine='{}' on iface='{}'",
        action.label(),
        job_id,
        capability.name,
        routine.name,
        capability.uds_iface
    );
    {
        let mut jobs = state.jobs.write().await;
        jobs.mark_started(
            &job_id,
            format!(
                "{} routine {}",
                routine_action_present_participle(action),
                routine.name
            ),
        );
    }
    let _ = state.publish_jobs_if_changed().await;

    let routine_id = match u16::from_str_radix(routine.id_hex.trim_start_matches("0x"), 16) {
        Ok(routine_id) => routine_id,
        Err(error) => {
            {
                let mut jobs = state.jobs.write().await;
                jobs.mark_failed(
                    &job_id,
                    format!("invalid routine id '{}': {}", routine.id_hex, error),
                    None,
                    None,
                );
            }
            let _ = state.publish_jobs_if_changed().await;
            return;
        }
    };

    let result = worker.routine_control(action, routine_id, payload).await;

    match result {
        Ok(response) => {
            let (detail, payload_text, payload_hex) =
                format_routine_response(&routine.name, response);
            {
                let mut jobs = state.jobs.write().await;
                jobs.mark_succeeded(&job_id, detail, payload_text, payload_hex);
            }
        }
        Err(error) => {
            let mut jobs = state.jobs.write().await;
            jobs.mark_failed(&job_id, error.to_string(), None, None);
        }
    }

    let _ = state.publish_jobs_if_changed().await;
}

async fn run_reset_job(
    state: AppState,
    capability: ControllerCapability,
    job_id: String,
    reset_type: SupportedResetTypes,
) {
    let Some(worker) = state.uds_workers.get(&capability.name).cloned() else {
        let mut jobs = state.jobs.write().await;
        jobs.mark_failed(
            &job_id,
            "UDS worker unavailable for controller".to_string(),
            None,
            None,
        );
        let _ = state.publish_jobs_if_changed().await;
        return;
    };
    let reset_label = reset_key_label(&reset_type).to_string();
    info!(
        "starting reset job '{}' for controller='{}' reset='{}' on iface='{}'",
        job_id, capability.name, reset_label, capability.uds_iface
    );
    {
        let mut jobs = state.jobs.write().await;
        jobs.mark_started(&job_id, format!("Performing {reset_label} reset"));
    }
    let _ = state.publish_jobs_if_changed().await;

    let result = worker.reset_node(reset_type).await;

    match result {
        Ok(()) => {
            let mut jobs = state.jobs.write().await;
            jobs.mark_succeeded(
                &job_id,
                format!("{reset_label} reset completed"),
                None,
                None,
            );
        }
        Err(error) => {
            let mut jobs = state.jobs.write().await;
            jobs.mark_failed(&job_id, error.to_string(), None, None);
        }
    }

    let _ = state.publish_jobs_if_changed().await;
}

async fn run_flash_job(
    state: AppState,
    capability: ControllerCapability,
    job_id: String,
    firmware_path: PathBuf,
    firmware_name: String,
) {
    let Some(worker) = state.uds_workers.get(&capability.name).cloned() else {
        let mut jobs = state.jobs.write().await;
        jobs.mark_failed(
            &job_id,
            "UDS worker unavailable for controller".to_string(),
            None,
            None,
        );
        let _ = state.publish_jobs_if_changed().await;
        let _ = fs::remove_file(&firmware_path);
        return;
    };
    info!(
        "starting flash job '{}' for controller='{}' file='{}' on iface='{}'",
        job_id, capability.name, firmware_name, capability.uds_iface
    );
    {
        let mut jobs = state.jobs.write().await;
        jobs.mark_started(&job_id, format!("Flashing ECU with {firmware_name}"));
    }
    let _ = state.publish_jobs_if_changed().await;

    let result = worker
        .download_app_to_target(firmware_path.clone(), false)
        .await;

    {
        let mut jobs = state.jobs.write().await;
        match result {
            Ok(result) => match result.result {
                FlashStatus::DownloadSuccess => jobs.mark_succeeded(
                    &job_id,
                    format!(
                        "Flash completed from {firmware_name} in {:.2}s",
                        result.duration.as_secs_f32()
                    ),
                    None,
                    None,
                ),
                FlashStatus::CrcMatch => jobs.mark_succeeded(
                    &job_id,
                    format!("Flash skipped for {firmware_name}: CRC already matches"),
                    None,
                    None,
                ),
                FlashStatus::Skipped => jobs.mark_succeeded(
                    &job_id,
                    format!("Flash skipped for {firmware_name}"),
                    None,
                    None,
                ),
                FlashStatus::Failed(error) => jobs.mark_failed(
                    &job_id,
                    format!("Flash failed for {firmware_name}: {error}"),
                    None,
                    None,
                ),
            },
            Err(error) => jobs.mark_failed(
                &job_id,
                format!("Flash failed for {firmware_name}: {error}"),
                None,
                None,
            ),
        }
    }
    let _ = state.publish_jobs_if_changed().await;
    let _ = fs::remove_file(&firmware_path);
}

async fn run_manual_recovery_job(
    state: AppState,
    capability: ControllerCapability,
    job_id: String,
) {
    let detail = if capability.requires_manual_recovery {
        "Recovering controller from baseline after manual-recovery gate".to_string()
    } else {
        "Recovering controller from baseline".to_string()
    };
    info!(
        "starting manual recovery job '{}' for controller='{}' via ota-agent discovered from mDNS service '{}'",
        job_id, capability.name, OTA_AGENT_SERVICE_NAME
    );
    {
        let mut jobs = state.jobs.write().await;
        jobs.mark_started(&job_id, detail);
    }
    let _ = state.publish_jobs_if_changed().await;

    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(1))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new());
    let resolved_base_url = match resolve_ota_agent_base_url().await {
        Ok(url) => url,
        Err(error) => {
            let mut jobs = state.jobs.write().await;
            jobs.mark_failed(
                &job_id,
                format!("Failed to discover ota-agent over mDNS: {error}"),
                None,
                None,
            );
            drop(jobs);
            let _ = state.publish_jobs_if_changed().await;
            return;
        }
    };
    let url = format!("{}/ota/revert", resolved_base_url);
    info!(
        "sending manual recovery request for controller='{}' to {}",
        capability.name, url
    );

    match client
        .post(&url)
        .query(&[("node", capability.name.as_str())])
        .send()
        .await
    {
        Ok(response) => {
            let status = response.status();
            info!(
                "manual recovery response for controller='{}' returned HTTP {}",
                capability.name, status
            );
            if status.is_success() {
                match response.text().await {
                    Ok(body) => match serde_json::from_str::<OtaAgentRecoverReply>(&body) {
                        Ok(payload) => {
                            {
                                let mut jobs = state.jobs.write().await;
                                jobs.mark_succeeded(
                                    &job_id,
                                    format!(
                                        "Recovery completed for {} with status {}",
                                        payload.node, payload.status
                                    ),
                                    None,
                                    None,
                                );
                            }
                            let _ = state.publish_jobs_if_changed().await;
                            return;
                        }
                        Err(error) => {
                            let mut jobs = state.jobs.write().await;
                            jobs.mark_failed(
                                &job_id,
                                format!(
                                    "Recovery succeeded from {} but response parsing failed: {}",
                                    resolved_base_url, error
                                ),
                                None,
                                None,
                            );
                        }
                    },
                    Err(error) => {
                        let mut jobs = state.jobs.write().await;
                        jobs.mark_failed(
                            &job_id,
                            format!(
                                "Recovery succeeded from {} but response read failed: {}",
                                resolved_base_url, error
                            ),
                            None,
                            None,
                        );
                    }
                }
            } else {
                let error = ota_agent_error_message(status, response).await;
                let mut jobs = state.jobs.write().await;
                jobs.mark_failed(&job_id, error, None, None);
            }
        }
        Err(error) => {
            let mut jobs = state.jobs.write().await;
            jobs.mark_failed(
                &job_id,
                format!("error sending request for url ({}): {}", url, error),
                None,
                None,
            );
        }
    }

    let _ = state.publish_jobs_if_changed().await;
}

async fn resolve_ota_agent_base_url() -> Result<String> {
    let discovered = tokio::task::spawn_blocking(|| {
        let client = MdnsClient::new(
            None,
            Some(Duration::from_secs(OTA_AGENT_DISCOVERY_TIMEOUT_SECS)),
        )?;
        client.discover(DiscoveryFilter {
            service_type: Some(OTA_AGENT_SERVICE_NAME.to_string()),
            host_name: None,
        })
    })
    .await
    .context("joining mDNS discovery task")?
    .context("discovering ota-agent service")?;

    let address = discovered
        .addresses
        .iter()
        .find(|addr| addr.is_ipv4())
        .or_else(|| discovered.addresses.first())
        .copied()
        .context("ota-agent mDNS record had no addresses")?;

    info!(
        "resolved ota-agent mDNS service '{}' to {}:{} (host='{}')",
        OTA_AGENT_SERVICE_NAME, address, discovered.port, discovered.host_name
    );
    Ok(format!("http://{}:{}", address, discovered.port))
}

async fn run_tester_present_job(
    state: AppState,
    capability: ControllerCapability,
    job_id: String,
    stop_rx: oneshot::Receiver<String>,
) {
    let Some(worker) = state.uds_workers.get(&capability.name).cloned() else {
        let mut jobs = state.jobs.write().await;
        jobs.mark_failed(
            &job_id,
            "UDS worker unavailable for controller".to_string(),
            None,
            None,
        );
        let _ = state.publish_jobs_if_changed().await;
        let mut tester_present = state.tester_present.lock().await;
        tester_present.remove(&capability.name);
        return;
    };
    info!(
        "starting persistent tester present job '{}' for controller='{}' on iface='{}'",
        job_id, capability.name, capability.uds_iface
    );
    {
        let mut jobs = state.jobs.write().await;
        jobs.mark_started(&job_id, "Starting persistent tester present".to_string());
    }
    let _ = state.publish_jobs_if_changed().await;

    match worker.start_persistent_tp().await {
        Ok(()) => {
            {
                let mut jobs = state.jobs.write().await;
                jobs.mark_started(&job_id, "Persistent tester present active".to_string());
            }
            let _ = state.publish_jobs_if_changed().await;

            let stop_job_id = match stop_rx.await {
                Ok(stop_job_id) => stop_job_id,
                Err(_) => {
                    {
                        let mut jobs = state.jobs.write().await;
                        jobs.mark_failed(
                            &job_id,
                            "Persistent tester present ended unexpectedly".to_string(),
                            None,
                            None,
                        );
                    }
                    let _ = state.publish_jobs_if_changed().await;
                    let mut tester_present = state.tester_present.lock().await;
                    tester_present.remove(&capability.name);
                    return;
                }
            };
            {
                let mut jobs = state.jobs.write().await;
                jobs.mark_started(
                    &stop_job_id,
                    "Stopping persistent tester present".to_string(),
                );
            }
            let _ = state.publish_jobs_if_changed().await;

            if let Err(error) = worker.stop_persistent_tp().await {
                {
                    let mut jobs = state.jobs.write().await;
                    jobs.mark_failed(
                        &stop_job_id,
                        format!("failed to stop persistent tester present: {error}"),
                        None,
                        None,
                    );
                    jobs.mark_failed(
                        &job_id,
                        format!("failed to stop persistent tester present: {error}"),
                        None,
                        None,
                    );
                }
                let _ = state.publish_jobs_if_changed().await;
            } else {
                {
                    let mut jobs = state.jobs.write().await;
                    jobs.mark_succeeded(
                        &stop_job_id,
                        "Persistent tester present stop completed".to_string(),
                        None,
                        None,
                    );
                    jobs.mark_succeeded(
                        &job_id,
                        "Persistent tester present stopped".to_string(),
                        None,
                        None,
                    );
                }
                let _ = state.publish_jobs_if_changed().await;
            }
        }
        Err(error) => {
            {
                let mut jobs = state.jobs.write().await;
                jobs.mark_failed(
                    &job_id,
                    format!("failed to start persistent tester present: {error}"),
                    None,
                    None,
                );
            }
            let _ = state.publish_jobs_if_changed().await;
        }
    }

    let mut tester_present = state.tester_present.lock().await;
    tester_present.remove(&capability.name);
    let _ = state.publish_jobs_if_changed().await;
}

async fn run_tester_present_request_job(
    state: AppState,
    capability: ControllerCapability,
    job_id: String,
) {
    let Some(worker) = state.uds_workers.get(&capability.name).cloned() else {
        let mut jobs = state.jobs.write().await;
        jobs.mark_failed(
            &job_id,
            "UDS worker unavailable for controller".to_string(),
            None,
            None,
        );
        let _ = state.publish_jobs_if_changed().await;
        return;
    };
    info!(
        "starting tester present request job '{}' for controller='{}' on iface='{}'",
        job_id, capability.name, capability.uds_iface
    );
    {
        let mut jobs = state.jobs.write().await;
        jobs.mark_started(&job_id, "Sending tester present with response".to_string());
    }
    let _ = state.publish_jobs_if_changed().await;

    match worker.tester_present(true).await {
        Ok(response) => {
            let (detail, payload_hex) = format_tester_present_response(&response);
            let mut jobs = state.jobs.write().await;
            jobs.mark_succeeded(&job_id, detail, None, payload_hex);
        }
        Err(error) => {
            let mut jobs = state.jobs.write().await;
            jobs.mark_failed(&job_id, error.to_string(), None, None);
        }
    }

    let _ = state.publish_jobs_if_changed().await;
}

fn session_key_label(session: DiagnosticSessionKind) -> &'static str {
    match session {
        DiagnosticSessionKind::Default => "Default",
        DiagnosticSessionKind::Programming => "Programming",
        DiagnosticSessionKind::Extended => "Extended",
        DiagnosticSessionKind::SafetySystem => "Safety System",
    }
}

fn reset_key_label(reset: &SupportedResetTypes) -> &'static str {
    match reset {
        SupportedResetTypes::Hard => "Hard",
        SupportedResetTypes::Soft => "Soft",
    }
}

fn format_session_response(response: DiagnosticSessionResponse) -> (String, Option<String>) {
    match response {
        DiagnosticSessionResponse::Positive {
            session, payload, ..
        } => (
            format!("Entered {} session", session_key_label(session)),
            (!payload.is_empty()).then(|| hex_string(&payload)),
        ),
        DiagnosticSessionResponse::Negative {
            session,
            nrc,
            description,
            payload,
            ..
        } => (
            format!(
                "{} session rejected: NRC 0x{:02X} ({})",
                session_key_label(session),
                nrc,
                description
            ),
            (!payload.is_empty()).then(|| hex_string(&payload)),
        ),
    }
}

fn format_tester_present_response(response: &[u8]) -> (String, Option<String>) {
    if response.is_empty() {
        return ("Tester present sent".to_string(), None);
    }

    if response[0] == 0x7F {
        if response.len() >= 3 {
            return (
                format!("Tester present rejected: NRC 0x{:02X}", response[2]),
                Some(hex_string(response)),
            );
        }
        return (
            "Tester present rejected: malformed negative response".to_string(),
            Some(hex_string(response)),
        );
    }

    if response[0] == 0x7E {
        return (
            "Tester present acknowledged".to_string(),
            Some(hex_string(response)),
        );
    }

    (
        format!(
            "Unexpected tester present response SID 0x{:02X}",
            response[0]
        ),
        Some(hex_string(response)),
    )
}

fn format_routine_response(
    routine_name: &str,
    response: RoutineControlResponse,
) -> (String, Option<String>, Option<String>) {
    match response {
        RoutineControlResponse::Positive {
            action,
            text,
            payload,
            ..
        } => (
            format!(
                "Routine '{}' {} completed successfully",
                routine_name,
                action.label()
            ),
            text,
            (!payload.is_empty()).then(|| hex_string(&payload)),
        ),
        RoutineControlResponse::Negative {
            action,
            nrc,
            description,
            payload,
            text,
            ..
        } => (
            format!(
                "Routine '{}' {} rejected: NRC 0x{:02X} ({})",
                routine_name,
                action.label(),
                nrc,
                description
            ),
            text,
            (!payload.is_empty()).then(|| hex_string(&payload)),
        ),
    }
}

fn hex_string(payload: &[u8]) -> String {
    payload
        .iter()
        .map(|byte| format!("{byte:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

async fn ota_agent_error_message(status: HttpStatusCode, response: reqwest::Response) -> String {
    match response.text().await {
        Ok(body) => match serde_json::from_str::<OtaAgentErrorReply>(&body) {
            Ok(payload) => payload
                .error
                .filter(|value| !value.is_empty())
                .map(|error| format!("Manual recovery failed ({status}): {error}"))
                .unwrap_or_else(|| format!("Manual recovery failed with status {status}")),
            Err(_) => format!("Manual recovery failed with status {status}"),
        },
        Err(_) => format!("Manual recovery failed with status {status}"),
    }
}

fn json_success_response(body: ActionAcceptedResponse) -> warp::reply::Response {
    warp::reply::with_status(warp::reply::json(&body), warp::http::StatusCode::ACCEPTED)
        .into_response()
}

fn json_jobs_response(body: JobsSnapshot) -> warp::reply::Response {
    warp::reply::with_status(warp::reply::json(&body), warp::http::StatusCode::OK).into_response()
}

fn json_tester_present_state_response(
    body: TesterPresentStateResponse,
    status: warp::http::StatusCode,
) -> warp::reply::Response {
    warp::reply::with_status(warp::reply::json(&body), status).into_response()
}

fn json_current_session_response(body: CurrentSessionResponse) -> warp::reply::Response {
    warp::reply::with_status(warp::reply::json(&body), warp::http::StatusCode::OK).into_response()
}
