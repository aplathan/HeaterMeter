//! Two separate servers: the public one has no route that changes anything, so
//! a routing mistake in front of it cannot open the admin functions.

use crate::App;
use crate::preview::{self, Shape, escape};
use axum::extract::{DefaultBodyLimit, Path, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response, sse};
use axum::routing::{delete, get, patch, post};
use axum::{Json, Router};
use futures_util::stream;
use serde::Deserialize;
use serde_json::json;
use std::collections::hash_map::Entry;
use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;
use tower_http::compression::CompressionLayer;

type S = State<Arc<App>>;
const POINTS: i64 = 2000;
const VIEWERS: usize = 1000;
/// Live streams for one address (a household may share it)
const PER_VISITOR: usize = 40;

#[derive(rust_embed::RustEmbed)]
#[folder = "$CARGO_MANIFEST_DIR/../../web/dist-site"]
struct Assets;

pub fn public(app: Arc<App>) -> Router {
    Router::new()
        .route("/healthz", get(async || "ok"))
        .route("/api/state", get(async |State(a): S| raw(a.state(false))))
        .route("/api/events", get(async |State(a): S, h: HeaderMap| public_events(a, h)))
        .route("/api/cooks", get(async |State(a): S| cooks(a, false)))
        .route("/api/cooks/{id}/history", get(async |State(a): S, Path(id): Path<i64>| history(a, id, false).await))
        .route("/preview/{name}", get(picture))
        .route("/tarina.png", get(story))
        .fallback(asset)
        .layer(CompressionLayer::new())
        .layer(middleware::map_response(headers))
        .with_state(app)
}

/// `ID-anything.png`, or `ID-anything-s.png` for the square one. The middle
/// only makes the address new; each is drawn once a minute.
async fn picture(State(app): S, Path(name): Path<String>) -> Response {
    let Some(id) = name.split('-').next().and_then(|i| i.parse::<i64>().ok()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    draw(app, id, if name.ends_with("-s.png") { Shape::Square } else { Shape::Wide }).await
}

/// The newest cook as a picture to post as a story.
async fn story(State(app): S) -> Response {
    match app.store.cooks(false).unwrap_or_default().first() {
        Some(c) => draw(app.clone(), c.id, Shape::Story).await,
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn draw(app: Arc<App>, id: i64, shape: Shape) -> Response {
    let cache = if shape == Shape::Story { "no-cache" } else { "public, max-age=300" };
    tokio::spawn(async move {
        let fresh = |at: &std::time::Instant| at.elapsed() < Duration::from_secs(60);
        let mut made = app.pictures.lock().await;
        made.retain(|_, (at, _)| fresh(at));
        if let Entry::Vacant(place) = made.entry((id, shape)) {
            let a = app.clone();
            match tokio::task::spawn_blocking(move || preview::png(&a, id, shape)).await {
                Ok(Some(p)) => place.insert((std::time::Instant::now(), p)),
                Ok(None) => return StatusCode::NOT_FOUND.into_response(),
                Err(e) => return fail(e),
            };
        }
        let png = made.get(&(id, shape)).map(|p| p.1.clone()).unwrap_or_default();
        ([(header::CONTENT_TYPE, "image/png"), (header::CACHE_CONTROL, cache)], png).into_response()
    })
    .await
    .unwrap_or_else(fail)
}

pub fn admin(app: Arc<App>) -> Router {
    let api = Router::new()
        .route("/state", get(async |State(a): S| raw(a.state(true))))
        .route("/events", get(async |State(a): S| events(a, true, None)))
        .route("/cooks", get(async |State(a): S| cooks(a, true)))
        .route("/probes", patch(show_probes))
        .route("/theme", patch(set_theme))
        .route("/cooks/{id}/marks", post(add_mark))
        .route("/cooks/{id}/marks/{mark}", delete(remove_mark))
        .route("/cooks/{id}", patch(update).delete(remove))
        .route("/cooks/{id}/history", get(async |State(a): S, Path(id): Path<i64>| history(a, id, true).await))
        .route("/cooks/{id}/csv", get(csv));
    Router::new()
        .nest("/hallinta/api", api)
        .route("/hallinta", get(index))
        .route("/hallinta/", get(index))
        .route("/hallinta/{*rest}", get(index))
        .layer(middleware::from_fn(same_origin))
        .layer(middleware::from_fn_with_state(app.clone(), through_login))
        .layer(DefaultBodyLimit::max(64 * 1024))
        .layer(CompressionLayer::new())
        .layer(middleware::map_response(headers))
        .with_state(app)
}

async fn headers(mut r: Response) -> Response {
    let h = r.headers_mut();
    h.entry(header::CACHE_CONTROL).or_insert(HeaderValue::from_static("no-cache"));
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    h.insert(header::REFERRER_POLICY, HeaderValue::from_static("same-origin"));
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; frame-ancestors 'none'",
        ),
    );
    r
}

/// Traefik adds the key after the login, so other containers on the same
/// network cannot walk past it.
async fn through_login(State(app): S, req: Request, next: Next) -> Response {
    let given = req.headers().get("x-hm-key").and_then(|v| v.to_str().ok()).unwrap_or("");
    if given != app.admin_key {
        return StatusCode::FORBIDDEN.into_response();
    }
    next.run(req).await
}

/// The login is a cookie, so another site could send requests with it.
async fn same_origin(req: Request, next: Next) -> Response {
    let h: &HeaderMap = req.headers();
    if !req.method().is_safe() {
        let host = h.get(header::HOST).and_then(|v| v.to_str().ok());
        let origin = h.get(header::ORIGIN).and_then(|v| v.to_str().ok()).and_then(|o| o.split_once("://")).map(|o| o.1);
        if host.is_none() || host != origin {
            return StatusCode::FORBIDDEN.into_response();
        }
    }
    next.run(req).await
}

async fn index(State(app): S) -> Response {
    page(&app, "")
}

fn page(app: &App, preview: &str) -> Response {
    let Some(f) = Assets::get("index.html") else { return StatusCode::NOT_FOUND.into_response() };
    let html = themed(&String::from_utf8_lossy(&f.data), app.store.theme()).replacen("<!--preview-->", preview, 1);
    ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], html).into_response()
}

