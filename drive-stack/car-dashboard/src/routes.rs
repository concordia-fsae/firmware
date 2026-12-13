use std::collections::BTreeSet;
use std::convert::Infallible;
use std::sync::Arc;

use anyhow::{Context, Result};
use futures::StreamExt;
use log::{info, warn};
use serde::Deserialize;
use tokio::sync::broadcast;
use warp::Filter;
use warp::sse::Event;

use crate::controllers::{
    handle_controller, handle_controller_jobs, handle_current_session, handle_enter_session,
    handle_flash_controller, handle_recover_controller, handle_reset_controller,
    handle_routine_action, handle_send_tester_present, handle_start_tester_present,
    handle_stop_tester_present, handle_tester_present_state,
};
use crate::maps::MapTileQuery;
use crate::maps::{
    MAX_MAP_TILE_UPLOAD_BYTES, handle_commit_map_view, handle_create_map_view,
    handle_delete_map_view, handle_map_debug, handle_map_tile, handle_map_views,
    handle_plan_map_view, handle_upload_map_tile,
};
use crate::models::{DashboardSnapshot, JobsSnapshot};
use crate::notes::{
    MAX_NOTE_SUBSYSTEM_BYTES, MAX_NOTE_TEXT_BYTES, NotesQuery, handle_create_note,
    handle_list_notes, handle_notes, handle_notes_events,
};
use crate::pages::{
    handle_clock, handle_database_redirect, handle_gps, handle_home, handle_hv_pack,
    handle_sicko_mode, handle_sicko_mode_subway_surfers_gif, handle_signal_cache_worker_js,
    handle_signals, handle_uplot_css, handle_uplot_js,
};
use crate::signals::{SignalEventQuery, handle_signal_manifest, signal_events_reply};
use crate::state::{AppState, serialize_dashboard_snapshot_for_controllers};

#[derive(Debug, Clone, Default, Deserialize)]
pub struct DashboardEventQuery {
    #[serde(default)]
    pub controller: Option<String>,
    #[serde(default)]
    pub jobs: Option<bool>,
    #[serde(default)]
    pub initial: Option<bool>,
}

fn parse_controller_filter(value: Option<String>) -> Option<BTreeSet<String>> {
    let controllers = value?
        .split(',')
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .collect::<BTreeSet<_>>();
    (!controllers.is_empty()).then_some(controllers)
}

