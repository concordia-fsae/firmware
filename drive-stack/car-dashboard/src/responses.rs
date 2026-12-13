use anyhow::Result;
use log::warn;
use warp::Reply;

pub fn json_error_response(status: warp::http::StatusCode, message: &str) -> warp::reply::Response {
    let body = serde_json::json!({
        "ok": false,
        "error": message,
    });
    warp::reply::with_status(warp::reply::json(&body), status).into_response()
}

pub fn format_anyhow_chain(error: &anyhow::Error) -> String {
    let mut parts = Vec::new();
    for cause in error.chain() {
        let text = cause.to_string();
        if parts.last() != Some(&text) {
            parts.push(text);
        }
    }
    parts.join(": ")
}

pub fn render_template_response(
    rendered: Result<String>,
    status: warp::http::StatusCode,
) -> warp::reply::Response {
    match rendered {
        Ok(body) => warp::reply::with_status(warp::reply::html(body), status).into_response(),
        Err(error) => {
            warn!("failed to render template: {error}");
            warp::reply::with_status(
                "template render error".to_string(),
                warp::http::StatusCode::INTERNAL_SERVER_ERROR,
            )
            .into_response()
        }
    }
}
