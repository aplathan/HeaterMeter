//! Legacy endpoints compatible with the OpenWrt/LuCI LinkMeter, used by
//! MeterMonitor, SMUSHI, HeaterMeterClient and third party apps.

use super::*;
use axum::extract::{Multipart, Path, Query, RawQuery};
use axum::http::Method;
use axum::response::Redirect;
use axum::routing::{any, get, post};
use std::collections::HashMap;

const API_VERSION: u32 = 1;

pub fn routes(app: &AppRef) -> Router<AppRef> {
    let read = Router::new()
        .route("/luci/lm/hmstatus", get(hmstatus))
        .route("/luci/lm/rfstatus", get(rfstatus))
        .route("/luci/lm/conf", get(conf))
        .route("/luci/lm/hist", get(hist))
        .route("/luci/lm/stream", get(stream))
        .route("/luci/lm/light", get(light))
        .route("/luci/admin/lm/light", get(light))
        .route("/luci/lm/api/status", get(api_status_root))
        .route("/luci/lm/api/status/{*path}", get(api_status))
        .route("/luci/lm/api/config", get(api_config_get_all))
        .route("/luci/lm/api/config/{*path}", get(api_config_get))
        .route_layer(axum::middleware::from_fn_with_state(app.clone(), require_read));

    // Writes check the API key (which may be in the body) or the admin session themselves
    let write = Router::new()
        .route("/luci/lm/api/config", post(api_config_set_all))
        .route("/luci/lm/api/config/{*path}", post(api_config_set))
        .route("/luci/lm/api/fw", post(api_fw))
        .route("/luci/admin/lm/set", any(admin_set))
        .route("/luci/admin/lm/reboot", any(admin_reboot));

    Router::new()
        .route("/luci", get(to_root))
        .route("/luci/", get(to_root))
        .route("/luci/lm", get(to_root))
        .route("/luci/lm/", get(to_root))
        .route("/luci/lm/dluri", post(dluri))
        .route("/luci/lm/api", get(api_version))
        .route("/luci/lm/api/version", get(api_version))
        .route("/luci/admin/lm", get(to_settings))
        .route("/luci/admin/lm/{*rest}", get(to_settings))
        .route("/luci/ssdp", get(ssdp_xml))
        .merge(read)
        .merge(write)
}

type R = Response<Body>;

async fn to_root() -> Redirect {
    Redirect::temporary("/")
}

async fn to_settings() -> Redirect {
    Redirect::temporary("/settings")
}

fn cors(app: &AppRef) -> bool {
    app.config().api.allowcors
}

async fn hmstatus(State(app): State<AppRef>) -> R {
    with_cors(json_raw(app.device.status_json()), true)
}

async fn rfstatus(State(app): State<AppRef>) -> R {
    with_cors(json_raw(app.device.read(|c| c.rf_json())), true)
}

async fn conf(State(app): State<AppRef>) -> R {
    with_cors(json_raw(app.device.config_json()), true)
}

async fn hist(State(app): State<AppRef>, Query(q): Query<HashMap<String, String>>) -> R {
    let nancnt = q.get("nancnt").and_then(|v| v.parse::<i64>().ok());
    // `rrd` used to be a file path; it is now a session id (anything else = current)
    let session = q.get("rrd").and_then(|v| v.parse::<i64>().ok());
    let app2 = app.clone();
    let h = match tokio::task::spawn_blocking(move || app2.storage.legacy_history(session, nancnt)).await {
        Ok(Ok(Some(h))) => h,
        _ => return text(StatusCode::SERVICE_UNAVAILABLE, "No database"),
    };
    let body = h.to_csv(q.get("hdr").map(String::as_str) == Some("1"));
    let mut r = if q.get("dl").map(String::as_str) == Some("1") {
        (
            [
                (header::CONTENT_TYPE, "text/csv".to_string()),
                (header::CONTENT_DISPOSITION, "attachment; filename=\"hm.csv\"".to_string()),
            ],
            body,
        )
            .into_response()
    } else {
        text(StatusCode::OK, body)
    };
    if let Ok(v) = HeaderValue::from_str(&format!("max-age={}", h.step)) {
        r.headers_mut().insert(header::CACHE_CONTROL, v);
    }
    with_cors(r, cors(&app))
}

async fn stream(State(app): State<AppRef>) -> R {
    let c = cors(&app);
    event_stream(&app, c)
}