/// The chosen look is on the page from the start: no flash of another one.
pub fn themed(html: &str, theme: &str) -> String {
    html.replacen("<html", &format!("<html data-skin=\"{theme}\""), 1)
}

/// What Slack, iMessage, WhatsApp and others show for a pasted link (Open
/// Graph). They keep a picture by its address, so that changes every 5 minutes.
fn link_tags(app: &App, path: &str, h: &HeaderMap) -> String {
    let host = h.get(header::HOST).and_then(|v| v.to_str().ok()).unwrap_or("");
    if host.is_empty() || !host.bytes().all(|b| b.is_ascii_alphanumeric() || b".-:".contains(&b)) {
        return String::new();
    }
    let cooks = app.store.cooks(false).unwrap_or_default();
    let picked = path.strip_prefix("g/").and_then(|p| p.parse::<i64>().ok());
    let cook = match picked {
        Some(id) => cooks.iter().find(|c| c.id == id),
        None => cooks.iter().find(|c| c.current && !path.starts_with('g')),
    };
    let title = cook.map(|c| c.name.as_str()).filter(|n| !n.is_empty()).unwrap_or("HeaterMeter");
    let text = if cook.is_some_and(|c| c.current) {
        "Seuraa grillausta livenä: lämpötilat, valmistumisarvio ja puuhakas possu."
    } else {
        "Grillin lämpötilat livenä ja aiemmat grillaukset."
    };
    let (title, scheme) = (escape(title), if host.starts_with("127.0.0.1") { "http" } else { "https" });
    // Slack shows only a small square from the middle
    let slack = h.get(header::USER_AGENT).and_then(|v| v.to_str().ok()).is_some_and(|a| a.starts_with("Slack"));
    let (end, width) = if slack && cook.is_some() { ("-s", "630") } else { ("", "1200") };
    let image = match cook {
        Some(c) => format!("{scheme}://{host}/preview/{}-{}{end}.png", c.id, c.last / 300),
        None => format!("{scheme}://{host}/preview.png"),
    };
    [
        ("property=\"og:type\"", "website"),
        ("property=\"og:site_name\"", "HeaterMeter"),
        ("property=\"og:locale\"", "fi_FI"),
        ("property=\"og:url\"", &format!("{scheme}://{host}/{}", escape(path))),
        ("property=\"og:title\"", &title),
        ("property=\"og:description\"", text),
        ("name=\"description\"", text),
        ("property=\"og:image\"", &image),
        ("property=\"og:image:width\"", width),
        ("property=\"og:image:height\"", "630"),
        ("property=\"og:image:alt\"", "Grillauksen lämpötilat ja graafi, kamado ja possu"),
        ("name=\"twitter:card\"", "summary_large_image"),
    ]
    .map(|(k, v)| format!("<meta {k} content=\"{v}\" />"))
    .join("\n    ")
}

