//! `/api/v2`: JSON API used by the new web UI.

use super::*;
use crate::alarms::{self, Channel};
use crate::config::{AlarmsConfig, ApiConfig, SmtpConfig, UiConfig, WifiConfig};
use crate::firmware;
use crate::wifi;
use axum::Json;
use axum::extract::{Multipart, Path, Query};
use axum::middleware::from_fn_with_state;
use axum::routing::{get, patch, post};
use lm_core::plugins::RampParams;
use serde::Deserialize;
use serde_json::{Value, json};

pub fn routes(app: &AppRef) -> Router<AppRef> {
    // These check access themselves: /info only describes the device and
    // /set also accepts the API key in its body.
    let open = Router::new()
        .route("/info", get(info))
        .route("/set", post(set))
        .route("/auth/login", post(login))
        .route("/auth/logout", post(logout_h))
        .route("/auth/password", post(password));

    let read = Router::new()
        .route("/status", get(status))
        .route("/config", get(device_config))
        .route("/events", get(events))
        .route("/sessions", get(sessions))
        .route("/sessions/{id}/history", get(history))
        .route("/sessions/{id}/csv", get(csv))
        .route("/diag/peaks", get(peaks))
        .route_layer(from_fn_with_state(app.clone(), require_read));

    let wifi = Router::new()
        .route("/wifi/scan", get(wifi_scan))
        .route("/wifi/connect", post(wifi_connect))
        .route("/wifi/hotspot", post(wifi_hotspot).delete(wifi_hotspot_stop))
        .route_layer(from_fn_with_state(app.clone(), require_wifi));

    let admin = Router::new()
        .route("/reboot", post(reboot))
        .route("/toast", post(toast))
        .route("/sessions/new", post(session_new))
        .route("/sessions/import", post(session_import))
        .route("/sessions/{id}", patch(session_rename).delete(session_delete))
        .route("/sessions/{id}/continue", post(session_continue))
        .route("/settings", get(settings_get).patch(settings_patch))
        .route("/apikey/regenerate", post(apikey_regen))
        .route("/alarms/test", post(alarm_test))
        .route("/notify/test", post(notify_test))
        .route("/firmware", get(firmware_info).post(firmware_post))
        .route("/wifi/status", get(wifi_status))
        .route("/unkprobe/{op}", post(unkprobe))
        .route("/remote", get(remote))
        .merge(wifi)
        .route_layer(from_fn_with_state(app.clone(), require_admin));

    open.merge(read).merge(admin)
}

type R = Response<Body>;

use super::error as err;

async fn require_wifi(
    State(app): State<AppRef>,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response<Body> {
    if app.config().wifi.enabled {
        next.run(req).await
    } else {
        err(StatusCode::SERVICE_UNAVAILABLE, "wifi management disabled")
    }
}

// ------------------------------------------------------------------ status

async fn info(State(app): State<AppRef>, h: HeaderMap) -> R {
    let cfg = app.config();
    let up = std::fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|s| s.split_whitespace().next().and_then(|v| v.parse::<f64>().ok()))
        .map(|v| v as i64);
    let cpu_temp = std::fs::read_to_string("/sys/class/thermal/thermal_zone0/temp")
        .ok()
        .and_then(|s| s.trim().parse::<f64>().ok())
        .map(|v| v / 1000.0);
    Json(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "ucid": app.device.read(|c| c.ucid()),
        "connected": app.device.connected(),
        "configured": app.device.read(|c| c.config_complete()),
        "port": app.device.port(),
        "hostname": crate::app::hostname(),
        "ip": crate::app::primary_ip(),
        "uptime": up,
        "daemon_uptime": app.started.elapsed().as_secs(),
        "cpu_temp": cpu_temp,
        "admin": is_admin(&app, &h),
        "password_set": password_set(&app),
        "guest_read": cfg.auth.guest_read(),
        "simulator": cfg.daemon.serial_device == "sim",
        "firmware_enabled": cfg.firmware.enabled,
        "wifi_enabled": cfg.wifi.enabled,
        "lidtrack_enabled": cfg.daemon.lidtrack_enabled,
        "hide_probes": cfg.ui.hide_probes,
        "ramp": cfg.ramp,
        "session": app.storage.current_session(),
        "recording": app.storage.recording(),
        "time": now(),
    }))
    .into_response()
}