/// Echo a data URI back as a file download (graph PNG export).
async fn dluri(mut mp: Multipart) -> R {
    let mut uri = String::new();
    let mut filename = None;
    while let Ok(Some(f)) = mp.next_field().await {
        match f.name() {
            Some("uri") => uri = f.text().await.unwrap_or_default(),
            Some("filename") => filename = f.text().await.ok(),
            _ => {}
        }
    }
    let Some(rest) = uri.strip_prefix("data:") else {
        return text(StatusCode::BAD_REQUEST, "URI must begin with 'data:'");
    };
    let Some((meta, data)) = rest.split_once(',') else { return text(StatusCode::BAD_REQUEST, "URI missing metadata") };
    let mut parts = meta.split(';');
    let mime = parts.next().filter(|m| !m.is_empty()).unwrap_or("text/plain").to_string();
    let b64 = parts.any(|p| p == "base64");
    let bytes = if b64 {
        use base64::Engine;
        match base64::engine::general_purpose::STANDARD.decode(data) {
            Ok(b) => b,
            Err(_) => return text(StatusCode::BAD_REQUEST, "bad base64"),
        }
    } else {
        data.as_bytes().to_vec()
    };
    let ext = mime_guess::get_mime_extensions_str(&mime).and_then(|e| e.first()).copied().unwrap_or("txt");
    let name =
        filename.filter(|n| !n.contains(['/', '\\', '"'])).unwrap_or_else(|| format!("heatermeter-{}.{ext}", now()));
    ([(header::CONTENT_TYPE, mime), (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{name}\""))], bytes)
        .into_response()
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Lo-fi page for tiny screens (light.htm).
async fn light(State(app): State<AppRef>, h: HeaderMap) -> R {
    let admin = password_set(&app) && is_admin(&app, &h);
    let st: serde_json::Value = serde_json::from_str(&app.device.status_json()).unwrap_or_default();
    let mut rows = String::new();
    if let Some(temps) = st["temps"].as_array() {
        for t in temps {
            let c = t["c"].as_f64().map(|v| format!("{v:.1}")).unwrap_or_else(|| "-".into());
            rows.push_str(&format!(
                "<tr><td>{}</td><td class=t>{}</td></tr>",
                html_escape(t["n"].as_str().unwrap_or("")),
                c
            ));
        }
    }
    let set = match &st["set"] {
        serde_json::Value::Number(n) if n.as_f64().unwrap_or(0.0) < 0.0 => format!("{}%", -n.as_f64().unwrap_or(0.0)),
        serde_json::Value::Number(n) => n.to_string(),
        _ => "Off".into(),
    };
    let form = if admin {
        "<form method=post action=\"/luci/admin/lm/set\"><input name=sp size=5 placeholder=\"225\"><button>Set</button></form>"
    } else {
        ""
    };
    let page = format!(
        "<!doctype html><html><head><meta charset=utf-8><meta name=viewport content=\"width=device-width\">\
<meta http-equiv=refresh content={refresh}><title>HeaterMeter</title>\
<style>body{{font-family:sans-serif;background:#111;color:#eee;margin:8px}}td{{padding:4px 8px}}.t{{font-size:1.6em;text-align:right}}</style>\
</head><body><h3>Setpoint {set} &middot; Fan {fan}%{lid}</h3><table>{rows}</table>{form}<p><a href=\"/\" style=color:#f80>Full view</a></p></body></html>",
        refresh = if admin { 30 } else { 10 },
        fan = st["fan"]["c"].as_f64().unwrap_or(0.0),
        lid = if st["lid"].as_f64().unwrap_or(0.0) > 0.0 { " &middot; Lid open" } else { "" },
    );
    ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], page).into_response()
}

// ------------------------------------------------------------------ /luci/lm/api

/// API auth (port of api.lua `auth()`); returns Err(response) on failure.
#[allow(clippy::result_large_err)]
fn api_auth(app: &AppRef, h: &HeaderMap, write: bool, form_key: Option<&str>) -> Result<bool, R> {
    let cfg = app.config();
    let cors = cfg.api.allowcors;
    if cfg.api.disabled {
        return Err(with_cors(text(StatusCode::FORBIDDEN, "API disabled"), cors));
    }
    if write && !apikey_ok(app, h, form_key) {
        return Err(with_cors(text(StatusCode::FORBIDDEN, "Invalid or missing apikey"), cors));
    }
    Ok(cors)
}

async fn api_version(State(app): State<AppRef>, h: HeaderMap) -> R {
    let cors = match api_auth(&app, &h, false, None) {
        Ok(c) => c,
        Err(r) => return r,
    };
    let ucid = app.device.read(|c| c.ucid());
    let body = serde_json::json!({ "api": API_VERSION, "ucid": ucid });
    with_cors(json_raw(body.to_string()), cors)
}

async fn api_status_root(State(app): State<AppRef>, h: HeaderMap) -> R {
    api_status_inner(app, h, "").await
}

async fn api_status(State(app): State<AppRef>, h: HeaderMap, Path(path): Path<String>) -> R {
    api_status_inner(app, h, &path).await
}

async fn api_status_inner(app: AppRef, h: HeaderMap, path: &str) -> R {
    let cors = match api_auth(&app, &h, false, None) {
        Ok(c) => c,
        Err(r) => return r,
    };
    let raw = app.device.status_json();
    if path.trim_matches('/').is_empty() {
        return with_cors(json_raw(raw), cors);
    }
    let mut v: serde_json::Value = serde_json::from_str(&raw).unwrap_or_default();
    for k in path.split('/').filter(|s| !s.is_empty()) {
        v = match k.parse::<usize>() {
            Ok(i) if v.is_array() => v.get(i).cloned().unwrap_or_default(),
            _ => v.get(k).cloned().unwrap_or_default(),
        };
    }
    let r = match v {
        serde_json::Value::Object(_) | serde_json::Value::Array(_) => json_raw(v.to_string()),
        serde_json::Value::String(s) => text(StatusCode::OK, s),
        other => text(StatusCode::OK, other.to_string()),
    };
    with_cors(r, cors)
}

