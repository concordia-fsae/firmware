use std::collections::BTreeSet;
use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use chrono::{DateTime, SecondsFormat, Utc};
use log::{debug, info, warn};
use serde::{Deserialize, Serialize};
use tokio::sync::{Mutex, broadcast};
use warp::Reply;
use warp::sse::Event;

use crate::responses::{format_anyhow_chain, json_error_response, render_template_response};
use crate::state::AppState;
use crate::time::now_ns;

pub const DEFAULT_NOTES_LIMIT: usize = 50;
pub const MAX_NOTES_LIMIT: usize = 200;
pub const MAX_NOTE_TEXT_BYTES: usize = 32 * 1024;
pub const MAX_NOTE_SUBSYSTEM_BYTES: usize = 128;
pub const NOTES_QUERY_RANGE: &str = "-3650d";

#[derive(Debug, Clone)]
pub struct InfluxNotesConfig {
    pub url: String,
    pub token: String,
    pub org: String,
    pub bucket: String,
}

#[derive(Clone)]
pub struct InfluxNotesClient {
    config: InfluxNotesConfig,
    http: reqwest::Client,
    bucket_ready: Arc<Mutex<bool>>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct NotesQuery {
    subsystem: Option<String>,
    limit: Option<usize>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateNoteRequest {
    subsystem: String,
    text: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CarNote {
    subsystem: String,
    text: String,
    logged_at_ms: u64,
    logged_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct NotesResponse {
    ok: bool,
    influx_configured: bool,
    bucket: String,
    subsystems: Vec<String>,
    notes: Vec<CarNote>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CreateNoteResponse {
    ok: bool,
    bucket: String,
    subsystems: Vec<String>,
    note: CarNote,
}

#[derive(Debug, Clone, Serialize)]
struct NoteCreatedEvent {
    note: CarNote,
    subsystems: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct InfluxBucketsResponse {
    #[serde(default)]
    buckets: Vec<InfluxBucketInfo>,
}

#[derive(Debug, Deserialize)]
struct InfluxBucketInfo {
    name: String,
}

#[derive(Debug, Deserialize)]
struct InfluxOrgsResponse {
    #[serde(default)]
    orgs: Vec<InfluxOrgInfo>,
}

#[derive(Debug, Deserialize)]
struct InfluxOrgInfo {
    id: String,
    name: String,
}

impl InfluxNotesClient {
    pub fn new(config: InfluxNotesConfig) -> Result<Self> {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(8))
            .build()
            .context("building Influx notes HTTP client")?;
        Ok(Self {
            config,
            http,
            bucket_ready: Arc::new(Mutex::new(false)),
        })
    }

    async fn write_note(&self, note: &CarNote, timestamp_ns: u64) -> Result<()> {
        self.ensure_bucket_once().await;

        let mut line = String::new();
        append_influx_key(&mut line, &note.subsystem);
        line.push_str(",source=dashboard text=");
        let encoded_text = serde_json::to_string(&note.text).context("encoding note text")?;
        append_influx_string_field(&mut line, &encoded_text);
        line.push(' ');
        line.push_str(&timestamp_ns.to_string());

        let response = self
            .http
            .post(self.influx_url("/api/v2/write"))
            .query(&[
                ("org", self.config.org.as_str()),
                ("bucket", self.config.bucket.as_str()),
                ("precision", "ns"),
            ])
            .bearer_auth(&self.config.token)
            .header(reqwest::header::CONTENT_TYPE, "text/plain; charset=utf-8")
            .body(line)
            .send()
            .await
            .context("sending note to Influx")?;

        let status = response.status();
        if !status.is_success() {
            let body = response.text().await.unwrap_or_default();
            return Err(anyhow::anyhow!("Influx write failed ({status}): {body}"));
        }

        let mut bucket_ready = self.bucket_ready.lock().await;
        *bucket_ready = true;
        Ok(())
    }

    async fn query_notes(&self, subsystem: Option<&str>, limit: usize) -> Result<Vec<CarNote>> {
        self.ensure_bucket_once().await;

        let mut flux = format!(
            "from(bucket: {})\n  |> range(start: {})\n  |> filter(fn: (r) => r._field == \"text\")\n",
            flux_string_literal(&self.config.bucket),
            NOTES_QUERY_RANGE
        );
        if let Some(subsystem) = subsystem {
            flux.push_str("  |> filter(fn: (r) => r._measurement == ");
            flux.push_str(&flux_string_literal(subsystem));
            flux.push_str(")\n");
        }
        flux.push_str(
            "  |> keep(columns: [\"_time\", \"_measurement\", \"_value\"])\n  |> group()\n  |> sort(columns: [\"_time\"], desc: true)\n",
        );
        flux.push_str(&format!("  |> limit(n: {limit})\n"));

        let csv = self.query_flux(&flux).await?;
        parse_notes_csv(&csv)
    }

    pub async fn list_measurements(&self) -> Result<Vec<String>> {
        self.ensure_bucket_once().await;

        let flux = format!(
            "import \"influxdata/influxdb/schema\"\nschema.measurements(bucket: {})\n",
            flux_string_literal(&self.config.bucket)
        );
        let csv = self.query_flux(&flux).await?;
        parse_single_value_csv(&csv)
    }

    async fn query_flux(&self, flux: &str) -> Result<String> {
        let response = self
            .http
            .post(self.influx_url("/api/v2/query"))
            .query(&[("org", self.config.org.as_str())])
            .bearer_auth(&self.config.token)
            .header(reqwest::header::ACCEPT, "application/csv")
            .header(reqwest::header::CONTENT_TYPE, "application/vnd.flux")
            .body(flux.to_string())
            .send()
            .await
            .context("querying Influx")?;

        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(anyhow::anyhow!("Influx query failed ({status}): {body}"));
        }

        Ok(body)
    }

    async fn ensure_bucket_once(&self) {
        let mut bucket_ready = self.bucket_ready.lock().await;
        if *bucket_ready {
            return;
        }
        match self.ensure_bucket_exists().await {
            Ok(()) => {
                *bucket_ready = true;
            }
            Err(error) => {
                warn!(
                    "failed to ensure Influx notes bucket '{}' exists: {error}",
                    self.config.bucket
                );
            }
        }
    }

    async fn ensure_bucket_exists(&self) -> Result<()> {
        if self.bucket_exists().await? {
            return Ok(());
        }

        let org_id = self
            .lookup_org_id()
            .await?
            .ok_or_else(|| anyhow::anyhow!("Influx org '{}' not found", self.config.org))?;
        let body = serde_json::to_string(&serde_json::json!({
            "orgID": org_id,
            "name": self.config.bucket,
            "retentionRules": [],
        }))
        .context("encoding Influx bucket create request")?;
        let response = self
            .http
            .post(self.influx_url("/api/v2/buckets"))
            .bearer_auth(&self.config.token)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(body)
            .send()
            .await
            .context("creating Influx notes bucket")?;

        let status = response.status();
        if status.is_success() || status == reqwest::StatusCode::CONFLICT {
            return Ok(());
        }

        let body = response.text().await.unwrap_or_default();
        Err(anyhow::anyhow!(
            "Influx bucket create failed ({status}): {body}"
        ))
    }

    async fn bucket_exists(&self) -> Result<bool> {
        let response = self
            .http
            .get(self.influx_url("/api/v2/buckets"))
            .query(&[
                ("org", self.config.org.as_str()),
                ("name", self.config.bucket.as_str()),
            ])
            .bearer_auth(&self.config.token)
            .send()
            .await
            .context("checking Influx notes bucket")?;

        let status = response.status();
        if !status.is_success() {
            let body = response.text().await.unwrap_or_default();
            return Err(anyhow::anyhow!(
                "Influx bucket lookup failed ({status}): {body}"
            ));
        }

        let body = response.text().await.unwrap_or_default();
        let body = serde_json::from_str::<InfluxBucketsResponse>(&body)
            .context("decoding Influx bucket lookup response")?;
        Ok(body
            .buckets
            .iter()
            .any(|bucket| bucket.name == self.config.bucket))
    }

    async fn lookup_org_id(&self) -> Result<Option<String>> {
        let response = self
            .http
            .get(self.influx_url("/api/v2/orgs"))
            .query(&[("org", self.config.org.as_str())])
            .bearer_auth(&self.config.token)
            .send()
            .await
            .context("looking up Influx org")?;

        let status = response.status();
        if !status.is_success() {
            let body = response.text().await.unwrap_or_default();
            return Err(anyhow::anyhow!(
                "Influx org lookup failed ({status}): {body}"
            ));
        }

        let body = response.text().await.unwrap_or_default();
        let body = serde_json::from_str::<InfluxOrgsResponse>(&body)
            .context("decoding Influx org lookup response")?;
        Ok(body
            .orgs
            .into_iter()
            .find(|org| org.name == self.config.org)
            .map(|org| org.id))
    }

    fn influx_url(&self, path: &str) -> String {
        format!("{}{}", self.config.url.trim_end_matches('/'), path)
    }
}

pub async fn handle_notes(state: AppState) -> Result<warp::reply::Response, Infallible> {
    debug!("serving notes page");
    Ok(render_template_response(
        state.page_renderer.render_notes(),
        warp::http::StatusCode::OK,
    ))
}

pub async fn handle_list_notes(
    query: NotesQuery,
    state: AppState,
) -> Result<warp::reply::Response, Infallible> {
    let subsystem = match query.subsystem.as_deref().map(normalize_note_subsystem) {
        Some(Ok(subsystem)) => Some(subsystem),
        Some(Err(error)) => {
            return Ok(json_error_response(
                warp::http::StatusCode::BAD_REQUEST,
                &error.to_string(),
            ));
        }
        None => None,
    };
    let limit = query
        .limit
        .unwrap_or(DEFAULT_NOTES_LIMIT)
        .clamp(1, MAX_NOTES_LIMIT);
    let subsystems = state.notes_subsystems().await;

    let notes = if let Some(client) = state.notes_influx.as_ref() {
        match client.query_notes(subsystem.as_deref(), limit).await {
            Ok(notes) => notes,
            Err(error) => {
                warn!("failed to query Influx notes: {error}");
                return Ok(json_error_response(
                    warp::http::StatusCode::BAD_GATEWAY,
                    &format!("failed to query notes: {}", format_anyhow_chain(&error)),
                ));
            }
        }
    } else {
        Vec::new()
    };

    Ok(json_notes_response(NotesResponse {
        ok: true,
        influx_configured: state.notes_influx.is_some(),
        bucket: state.notes_bucket.clone(),
        subsystems,
        notes,
    }))
}

pub async fn handle_create_note(
    request: CreateNoteRequest,
    state: AppState,
) -> Result<warp::reply::Response, Infallible> {
    let subsystem = match normalize_note_subsystem(&request.subsystem) {
        Ok(subsystem) => subsystem,
        Err(error) => {
            return Ok(json_error_response(
                warp::http::StatusCode::BAD_REQUEST,
                &error.to_string(),
            ));
        }
    };
    let text = match normalize_note_text(request.text) {
        Ok(text) => text,
        Err(error) => {
            return Ok(json_error_response(
                warp::http::StatusCode::BAD_REQUEST,
                &error.to_string(),
            ));
        }
    };
    let Some(client) = state.notes_influx.as_ref() else {
        return Ok(json_error_response(
            warp::http::StatusCode::SERVICE_UNAVAILABLE,
            "Influx notes are not configured",
        ));
    };

    let logged_at_ns = now_ns();
    let logged_at_ms = logged_at_ns / 1_000_000;
    let note = CarNote {
        subsystem,
        text,
        logged_at_ms,
        logged_at: note_timestamp_label(logged_at_ms),
    };
    if let Err(error) = client.write_note(&note, logged_at_ns).await {
        warn!("failed to write Influx note: {error}");
        return Ok(json_error_response(
            warp::http::StatusCode::BAD_GATEWAY,
            &format!("failed to write note: {}", format_anyhow_chain(&error)),
        ));
    }

    let mut subsystems = state.notes_subsystems().await;
    if !subsystems.contains(&note.subsystem) {
        subsystems.push(note.subsystem.clone());
        subsystems.sort();
    }

    if let Ok(payload) = serde_json::to_string(&NoteCreatedEvent {
        note: note.clone(),
        subsystems: subsystems.clone(),
    }) {
        let _ = state.notes_events.send(payload);
    }

    Ok(json_create_note_response(CreateNoteResponse {
        ok: true,
        bucket: client.config.bucket.clone(),
        subsystems,
        note,
    }))
}

pub fn handle_notes_events(state: AppState) -> impl Reply {
    info!(
        "notes SSE client connected; subscriber count will become {}",
        state.notes_events.receiver_count() + 1
    );
    let stream = futures::stream::unfold(state.notes_events.subscribe(), |mut rx| async move {
        loop {
            match rx.recv().await {
                Ok(payload) => {
                    return Some((
                        Ok::<Event, Infallible>(Event::default().event("note").data(payload)),
                        rx,
                    ));
                }
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    warn!("notes SSE client lagged behind; requesting reload");
                    return Some((
                        Ok::<Event, Infallible>(Event::default().event("reload").data("{}")),
                        rx,
                    ));
                }
                Err(broadcast::error::RecvError::Closed) => {
                    info!("notes SSE stream closed");
                    return None;
                }
            }
        }
    });
    warp::sse::reply(warp::sse::keep_alive().stream(stream))
}

fn normalize_note_subsystem(value: &str) -> Result<String> {
    let subsystem = value.trim();
    if subsystem.is_empty() {
        return Err(anyhow::anyhow!("subsystem is required"));
    }
    if subsystem.len() > MAX_NOTE_SUBSYSTEM_BYTES {
        return Err(anyhow::anyhow!(
            "subsystem must be at most {MAX_NOTE_SUBSYSTEM_BYTES} bytes"
        ));
    }
    if subsystem.chars().any(char::is_control) {
        return Err(anyhow::anyhow!(
            "subsystem cannot contain control characters"
        ));
    }
    Ok(subsystem.to_string())
}

fn normalize_note_text(value: String) -> Result<String> {
    if value.trim().is_empty() {
        return Err(anyhow::anyhow!("note text is required"));
    }
    if value.len() > MAX_NOTE_TEXT_BYTES {
        return Err(anyhow::anyhow!(
            "note text must be at most {MAX_NOTE_TEXT_BYTES} bytes"
        ));
    }
    Ok(value)
}

fn note_timestamp_label(timestamp_ms: u64) -> String {
    DateTime::<Utc>::from_timestamp_millis(timestamp_ms as i64)
        .unwrap_or_else(Utc::now)
        .to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn append_influx_key(out: &mut String, value: &str) {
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

fn append_influx_string_field(out: &mut String, value: &str) {
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' | '\\' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out.push('"');
}

fn flux_string_literal(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_string())
}

pub fn parse_notes_csv(csv: &str) -> Result<Vec<CarNote>> {
    let (headers, rows) = parse_influx_csv(csv).context("reading Influx notes CSV")?;
    if headers.is_empty() {
        return Ok(Vec::new());
    }
    let time_index = csv_header_index(&headers, "_time")?;
    let measurement_index = csv_header_index(&headers, "_measurement")?;
    let value_index = csv_header_index(&headers, "_value")?;
    let mut notes = Vec::new();

    for record in rows {
        let Some(time) = record.get(time_index).filter(|value| !value.is_empty()) else {
            continue;
        };
        let Some(subsystem) = record
            .get(measurement_index)
            .filter(|value| !value.is_empty())
        else {
            continue;
        };
        let Some(raw_text) = record.get(value_index) else {
            continue;
        };
        let logged_at_ms = parse_influx_timestamp_ms(time).unwrap_or_default();
        notes.push(CarNote {
            subsystem: subsystem.to_string(),
            text: serde_json::from_str::<String>(raw_text).unwrap_or_else(|_| raw_text.to_string()),
            logged_at_ms,
            logged_at: if logged_at_ms == 0 {
                time.to_string()
            } else {
                note_timestamp_label(logged_at_ms)
            },
        });
    }

    Ok(notes)
}

pub fn parse_single_value_csv(csv: &str) -> Result<Vec<String>> {
    let (headers, rows) = parse_influx_csv(csv).context("reading Influx CSV")?;
    if headers.is_empty() {
        return Ok(Vec::new());
    }
    let value_index = csv_header_index(&headers, "_value")?;
    let mut values = BTreeSet::new();
    for record in rows {
        if let Some(value) = record.get(value_index).filter(|value| !value.is_empty()) {
            values.insert(value.to_string());
        }
    }
    Ok(values.into_iter().collect())
}

fn parse_influx_csv(csv: &str) -> Result<(Vec<String>, Vec<Vec<String>>)> {
    let records = parse_csv_records(csv)?;
    let mut records = records
        .into_iter()
        .filter(|record| !record.iter().all(|field| field.is_empty()))
        .filter(|record| !record.first().is_some_and(|field| field.starts_with('#')));

    let Some(headers) = records.next() else {
        return Ok((Vec::new(), Vec::new()));
    };
    let rows = records
        .filter(|record| record != &headers)
        .collect::<Vec<_>>();
    Ok((headers, rows))
}

fn parse_csv_records(csv: &str) -> Result<Vec<Vec<String>>> {
    let mut records = Vec::new();
    let mut record = Vec::new();
    let mut field = String::new();
    let mut chars = csv.chars().peekable();
    let mut in_quotes = false;

    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    field.push('"');
                    chars.next();
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(ch);
            }
            continue;
        }

        match ch {
            '"' if field.is_empty() => {
                in_quotes = true;
            }
            ',' => {
                record.push(std::mem::take(&mut field));
            }
            '\n' => {
                record.push(std::mem::take(&mut field));
                records.push(std::mem::take(&mut record));
            }
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    continue;
                }
                record.push(std::mem::take(&mut field));
                records.push(std::mem::take(&mut record));
            }
            _ => field.push(ch),
        }
    }

    if in_quotes {
        return Err(anyhow::anyhow!("unterminated quoted CSV field"));
    }
    if !field.is_empty() || !record.is_empty() {
        record.push(field);
        records.push(record);
    }

    Ok(records)
}