async fn status(State(app): State<AppRef>) -> R {
    json_raw(app.device.status_json())
}

async fn device_config(State(app): State<AppRef>) -> R {
    json_raw(app.device.config_json())
}

async fn events(State(app): State<AppRef>) -> R {
    event_stream(&app, false)
}

// ------------------------------------------------------------------ set

/// Shared implementation of `/luci/admin/lm/set`, `/luci/lm/api/config`
/// (POST) and `/api/v2/set` (port of `lmadmin.api_set`).
pub async fn api_set(app: &AppRef, user: &str, vals: Vec<(String, String)>) -> (StatusCode, String) {
    let mut vals = vals;
    // rawset: "/set?a=1&b=2" exploded into individual values
    if let Some(raw) = vals.iter().find(|(k, _)| k == "rawset").map(|(_, v)| v.clone()) {
        let raw = raw.trim_start_matches('/').trim_start_matches("set?").to_string();
        vals = raw
            .split(['&', ';'])
            .filter_map(|p| p.split_once('=').filter(|(k, v)| !k.is_empty() && !v.is_empty()))
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
    }
    vals.retain(|(k, _)| k != "apikey");

    let mut out = String::new();
    let mut changed_cfg = false;
    if let Some(key) = take(&mut vals, "lm_apikey").filter(|v| !v.is_empty()) {
        let _ = app.update_config(|c| c.api.key = key);
        out.push_str("API key updated\n");
        changed_cfg = true;
    }
    if let Some(lt) = take(&mut vals, "lm_lidtrack_enabled").filter(|v| !v.is_empty()) {
        let on = lt == "1";
        let _ = app.update_config(|c| c.daemon.lidtrack_enabled = on);
        out.push_str(&format!("LidTrack {}\n", if on { "enabled" } else { "disabled" }));
        changed_cfg = true;
    }
    if vals.is_empty() {
        if !changed_cfg {
            return (StatusCode::BAD_REQUEST, "No values specified".into());
        }
        return (StatusCode::OK, out);
    }
    out.push_str(&format!("User {user} setting {} values...\n", vals.len()));
    // The setpoint can change the unit and convert the rest: explicit values
    // in the same request must come after it
    vals.sort_by_key(|(k, _)| k != "sp");
    for (k, v) in vals {
        let v = if k == "sp" { hm_protocol::normalize_setpoint(&v) } else { v };
        let r = if k == "sp" { app.device.set_setpoint(&v).map(|_| ()) } else { app.device.set(&k, &v) };
        match r {
            Ok(()) => out.push_str(&format!("{k} to {v} = OK\n")),
            Err(e) => {
                out.push_str(&format!("{k} to {v} = ERR {e}\n"));
                break;
            }
        }
    }
    out.push_str("Done!");
    (StatusCode::OK, out)
}

fn take(vals: &mut Vec<(String, String)>, key: &str) -> Option<String> {
    let pos = vals.iter().position(|(k, _)| k == key)?;
    Some(vals.remove(pos).1)
}

async fn set(State(app): State<AppRef>, h: HeaderMap, Json(body): Json<serde_json::Map<String, Value>>) -> R {
    let admin = is_admin(&app, &h) && same_origin(&h);
    if !admin && !apikey_ok(&app, &h, body.get("apikey").and_then(Value::as_str)) {
        return err(StatusCode::UNAUTHORIZED, "login required");
    }
    let vals: Vec<(String, String)> = body
        .into_iter()
        .map(|(k, v)| {
            let s = match v {
                Value::String(s) => s,
                other => other.to_string(),
            };
            (k, s)
        })
        .collect();
    let (st, msg) = api_set(&app, if admin { "admin" } else { "api" }, vals).await;
    let ok = st == StatusCode::OK && !msg.contains("= ERR");
    (st, Json(json!({ "ok": ok, "log": msg }))).into_response()
}