pub async fn serve(
    state: AppState,
    port: u16,
    database_port: u16,
    database_viewer_token: Option<String>,
) -> Result<()> {
    let state_filter = warp::any().map(move || state.clone());

    let home = warp::path::end()
        .and(warp::get())
        .and(state_filter.clone())
        .and_then(handle_home);

    let signals = warp::path("signals")
        .and(warp::path::end())
        .and(warp::get())
        .and(state_filter.clone())
        .and_then(handle_signals);

    let gps = warp::path("gps")
        .and(warp::path::end())
        .and(warp::get())
        .and(state_filter.clone())
        .and_then(handle_gps);

    let hv_pack = warp::path("hv-pack")
        .and(warp::path::end())
        .and(warp::get())
        .and(state_filter.clone())
        .and_then(handle_hv_pack);

    let sicko_mode = warp::path("sicko-mode")
        .and(warp::path::end())
        .and(warp::get())
        .and(state_filter.clone())
        .map(handle_sicko_mode);

    let notes = warp::path("notes")
        .and(warp::path::end())
        .and(warp::get())
        .and(state_filter.clone())
        .and_then(handle_notes);

    let controller = warp::path!("controllers" / String)
        .and(warp::get())
        .and(state_filter.clone())
        .and_then(handle_controller);

    let database = warp::path("database")
        .and(warp::path::end())
        .and(warp::get())
        .and(warp::header::optional::<String>("host"))
        .map(move |host_header: Option<String>| {
            handle_database_redirect(host_header, database_port, database_viewer_token.as_deref())
        });

    let signal_manifest = warp::path!("api" / "signals" / "manifest")
        .and(warp::get())
        .and(state_filter.clone())
        .and_then(handle_signal_manifest);

    let list_notes = warp::path!("api" / "notes")
        .and(warp::get())
        .and(warp::query::<NotesQuery>())
        .and(state_filter.clone())
        .and_then(handle_list_notes);

    let create_note = warp::path!("api" / "notes")
        .and(warp::post())
        .and(warp::body::content_length_limit(
            (MAX_NOTE_TEXT_BYTES + MAX_NOTE_SUBSYSTEM_BYTES + 1024) as u64,
        ))
        .and(warp::body::json())
        .and(state_filter.clone())
        .and_then(handle_create_note);

    let notes_events = warp::path("notes-events")
        .and(warp::get())
        .and(state_filter.clone())
        .map(handle_notes_events);

    let map_views = warp::path!("api" / "maps" / "views")
        .and(warp::get())
        .and(state_filter.clone())
        .and_then(handle_map_views);

    let map_debug = warp::path!("api" / "maps" / "debug")
        .and(warp::get())
        .and(state_filter.clone())
        .and_then(handle_map_debug);

    let create_map_view = warp::path!("api" / "maps" / "views")
        .and(warp::post())
        .and(warp::body::content_length_limit(32 * 1024))
        .and(warp::body::json())
        .and(state_filter.clone())
        .and_then(handle_create_map_view);

    let delete_map_view = warp::path!("api" / "maps" / "views" / String)
        .and(warp::delete())
        .and(state_filter.clone())
        .and_then(handle_delete_map_view);

    let plan_map_view = warp::path!("api" / "maps" / "views" / "plan")
        .and(warp::post())
        .and(warp::body::content_length_limit(32 * 1024))
        .and(warp::body::json())
        .and(state_filter.clone())
        .and_then(handle_plan_map_view);

    let commit_map_view = warp::path!("api" / "maps" / "views" / "commit")
        .and(warp::post())
        .and(warp::body::content_length_limit(256 * 1024))
        .and(warp::body::json())
        .and(state_filter.clone())
        .and_then(handle_commit_map_view);

    let map_tile = warp::path!("api" / "maps" / "tiles" / u8 / u32 / u32)
        .and(warp::get())
        .and(warp::query::<MapTileQuery>())
        .and(state_filter.clone())
        .and_then(handle_map_tile);

    let upload_map_tile = warp::path!("api" / "maps" / "tiles" / u8 / u32 / u32)
        .and(warp::put())
        .and(warp::query::<MapTileQuery>())
        .and(warp::body::content_length_limit(MAX_MAP_TILE_UPLOAD_BYTES))
        .and(warp::body::bytes())
        .and(state_filter.clone())
        .and_then(handle_upload_map_tile);

    let uplot_js = warp::path!("assets" / "uPlot.iife.min.js")
        .and(warp::get())
        .map(handle_uplot_js);

    let uplot_css = warp::path!("assets" / "uPlot.min.css")
        .and(warp::get())
        .map(handle_uplot_css);

    let signal_cache_worker_js = warp::path!("assets" / "signal-cache-worker.js")
        .and(warp::get())
        .map(handle_signal_cache_worker_js);

    let sicko_mode_subway_surfers_gif = warp::path!("assets" / "sicko-mode-subway-surfers.gif")
        .and(warp::get())
        .map(handle_sicko_mode_subway_surfers_gif);

    let enter_session = warp::path!("api" / "controllers" / String / "session")
        .and(warp::post())
        .and(warp::body::form())
        .and(state_filter.clone())
        .and_then(handle_enter_session);

    let read_current_session = warp::path!("api" / "controllers" / String / "current-session")
        .and(warp::get())
        .and(state_filter.clone())
        .and_then(handle_current_session);

    let routine_action = warp::path!("api" / "controllers" / String / "routines" / String / String)
        .and(warp::post())
        .and(warp::body::form())
        .and(state_filter.clone())
        .and_then(handle_routine_action);

    let reset_controller = warp::path!("api" / "controllers" / String / "reset")
        .and(warp::post())
        .and(warp::body::form())
        .and(state_filter.clone())
        .and_then(handle_reset_controller);

    let flash_controller = warp::path!("api" / "controllers" / String / "flash")
        .and(warp::post())
        .and(warp::multipart::form().max_length(64 * 1024 * 1024))
        .and(state_filter.clone())
        .and_then(handle_flash_controller);

    let recover_controller = warp::path!("api" / "controllers" / String / "recover")
        .and(warp::post())
        .and(state_filter.clone())
        .and_then(handle_recover_controller);

    let start_tester_present = warp::path!("api" / "controllers" / String / "tester-present")
        .and(warp::post())
        .and(state_filter.clone())
        .and_then(handle_start_tester_present);

    let send_tester_present =
        warp::path!("api" / "controllers" / String / "tester-present" / "request")
            .and(warp::post())
            .and(state_filter.clone())
            .and_then(handle_send_tester_present);

    let stop_tester_present = warp::path!("api" / "controllers" / String / "tester-present")
        .and(warp::delete())
        .and(state_filter.clone())
        .and_then(handle_stop_tester_present);

    let tester_present_state = warp::path!("api" / "controllers" / String / "tester-present")
        .and(warp::get())
        .and(state_filter.clone())
        .and_then(handle_tester_present_state);

    let controller_jobs = warp::path!("api" / "controllers" / String / "jobs")
        .and(warp::get())
        .and(state_filter.clone())
        .and_then(handle_controller_jobs);

    let signal_events_with_query = warp::path("signal-events")
        .and(warp::get())
        .and(warp::query::<SignalEventQuery>())
        .and(state_filter.clone())
        .map(|query: SignalEventQuery, state: AppState| {
            let selected_ids = query
                .signals
                .split(',')
                .filter(|value| !value.is_empty())
                .map(str::to_string)
                .collect::<BTreeSet<_>>();
            signal_events_reply(state, selected_ids)
        });

    let clock = warp::path!("api" / "clock")
        .and(warp::get())
        .map(handle_clock);

    let events = warp::path("events")
        .and(warp::get())
        .and(warp::query::<DashboardEventQuery>())
        .and(state_filter.clone())
        .map(|query: DashboardEventQuery, state: AppState| {
            let controller_filter = Arc::new(parse_controller_filter(query.controller));
            let include_jobs = query.jobs.unwrap_or(true);
            let include_initial = query.initial.unwrap_or(true);
            let state_for_state_updates = state.clone();
            let state_for_job_updates = state.clone();
            let state_events = state.state_events.clone();
            let job_events = state.job_events.clone();
            info!(
                "SSE client connected; subscriber count will become {}",
                state_events.receiver_count() + 1
            );
            let initial_state = futures::stream::once({
                let state = state.clone();
                let controller_filter = controller_filter.clone();
                async move {
                    if !include_initial {
                        return None;
                    }
                    let payload = state
                        .state_payload(controller_filter.as_ref().as_ref())
                        .await
                        .unwrap_or_else(|_| {
                            serde_json::to_string(&DashboardSnapshot {
                                controllers: Vec::new(),
                            })
                            .unwrap()
                        });
                    Some(Ok::<Event, Infallible>(
                        Event::default().event("state").data(payload),
                    ))
                }
            })
            .filter_map(|event| async move { event });

            let initial_jobs = futures::stream::once({
                let state = state.clone();
                async move {
                    if !include_initial || !include_jobs {
                        return None;
                    }
                    let payload = state.jobs_payload().await.unwrap_or_else(|_| {
                        serde_json::to_string(&JobsSnapshot { jobs: Vec::new() }).unwrap()
                    });
                    Some(Ok::<Event, Infallible>(
                        Event::default().event("jobs").data(payload),
                    ))
                }
            })
            .filter_map(|event| async move { event });

            let state_updates = futures::stream::unfold(
                (state_events.subscribe(), controller_filter.clone()),
                move |(mut rx, controller_filter)| {
                    let state = state_for_state_updates.clone();
                    async move {
                        loop {
                            match rx.recv().await {
                                Ok(update) => {
                                    let payload = match controller_filter.as_ref().as_ref() {
                                        Some(controller_names) => {
                                            serialize_dashboard_snapshot_for_controllers(
                                                &update.snapshot,
                                                controller_names,
                                            )
                                        }
                                        None => update.json.to_string(),
                                    };
                                    return Some((
                                        Ok::<Event, Infallible>(
                                            Event::default().event("state").data(payload),
                                        ),
                                        (rx, controller_filter),
                                    ));
                                }
                                Err(broadcast::error::RecvError::Lagged(_)) => {
                                    warn!("SSE client lagged behind; resending latest snapshot");
                                    let payload = state
                                        .state_payload(controller_filter.as_ref().as_ref())
                                        .await
                                        .unwrap_or_else(|_| {
                                            serde_json::to_string(&DashboardSnapshot {
                                                controllers: Vec::new(),
                                            })
                                            .unwrap()
                                        });
                                    return Some((
                                        Ok::<Event, Infallible>(
                                            Event::default().event("state").data(payload),
                                        ),
                                        (rx, controller_filter),
                                    ));
                                }
                                Err(broadcast::error::RecvError::Closed) => {
                                    info!("SSE stream closed");
                                    return None;
                                }
                            }
                        }
                    }
                },
            );

            let job_updates =
                futures::stream::unfold((include_jobs, job_events.subscribe()), move |state| {
                    let (include_jobs, mut rx) = state;
                    let state = state_for_job_updates.clone();
                    async move {
                        if !include_jobs {
                            return None;
                        }
                        loop {
                            match rx.recv().await {
                                Ok(update) => {
                                    return Some((
                                        Ok::<Event, Infallible>(
                                            Event::default()
                                                .event("jobs")
                                                .data(update.json.to_string()),
                                        ),
                                        (include_jobs, rx),
                                    ));
                                }
                                Err(broadcast::error::RecvError::Lagged(_)) => {
                                    warn!(
                                        "SSE jobs client lagged behind; resending latest snapshot"
                                    );
                                    let payload = state.jobs_payload().await.unwrap_or_else(|_| {
                                        serde_json::to_string(&JobsSnapshot { jobs: Vec::new() })
                                            .unwrap()
                                    });
                                    return Some((
                                        Ok::<Event, Infallible>(
                                            Event::default().event("jobs").data(payload),
                                        ),
                                        (include_jobs, rx),
                                    ));
                                }
                                Err(broadcast::error::RecvError::Closed) => {
                                    info!("jobs SSE stream closed");
                                    return None;
                                }
                            }
                        }
                    }
                });

            let stream = initial_state
                .chain(initial_jobs)
                .chain(state_updates)
                .chain(job_updates);
            warp::sse::reply(warp::sse::keep_alive().stream(stream))
        });

    let health = warp::path("healthz")
        .and(warp::get())
        .map(|| warp::reply::with_status("ok", warp::http::StatusCode::OK));

    let routes = home
        .or(signals)
        .or(gps)
        .or(hv_pack)
        .or(sicko_mode)
        .or(notes)
        .or(controller)
        .or(database)
        .or(signal_manifest)
        .or(list_notes)
        .or(create_note)
        .or(notes_events)
        .or(map_views)
        .or(map_debug)
        .or(create_map_view)
        .or(delete_map_view)
        .or(plan_map_view)
        .or(commit_map_view)
        .or(map_tile)
        .or(upload_map_tile)
        .or(uplot_js)
        .or(uplot_css)
        .or(signal_cache_worker_js)
        .or(sicko_mode_subway_surfers_gif)
        .or(read_current_session)
        .or(enter_session)
        .or(routine_action)
        .or(reset_controller)
        .or(flash_controller)
        .or(recover_controller)
        .or(send_tester_present)
        .or(start_tester_present)
        .or(stop_tester_present)
        .or(tester_present_state)
        .or(controller_jobs)
        .or(signal_events_with_query)
        .or(clock)
        .or(events)
        .or(health);
    let addr = ([0, 0, 0, 0], port);
    info!(
        "starting HTTP server on http://0.0.0.0:{} with routes '/', '/signals', '/gps', '/hv-pack', '/sicko-mode', '/notes', '/database', '/controllers/:name', '/api/signals/manifest', '/api/notes', '/notes-events', '/api/maps/views', '/api/maps/debug', '/api/maps/views/:id', '/api/maps/views/plan', '/api/maps/views/commit', '/api/maps/tiles/:z/:x/:y', '/api/clock', '/assets/uPlot.iife.min.js', '/assets/uPlot.min.css', '/assets/signal-cache-worker.js', '/assets/sicko-mode-subway-surfers.gif', '/api/controllers/:name/current-session', '/api/controllers/:name/session', '/api/controllers/:name/routines/:routine/:action', '/api/controllers/:name/reset', '/api/controllers/:name/flash', '/api/controllers/:name/recover', '/api/controllers/:name/tester-present', '/api/controllers/:name/tester-present/request', '/api/controllers/:name/jobs', '/events', '/signal-events', '/healthz'",
        port
    );
    let (_, server) = warp::serve(routes)
        .try_bind_ephemeral(addr)
        .context(format!("binding dashboard HTTP server to 0.0.0.0:{}", port))?;

    server.await;
    Ok(())
}