fn csv_header_index(headers: &[String], name: &str) -> Result<usize> {
    headers
        .iter()
        .position(|header| header.as_str() == name)
        .ok_or_else(|| anyhow::anyhow!("Influx CSV missing '{name}' column"))
}

fn parse_influx_timestamp_ms(value: &str) -> Option<u64> {
    DateTime::parse_from_rfc3339(value)
        .ok()
        .and_then(|timestamp| u64::try_from(timestamp.timestamp_millis()).ok())
}

impl AppState {
    pub async fn notes_subsystems(&self) -> Vec<String> {
        let mut subsystems = BTreeSet::new();
        if let Some(client) = self.notes_influx.as_ref() {
            match client.list_measurements().await {
                Ok(measurements) => subsystems.extend(measurements),
                Err(error) => {
                    warn!("failed to load note subsystem measurements from Influx: {error}")
                }
            }
        }
        subsystems.into_iter().collect()
    }
}

fn json_notes_response(body: NotesResponse) -> warp::reply::Response {
    warp::reply::with_status(warp::reply::json(&body), warp::http::StatusCode::OK).into_response()
}

fn json_create_note_response(body: CreateNoteResponse) -> warp::reply::Response {
    warp::reply::with_status(warp::reply::json(&body), warp::http::StatusCode::CREATED)
        .into_response()
}