async fn reboot(State(app): State<AppRef>) -> R {
    app.device.reboot();
    Json(json!({ "ok": true })).into_response()
}

#[derive(Deserialize)]
struct ToastReq {
    line1: String,
    #[serde(default)]
    line2: String,
}

async fn toast(State(app): State<AppRef>, Json(t): Json<ToastReq>) -> R {
    app.device.toast(&t.line1, &t.line2);
    Json(json!({ "ok": true })).into_response()
}

// ------------------------------------------------------------------ sessions

async fn sessions(State(app): State<AppRef>) -> R {
    match app.storage.sessions() {
        Ok(s) => Json(s).into_response(),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

fn session_id(app: &AppRef, id: &str) -> Option<i64> {
    if id == "current" { app.storage.current_session() } else { id.parse().ok() }
}

async fn session_new(State(app): State<AppRef>) -> R {
    match app.storage.new_session() {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

/// Import an old LinkMeter database: multipart field `rrd`, the file name
/// becomes the name of the cook.
async fn session_import(State(app): State<AppRef>, mut mp: Multipart) -> R {
    while let Ok(Some(field)) = mp.next_field().await {
        if field.name() != Some("rrd") {
            continue;
        }
        let file = field.file_name().unwrap_or("").to_string();
        let name: String = file.strip_suffix(".rrd").unwrap_or(&file).chars().take(80).collect();
        let data = match field.bytes().await {
            Ok(d) => d,
            Err(e) => return err(StatusCode::BAD_REQUEST, e.to_string()),
        };
        let samples = match crate::rrd::read(&data) {
            Ok(s) if s.is_empty() => return err(StatusCode::BAD_REQUEST, "the file has no data"),
            Ok(s) => s,
            Err(e) => return err(StatusCode::BAD_REQUEST, e),
        };
        return match app.storage.import(&name, &samples) {
            Ok(Some(id)) => Json(json!({ "ok": true, "id": id, "samples": samples.len() })).into_response(),
            Ok(None) => err(StatusCode::CONFLICT, "this cook has been imported already"),
            Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
        };
    }
    err(StatusCode::BAD_REQUEST, "missing rrd file")
}

#[derive(Deserialize)]
struct RenameReq {
    name: String,
}

async fn session_rename(State(app): State<AppRef>, Path(id): Path<String>, Json(r): Json<RenameReq>) -> R {
    let Some(id) = session_id(&app, &id) else { return err(StatusCode::NOT_FOUND, "no such session") };
    let name: String = r.name.trim().chars().take(80).collect();
    match app.storage.rename(id, &name) {
        Ok(true) => Json(json!({ "ok": true })).into_response(),
        Ok(false) => err(StatusCode::NOT_FOUND, "no such session"),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn session_delete(State(app): State<AppRef>, Path(id): Path<String>) -> R {
    let Some(id) = session_id(&app, &id) else { return err(StatusCode::NOT_FOUND, "no such session") };
    match app.storage.delete(id) {
        Ok(true) => Json(json!({ "ok": true })).into_response(),
        Ok(false) => err(StatusCode::NOT_FOUND, "no such session"),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn session_continue(State(app): State<AppRef>, Path(id): Path<String>) -> R {
    let Some(id) = session_id(&app, &id) else { return err(StatusCode::NOT_FOUND, "no such session") };
    match app.storage.continue_session(id) {
        Ok(true) => Json(json!({ "ok": true })).into_response(),
        Ok(false) => err(StatusCode::NOT_FOUND, "no such session"),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Deserialize)]
struct HistQuery {
    from: Option<i64>,
    to: Option<i64>,
    step: Option<i64>,
    /// Target number of points when `step` is not given
    points: Option<i64>,
}

async fn history(State(app): State<AppRef>, Path(id): Path<String>, Query(q): Query<HistQuery>) -> R {
    let Some(id) = session_id(&app, &id) else { return Json(json!({ "step": 1, "time": [] })).into_response() };
    let range = match app.storage.range(id) {
        Ok(Some(r)) => r,
        Ok(None) => return Json(json!({ "step": 1, "time": [] })).into_response(),
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    };
    let from = q.from.unwrap_or(range.0).max(range.0);
    let to = q.to.unwrap_or(range.1).min(range.1);
    let step = q.step.unwrap_or_else(|| {
        let pts = q.points.unwrap_or(1500).clamp(50, 10000);
        let raw = ((to - from) / pts).max(1);
        [1, 2, 5, 10, 15, 20, 30, 60, 120, 180, 300, 600].into_iter().find(|s| *s >= raw).unwrap_or(raw)
    });
    let session = id;
    let app2 = app.clone();
    match tokio::task::spawn_blocking(move || app2.storage.history(session, from, to, step, false)).await {
        Ok(Ok(h)) => Json(h).into_response(),
        Ok(Err(e)) => err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn csv(State(app): State<AppRef>, Path(id): Path<String>) -> R {
    let Some(id) = session_id(&app, &id) else { return text(StatusCode::NOT_FOUND, "no such session") };
    let Ok(Some((a, b))) = app.storage.range(id) else { return text(StatusCode::NOT_FOUND, "no data") };
    match app.storage.history(id, a, b, 1, false) {
        Ok(h) => (
            [
                (header::CONTENT_TYPE, "text/csv".to_string()),
                (header::CONTENT_DISPOSITION, format!("attachment; filename=\"heatermeter-{id}.csv\"")),
            ],
            h.to_csv(true),
        )
            .into_response(),
        Err(e) => text(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

// ------------------------------------------------------------------ settings

/// The part of the daemon configuration the web UI edits.
#[derive(serde::Serialize)]
struct Settings {
    guest_read: bool,
    api: ApiConfig,
    ramp: RampParams,
    alarms: AlarmsConfig,
    smtp: SmtpConfig,
    ui: UiConfig,
    wifi: WifiConfig,
}

const SECRET_MASK: &str = "********";

async fn settings_get(State(app): State<AppRef>) -> R {
    let c = app.config();
    let mut smtp = c.smtp.clone();
    if !smtp.password.is_empty() {
        smtp.password = SECRET_MASK.into();
    }
    Json(Settings {
        guest_read: c.auth.guest_read(),
        api: c.api,
        ramp: c.ramp,
        alarms: c.alarms,
        smtp,
        ui: c.ui,
        wifi: c.wifi,
    })
    .into_response()
}

/// Changes to [`Settings`]: only the sections that are present are touched, so
/// a page left open does not write back stale values of other sections.
#[derive(Deserialize)]
struct SettingsPatch {
    guest_read: Option<bool>,
    api: Option<ApiConfig>,
    ramp: Option<RampParams>,
    alarms: Option<AlarmsConfig>,
    smtp: Option<SmtpConfig>,
    ui: Option<UiConfig>,
    wifi: Option<WifiConfig>,
}

async fn settings_patch(State(app): State<AppRef>, Json(s): Json<SettingsPatch>) -> R {
    if let Some(w) = &s.wifi
        && let Err(e) = wifi::validate(&w.ap_ssid, &w.ap_password)
    {
        return err(StatusCode::BAD_REQUEST, format!("access point: {e}"));
    }
    if let Some(w) = &s.wifi {
        let old = app.config().wifi;
        if w.ap_ssid != old.ap_ssid && w.ap_password == old.ap_password && wifi::is_psk(&w.ap_password) {
            return err(StatusCode::BAD_REQUEST, "access point: enter the password again when changing the name");
        }
    }
    let ramp_changed = s.ramp.is_some();
    let r = app.update_config(|c| {
        if let Some(g) = s.guest_read {
            c.auth.guest_read = Some(g);
        }
        if let Some(a) = s.api {
            c.api = a;
        }
        if let Some(r) = s.ramp {
            // keep an active ramp's start point unless ramping was switched off
            let start = if r.enabled { c.ramp.start_setpoint } else { None };
            c.ramp = RampParams { start_setpoint: start, ..r };
        }
        if let Some(a) = s.alarms {
            // scripts are run as root, so their location is not editable from the UI
            let scripts_dir = std::mem::take(&mut c.alarms.scripts_dir);
            c.alarms = AlarmsConfig { scripts_dir, ..a };
        }
        if let Some(m) = s.smtp {
            let password = if m.password == SECRET_MASK { c.smtp.password.clone() } else { m.password.clone() };
            c.smtp = SmtpConfig { password, ..m };
        }
        if let Some(u) = s.ui {
            c.ui = u;
        }
        if let Some(w) = s.wifi {
            c.wifi.fallback_ap = w.fallback_ap;
            c.wifi.ap_ssid = w.ap_ssid;
            c.wifi.ap_password = w.ap_password;
        }
        c.ramp.clone()
    });
    match r {
        Ok(ramp) => {
            if ramp_changed {
                app.device.reload_ramp(ramp);
            }
            Json(json!({ "ok": true })).into_response()
        }
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn apikey_regen(State(app): State<AppRef>) -> R {
    let key = random_hex(16);
    let k2 = key.clone();
    match app.update_config(|c| c.api.key = k2) {
        Ok(()) => Json(json!({ "key": key })).into_response(),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

// ------------------------------------------------------------------ alarms

#[derive(Deserialize)]
struct AlarmTestReq {
    probe: usize,
    #[serde(default)]
    kind: Option<char>,
    #[serde(default)]
    stop: bool,
}

async fn alarm_test(State(app): State<AppRef>, Json(r): Json<AlarmTestReq>) -> R {
    if r.probe > 3 {
        return err(StatusCode::BAD_REQUEST, "probe must be 0-3");
    }
    let kind = r.kind.map(|k| k.to_ascii_uppercase()).filter(|k| *k == 'L' || *k == 'H');
    if r.stop || kind.is_none() {
        app.device.alarm_test(r.probe, None, None);
    } else {
        app.device.alarm_test(r.probe, kind, None);
    }
    Json(json!({ "ok": true })).into_response()
}

#[derive(Deserialize)]
struct NotifyTestReq {
    channel: Channel,
}

async fn notify_test(State(app): State<AppRef>, Json(r): Json<NotifyTestReq>) -> R {
    let env = alarms::sample_env(&app);
    let cfg = app.config();
    let ev = json!({ "probe": 0, "type": "H", "test": true });
    match alarms::send(&app, &cfg, r.channel, &env, &ev).await {
        Ok(m) => Json(json!({ "ok": true, "message": m })).into_response(),
        Err(e) => (StatusCode::BAD_GATEWAY, Json(json!({ "ok": false, "message": e }))).into_response(),
    }
}

// ------------------------------------------------------------------ firmware

async fn firmware_info(State(app): State<AppRef>) -> R {
    let cfg = app.config().firmware;
    let files: Vec<String> = firmware::bundled(&cfg).iter().map(|p| p.display().to_string()).collect();
    Json(json!({ "enabled": cfg.enabled, "bundled": files, "default": cfg.bundled_hex, "ucid": app.device.read(|c| c.ucid()) }))
        .into_response()
}

/// A firmware upload form. Nothing is written to disk here, so callers can
/// still reject the request after reading it.
pub struct FirmwareForm {
    pub source: Result<firmware::Source, String>,
    pub apikey: Option<String>,
}

/// Read a multipart form with `hexfile`, `url` or `bundled`, and optionally `apikey`.
pub async fn read_firmware_form(app: &AppRef, mut mp: Multipart) -> FirmwareForm {
    let mut form = FirmwareForm { source: Err("Missing hexfile, url or bundled parameter".into()), apikey: None };
    while let Ok(Some(field)) = mp.next_field().await {
        match field.name().unwrap_or("") {
            "apikey" => form.apikey = field.text().await.ok(),
            "hexfile" => {
                form.source = match field.bytes().await {
                    Ok(data) => firmware::Source::hex(data.to_vec()),
                    Err(e) => Err(e.to_string()),
                }
            }
            "url" => {
                let u = field.text().await.unwrap_or_default().trim().to_string();
                if !u.is_empty() {
                    form.source = Ok(firmware::Source::Url(u));
                }
            }
            "bundled" => {
                let p = std::path::PathBuf::from(field.text().await.unwrap_or_default().trim());
                form.source = if firmware::bundled(&app.config().firmware).contains(&p) {
                    Ok(firmware::Source::File(p))
                } else {
                    Err("unknown bundled firmware".into())
                };
            }
            _ => {}
        }
    }
    form
}

pub fn spawn_update(app: &AppRef, src: firmware::Source) -> R {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let app = app.clone();
    tokio::spawn(async move {
        firmware::update(&app, src, tx).await;
    });
    line_stream(rx)
}

async fn firmware_post(State(app): State<AppRef>, mp: Multipart) -> R {
    match read_firmware_form(&app, mp).await.source {
        Ok(src) => spawn_update(&app, src),
        Err(e) => text(StatusCode::BAD_REQUEST, e),
    }
}

// ------------------------------------------------------------------ wifi

async fn wifi_status(State(app): State<AppRef>) -> R {
    let cfg = app.config().wifi;
    if !cfg.enabled {
        return Json(json!({ "available": false, "disabled": true })).into_response();
    }
    Json(wifi::status(&app).await).into_response()
}

async fn wifi_scan(State(app): State<AppRef>) -> R {
    match wifi::scan(&app).await {
        Ok(n) => Json(n).into_response(),
        Err(e) => err(StatusCode::BAD_GATEWAY, e),
    }
}

#[derive(Deserialize)]
struct ConnectReq {
    ssid: String,
    #[serde(default)]
    password: String,
}

async fn wifi_connect(State(app): State<AppRef>, Json(r): Json<ConnectReq>) -> R {
    if let Err(e) = wifi::validate(&r.ssid, &r.password) {
        return err(StatusCode::BAD_REQUEST, e);
    }
    if app.wifi.ap_active() {
        // The client is (most likely) on our access point, which goes away when
        // we switch: answer first, then switch in the background.
        let app2 = app.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(2)).await;
            match wifi::connect(&app2, &r.ssid, &r.password).await {
                Ok(m) => tracing::info!("{m}"),
                Err(e) => tracing::warn!("{e}"),
            }
        });
        let host = crate::app::hostname();
        return Json(json!({ "ok": true, "switching": true, "url": format!("http://{host}.local/") })).into_response();
    }
    match wifi::connect(&app, &r.ssid, &r.password).await {
        Ok(m) => Json(json!({ "ok": true, "message": m })).into_response(),
        Err(e) => err(StatusCode::BAD_GATEWAY, e),
    }
}

async fn wifi_hotspot(State(app): State<AppRef>) -> R {
    match wifi::start_ap(&app, true).await {
        Ok(m) => Json(json!({ "ok": true, "message": m })).into_response(),
        Err(e) => err(StatusCode::BAD_GATEWAY, e),
    }
}

async fn wifi_hotspot_stop(State(app): State<AppRef>) -> R {
    match wifi::stop_ap(&app).await {
        Ok(m) => Json(json!({ "ok": true, "message": m })).into_response(),
        Err(e) => err(StatusCode::BAD_GATEWAY, e),
    }
}

// ------------------------------------------------------------------ remote access

async fn remote(State(app): State<AppRef>) -> R {
    let t = app.config().tls;
    let cert = app.tls.info();
    let ts = crate::tailscale::status().await;
    Json(json!({
        "https": {
            "enabled": t.enabled,
            "fqdn": t.fqdn,
            "ready": crate::tls::ready(&app),
            "expires": cert.map(|c| c.not_after),
            "automatic": !t.cloudflare_token.is_empty(),
            "staging": t.staging,
            "error": app.tls.last_error(),
        },
        "tailscale": {
            "status": ts,
            "joining": !app.config().tailscale.auth_key.is_empty(),
            "error": app.tailscale_error.lock().map(|e| e.clone()).unwrap_or_default(),
        },
    }))
    .into_response()
}

// ------------------------------------------------------------------ auth

#[derive(Deserialize)]
struct LoginReq {
    password: String,
}

async fn login(State(app): State<AppRef>, Json(r): Json<LoginReq>) -> R {
    let hash = app.config().auth.password_hash;
    let (pw, old) = (r.password.clone(), hash.clone());
    // slow on purpose, so not on a thread that serves other requests
    let valid =
        !hash.is_empty() && tokio::task::spawn_blocking(move || verify_password(&pw, &old)).await.unwrap_or(false);
    if !valid {
        tokio::time::sleep(Duration::from_millis(800)).await;
        return err(StatusCode::UNAUTHORIZED, "wrong password");
    }
    if !hash.starts_with("$argon2")
        && let Ok(new) = hash_password(&r.password)
    {
        // a hash from the boot config: switch to our own, which is faster to check here
        let _ = app.update_config(|c| c.auth.password_hash = new);
    }
    match new_session_cookie(&app) {
        Some(c) => ([(header::SET_COOKIE, c)], Json(json!({ "ok": true }))).into_response(),
        None => err(StatusCode::INTERNAL_SERVER_ERROR, "session store failed"),
    }
}

async fn logout_h(State(app): State<AppRef>, h: HeaderMap) -> R {
    let c = logout(&app, &h);
    ([(header::SET_COOKIE, c)], Json(json!({ "ok": true }))).into_response()
}

#[derive(Deserialize)]
struct PasswordReq {
    #[serde(default)]
    current: String,
    new: String,
}

async fn password(State(app): State<AppRef>, h: HeaderMap, Json(r): Json<PasswordReq>) -> R {
    let existing = app.config().auth.password_hash;
    // Changing an existing password requires being logged in and the current password
    if !existing.is_empty() && (!is_admin(&app, &h) || !verify_password(&r.current, &existing)) {
        tokio::time::sleep(Duration::from_millis(800)).await;
        return err(StatusCode::UNAUTHORIZED, "current password is wrong");
    }
    if r.new.chars().count() < 6 {
        return err(StatusCode::BAD_REQUEST, "password must be at least 6 characters");
    }
    let hash = match hash_password(&r.new) {
        Ok(h) => h,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    if let Err(e) = app.update_config(|c| c.auth.password_hash = hash) {
        return err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
    }
    let _ = app.storage.auth_clear();
    match new_session_cookie(&app) {
        Some(c) => ([(header::SET_COOKIE, c)], Json(json!({ "ok": true }))).into_response(),
        None => Json(json!({ "ok": true })).into_response(),
    }
}

// ------------------------------------------------------------------ diagnostics

async fn unkprobe(State(app): State<AppRef>, Path(op): Path<String>) -> R {
    match op.as_str() {
        "start" => {
            app.device.with_core(|c| c.with_ctx(|p, ctx| p.unkprobe.start(ctx)));
            Json(json!({ "ok": true })).into_response()
        }
        "stop" => {
            let ok = app.device.with_core(|c| c.with_ctx(|p, ctx| p.unkprobe.stop(ctx)));
            Json(json!({ "ok": ok })).into_response()
        }
        "fit" => match app.device.read(|c| c.unkprobe.fit_json()) {
            Some(j) => json_raw(j),
            None => err(StatusCode::CONFLICT, "calibration not running"),
        },
        "points" => Json(app.device.read(|c| c.unkprobe.points())).into_response(),
        "csv" => match app.device.read(|c| c.unkprobe.csv()) {
            Some(c) => text(StatusCode::OK, c),
            None => err(StatusCode::CONFLICT, "calibration not running"),
        },
        _ => err(StatusCode::NOT_FOUND, "unknown operation"),
    }
}

async fn peaks(State(app): State<AppRef>) -> R {
    let (state, text) = app.device.read(|c| (serde_json::to_value(&c.peaks.state).ok(), c.peaks.describe()));
    Json(json!({ "state": state, "text": text })).into_response()
}