fn read_form(method: &Method, query: Option<String>, body: Bytes) -> Vec<(String, String)> {
    let mut v = query.map(|q| parse_form(q.as_bytes())).unwrap_or_default();
    if method == Method::POST {
        v.extend(parse_form(&body));
    }
    v
}

async fn api_config_get_all(State(app): State<AppRef>, h: HeaderMap) -> R {
    match api_auth(&app, &h, false, None) {
        Ok(cors) => with_cors(json_raw(app.device.config_json()), cors),
        Err(r) => r,
    }
}

async fn api_config_get(State(app): State<AppRef>, h: HeaderMap, Path(path): Path<String>) -> R {
    match api_auth(&app, &h, false, None) {
        Ok(cors) => {
            let v = app.device.read(|c| c.config_map().get(first_segment(&path)).map(|v| v.as_str()));
            with_cors(text(StatusCode::OK, v.unwrap_or_else(|| "null".into())), cors)
        }
        Err(r) => r,
    }
}

fn first_segment(path: &str) -> &str {
    path.split('/').find(|s| !s.is_empty()).unwrap_or("")
}

async fn api_config_set_all(State(app): State<AppRef>, h: HeaderMap, RawQuery(q): RawQuery, body: Bytes) -> R {
    let form = read_form(&Method::POST, q, body);
    api_config_write(app, h, form.clone(), form).await
}

async fn api_config_set(
    State(app): State<AppRef>,
    h: HeaderMap,
    Path(path): Path<String>,
    RawQuery(q): RawQuery,
    body: Bytes,
) -> R {
    let form = read_form(&Method::POST, q, body);
    let key = first_segment(&path).to_string();
    let value = form_value(&form, &key).or_else(|| form_value(&form, "value")).unwrap_or_default();
    api_config_write(app, h, form, vec![(key, value)]).await
}

async fn api_config_write(app: AppRef, h: HeaderMap, form: Vec<(String, String)>, vals: Vec<(String, String)>) -> R {
    match api_auth(&app, &h, true, form_value(&form, "apikey").as_deref()) {
        Ok(cors) => {
            let (st, msg) = super::api::api_set(&app, "api_write", vals).await;
            with_cors(text(st, msg), cors)
        }
        Err(r) => r,
    }
}

async fn api_fw(State(app): State<AppRef>, h: HeaderMap, RawQuery(q): RawQuery, mp: Multipart) -> R {
    // the key may be in the query string or the multipart body
    let query_key = q.and_then(|q| form_value(&parse_form(q.as_bytes()), "apikey"));
    let form = super::api::read_firmware_form(&app, mp).await;
    if let Err(r) = api_auth(&app, &h, true, query_key.or(form.apikey).as_deref()) {
        return r;
    }
    match form.source {
        Ok(s) => super::api::spawn_update(&app, s),
        Err(e) => text(StatusCode::BAD_REQUEST, e),
    }
}

/// Who may change things through `/luci/admin/lm/*`: anyone with the API key,
/// or the logged in admin by POST from our own pages. A GET needs the key,
/// because any web page can make a browser follow a link.
fn admin_writer(app: &AppRef, method: &Method, h: &HeaderMap, form: &[(String, String)]) -> Option<&'static str> {
    if apikey_ok(app, h, form_value(form, "apikey").as_deref()) {
        Some("api_write")
    } else if method == Method::POST && same_origin(h) && is_admin(app, h) {
        Some("root")
    } else {
        None
    }
}

const WRITE_REFUSED: &str = "Login and POST, or an apikey, required";

async fn admin_set(State(app): State<AppRef>, method: Method, h: HeaderMap, RawQuery(q): RawQuery, body: Bytes) -> R {
    let form = read_form(&method, q, body);
    let Some(user) = admin_writer(&app, &method, &h, &form) else {
        return text(StatusCode::FORBIDDEN, WRITE_REFUSED);
    };
    let (st, msg) = super::api::api_set(&app, user, form).await;
    text(st, msg)
}

async fn admin_reboot(
    State(app): State<AppRef>,
    method: Method,
    h: HeaderMap,
    RawQuery(q): RawQuery,
    body: Bytes,
) -> R {
    if admin_writer(&app, &method, &h, &read_form(&method, q, body)).is_none() {
        return text(StatusCode::FORBIDDEN, WRITE_REFUSED);
    }
    app.device.reboot();
    text(StatusCode::OK, "Rebooting AVR... OK")
}

async fn ssdp_xml(State(app): State<AppRef>, h: HeaderMap) -> R {
    let host = h.get(header::HOST).and_then(|v| v.to_str().ok()).unwrap_or("localhost");
    let base = format!("http://{host}/");
    ([(header::CONTENT_TYPE, "text/xml")], crate::discovery::device_xml(&app, &base)).into_response()
}