async fn asset(State(app): S, method: Method, uri: Uri, h: HeaderMap) -> Response {
    if !method.is_safe() {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    let p = uri.path().trim_start_matches('/');
    if p.starts_with("api/") || p.starts_with("hallinta") {
        return StatusCode::NOT_FOUND.into_response();
    }
    if p != "index.html" && Assets::get(p).is_some() {
        file(p)
    } else if p != "index.html" && p.contains('.') {
        StatusCode::NOT_FOUND.into_response()
    } else {
        page(&app, &link_tags(&app, p, &h))
    }
}

fn file(p: &str) -> Response {
    let Some(f) = Assets::get(p) else { return StatusCode::NOT_FOUND.into_response() };
    let mime = mime_guess::from_path(p).first_or_octet_stream().to_string();
    let cache = if p.starts_with("assets/") { "public, max-age=31536000, immutable" } else { "no-cache" };
    ([(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, cache.into())], f.data).into_response()
}

fn raw(s: String) -> Response {
    ([(header::CONTENT_TYPE, "application/json")], s).into_response()
}

fn fail(e: impl std::fmt::Display) -> Response {
    tracing::error!("{e}");
    StatusCode::INTERNAL_SERVER_ERROR.into_response()
}

fn cooks(app: Arc<App>, all: bool) -> Response {
    match app.store.cooks(all) {
        Ok(mut c) => {
            if !all {
                for c in &mut c {
                    c.notes.clear();
                    c.labels.clear();
                    c.device_probes.clear();
                }
            }
            Json(c).into_response()
        }
        Err(e) => fail(e),
    }
}

async fn history(app: Arc<App>, id: i64, all: bool) -> Response {
    // On its own task: a visitor who hangs up must not cancel it half way, or
    // the next request would start the same work again
    tokio::spawn(cached_history(app, id, all)).await.unwrap_or_else(fail)
}

async fn cached_history(app: Arc<App>, id: i64, all: bool) -> Response {
    // Everybody looks at the same few cooks: compute each at most every 5 s
    let mut cache = app.cache.lock().await;
    if let Some((at, body)) = cache.get(&(id, all))
        && at.elapsed() < Duration::from_secs(5)
    {
        return raw(body.clone());
    }
    cache.retain(|_, (at, _)| at.elapsed() < Duration::from_secs(5));
    let a = app.clone();
    match tokio::task::spawn_blocking(move || a.store.history(id, POINTS, all)).await {
        Ok(Ok(Some(h))) => {
            let body = serde_json::to_string(&h).unwrap_or_default();
            cache.insert((id, all), (std::time::Instant::now(), body.clone()));
            raw(body)
        }
        Ok(Ok(None)) => StatusCode::NOT_FOUND.into_response(),
        Ok(Err(e)) => fail(e),
        Err(e) => fail(e),
    }
}

/// A place in the live stream, given back when the viewer leaves.
struct Seat(Arc<App>, String);

impl Seat {
    fn take(app: &Arc<App>, h: &HeaderMap) -> Option<Seat> {
        // set by Traefik; an IPv6 visitor has a whole /64
        let ip = h.get("x-real-ip").and_then(|v| v.to_str().ok()).unwrap_or("");
        let who = match ip.parse::<std::net::Ipv6Addr>() {
            Ok(a) => format!("{:x?}", &a.segments()[..4]),
            Err(_) => ip.to_string(),
        };
        let mut seats = app.seats.lock().unwrap_or_else(|e| e.into_inner());
        if seats.values().sum::<usize>() >= VIEWERS || seats.get(&who).is_some_and(|n| *n >= PER_VISITOR) {
            return None;
        }
        *seats.entry(who.clone()).or_default() += 1;
        Some(Seat(app.clone(), who))
    }
}

impl Drop for Seat {
    fn drop(&mut self) {
        let mut seats = self.0.seats.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(n) = seats.get_mut(&self.1) {
            *n -= 1;
            if *n == 0 {
                seats.remove(&self.1);
            }
        }
    }
}

fn public_events(app: Arc<App>, h: HeaderMap) -> Response {
    match Seat::take(&app, &h) {
        Some(seat) => events(app, false, Some(seat)),
        None => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

fn events(app: Arc<App>, all: bool, seat: Option<Seat>) -> Response {
    let rx = app.events.subscribe();
    let s = stream::unfold((app, rx, true, seat), move |(app, mut rx, first, seat)| async move {
        // A slow viewer just skips to the latest state
        if !first && let Err(tokio::sync::broadcast::error::RecvError::Closed) = rx.recv().await {
            return None;
        }
        while rx.try_recv().is_ok() {}
        let ev = sse::Event::default().event("state").data(app.state(all));
        Some((Ok::<_, Infallible>(ev), (app, rx, false, seat)))
    });
    let mut r = sse::Sse::new(s).keep_alive(sse::KeepAlive::default()).into_response();
    r.headers_mut().insert("x-accel-buffering", HeaderValue::from_static("no"));
    r
}

#[derive(Deserialize)]
struct Update {
    name: Option<String>,
    notes: Option<String>,
    hidden: Option<bool>,
    labels: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct NewMark {
    text: String,
    /// Now, if missing
    t: Option<i64>,
}

async fn add_mark(State(app): S, Path(id): Path<i64>, Json(m): Json<NewMark>) -> Response {
    let text: String = m.text.trim().chars().take(60).collect();
    if text.is_empty() {
        return StatusCode::BAD_REQUEST.into_response();
    }
    match app.store.add_mark(id, m.t.unwrap_or_else(crate::now), &text) {
        Ok(true) => Json(json!({ "ok": true })).into_response(),
        Ok(false) => StatusCode::BAD_REQUEST.into_response(),
        Err(e) => fail(e),
    }
}

async fn remove_mark(State(app): S, Path((id, mark)): Path<(i64, i64)>) -> Response {
    match app.store.delete_mark(id, mark) {
        Ok(true) => Json(json!({ "ok": true })).into_response(),
        Ok(false) => StatusCode::NOT_FOUND.into_response(),
        Err(e) => fail(e),
    }
}

#[derive(Deserialize)]
struct Shown {
    hide: Vec<usize>,
}

async fn show_probes(State(app): S, Json(s): Json<Shown>) -> Response {
    if let Err(e) = app.store.set_hidden_probes(&s.hide) {
        return fail(e);
    }
    app.changed().await;
    Json(json!({ "ok": true })).into_response()
}

#[derive(Deserialize)]
struct Look {
    theme: String,
}

async fn set_theme(State(app): S, Json(l): Json<Look>) -> Response {
    match app.store.set_theme(&l.theme) {
        Ok(true) => {
            app.changed().await;
            Json(json!({ "ok": true })).into_response()
        }
        Ok(false) => StatusCode::BAD_REQUEST.into_response(),
        Err(e) => fail(e),
    }
}

async fn update(State(app): S, Path(id): Path<i64>, Json(u): Json<Update>) -> Response {
    let cut = |s: Option<String>, n: usize| s.map(|s| s.trim().chars().take(n).collect::<String>());
    let (name, notes) = (cut(u.name, 80), cut(u.notes, 4000));
    if let Some(l) = u.labels {
        let l: Vec<String> = l.into_iter().take(4).map(|l| l.trim().chars().take(40).collect()).collect();
        if let Err(e) = app.store.set_labels(id, &l) {
            return fail(e);
        }
    }
    match app.store.update(id, name.as_deref(), notes.as_deref(), u.hidden) {
        Ok(true) => {
            app.changed().await;
            Json(json!({ "ok": true })).into_response()
        }
        Ok(false) => StatusCode::NOT_FOUND.into_response(),
        Err(e) => fail(e),
    }
}

async fn remove(State(app): S, Path(id): Path<i64>) -> Response {
    match app.store.delete(id) {
        Ok(Some(true)) => {
            app.changed().await;
            Json(json!({ "ok": true })).into_response()
        }
        Ok(Some(false)) => StatusCode::NOT_FOUND.into_response(),
        Ok(None) => StatusCode::CONFLICT.into_response(),
        Err(e) => fail(e),
    }
}

async fn csv(State(app): S, Path(id): Path<i64>) -> Response {
    let h = match app.store.history(id, 0, true) {
        Ok(Some(h)) => h,
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(e) => return fail(e),
    };
    let mut out = String::from("time,setpoint_c,pit_c,food1_c,food2_c,ambient_c,output,fan,servo\n");
    for (i, t) in h.time.iter().enumerate() {
        out.push_str(&t.to_string());
        for c in [&h.sp, &h.t0, &h.t1, &h.t2, &h.t3, &h.out, &h.fan, &h.servo] {
            out.push(',');
            if let Some(v) = c[i] {
                out.push_str(&v.to_string());
            }
        }
        out.push('\n');
    }
    let name = format!("attachment; filename=\"grillaus-{id}.csv\"");
    ([(header::CONTENT_TYPE, "text/csv".to_string()), (header::CONTENT_DISPOSITION, name)], out).into_response()
}
