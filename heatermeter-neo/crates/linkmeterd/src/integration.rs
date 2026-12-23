//! End-to-end tests: the daemon running against the built-in simulator.

use super::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

async fn start() -> (AppRef, std::net::SocketAddr, tempfile::TempDir) {
    // for the HTTP clients the tests create themselves
    let _ = rustls::crypto::ring::default_provider().install_default();
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = Config::default();
    cfg.daemon.serial_device = "sim".into();
    cfg.daemon.data_dir = dir.path().join("data");
    cfg.daemon.ssdp = false;
    cfg.firmware.enabled = false;
    cfg.wifi.enabled = false;
    let app = setup(cfg, Overrides::default(), dir.path().join("config.toml")).await.unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(axum::serve(listener, http::router(app.clone())).into_future());
    // wait for the simulator handshake and a first status
    for _ in 0..50 {
        if app.device.status_json() != "{}" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    (app, addr, dir)
}

/// HeaterMeterClient (MeterMonitor/SMUSHI) sends a bare HTTP/1.1 request
/// without a Host header and parses chunked SSE where each chunk holds
/// complete lines.
#[tokio::test(flavor = "multi_thread")]
async fn heatermeterclient_stream_compat() {
    let (_app, addr, _dir) = start().await;
    let mut s = tokio::net::TcpStream::connect(addr).await.unwrap();
    s.write_all(b"GET /luci/lm/stream HTTP/1.1\r\n\r\n").await.unwrap();
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(4);
    while tokio::time::Instant::now() < deadline {
        match tokio::time::timeout(std::time::Duration::from_millis(500), s.read(&mut tmp)).await {
            Ok(Ok(n)) if n > 0 => buf.extend_from_slice(&tmp[..n]),
            _ => {}
        }
        if String::from_utf8_lossy(&buf).matches("event: hmstatus").count() >= 2 {
            break;
        }
    }
    let text = String::from_utf8_lossy(&buf).to_string();
    let (head, body) = text.split_once("\r\n\r\n").expect("headers");
    assert!(head.starts_with("HTTP/1.1 200"), "{head}");
    assert!(head.to_ascii_lowercase().contains("transfer-encoding: chunked"));
    assert!(head.to_ascii_lowercase().contains("text/event-stream"));
    // Decode chunks and check every chunk ends on a line boundary
    let mut rest = body;
    let mut events = Vec::new();
    while let Some((size, after)) = rest.split_once("\r\n") {
        let Ok(n) = usize::from_str_radix(size.trim(), 16) else { break };
        if n == 0 || after.len() < n + 2 {
            break;
        }
        let chunk = &after[..n];
        assert!(chunk.ends_with('\n'), "chunk must end with a newline: {chunk:?}");
        events.push(chunk.to_string());
        rest = &after[n + 2..];
    }
    assert_eq!(events[0], "retry: 1000\n\n");
    let status = events.iter().find(|e| e.starts_with("event: hmstatus\n")).expect("hmstatus event");
    let json = status.trim_end().strip_prefix("event: hmstatus\ndata: ").unwrap();
    assert!(json.len() < 1024, "status must fit the client's 1024 byte buffer");
    let v: serde_json::Value = serde_json::from_str(json).unwrap();
    assert!(v["temps"].as_array().unwrap().len() == 4);
    assert!(v["fan"]["c"].is_number());
}

#[tokio::test(flavor = "multi_thread")]
async fn captive_portal_redirects_ap_clients() {
    use tower::ServiceExt;
    let (app, _addr, _dir) = start().await;
    let req = |ip: &str, host: &str| {
        let mut r = axum::http::Request::builder()
            .uri("/generate_204")
            .header("host", host)
            .body(axum::body::Body::empty())
            .unwrap();
        r.extensions_mut().insert(axum::extract::ConnectInfo(tls::Client {
            addr: format!("{ip}:5000").parse().unwrap(),
            https: false,
        }));
        r
    };
    // AP not running: nothing special
    let r = http::router(app.clone()).oneshot(req("192.168.201.10", "connectivitycheck.gstatic.com")).await.unwrap();
    assert_eq!(r.status(), 200);
    app.wifi.set_ap_active(true);
    // phone on the AP asking for another host is sent to the device
    let r = http::router(app.clone()).oneshot(req("192.168.201.10", "connectivitycheck.gstatic.com")).await.unwrap();
    assert_eq!(r.status(), 307);
    assert_eq!(r.headers()["location"], "http://192.168.201.1/");
    // requests to the device itself are served
    let r = http::router(app.clone()).oneshot(req("192.168.201.10", "192.168.201.1")).await.unwrap();
    assert_eq!(r.status(), 200);
    // LAN clients are never redirected
    let r = http::router(app.clone()).oneshot(req("192.168.1.10", "grill.example")).await.unwrap();
    assert_eq!(r.status(), 200);
}

#[tokio::test(flavor = "multi_thread")]
async fn boot_config_admin_password_and_ap() {
    let (app, _addr, dir) = start().await;
    let file = dir.path().join("heatermeter.txt");
    std::fs::write(&file, "# test\nadmin_password = grillimestari\nap_ssid = Savustin\nap_password = short\n").unwrap();
    let log = bootconfig::apply_file(&app, &file).await;
    assert!(log.iter().any(|l| l.contains("admin password set")), "{log:?}");
    assert!(log.iter().any(|l| l.contains("ap_password: must be 8-63")), "{log:?}");
    let cfg = app.config();
    assert!(http::verify_password("grillimestari", &cfg.auth.password_hash));
    assert_eq!(cfg.wifi.ap_ssid, "Savustin");
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(!text.contains("grillimestari"), "{text}");
    assert!(text.contains("# admin_password: asetettu"));
    // applying again re-applies nothing; the invalid AP password is still reported
    let log = bootconfig::apply_file(&app, &file).await;
    assert_eq!(log, vec!["ap_password: must be 8-63 characters, ignored".to_string()]);
}

#[tokio::test(flavor = "multi_thread")]
async fn legacy_endpoints() {
    let (app, addr, _dir) = start().await;
    let base = format!("http://{addr}");
    let c = reqwest::Client::new();
    let st: serde_json::Value = c.get(format!("{base}/luci/lm/hmstatus")).send().await.unwrap().json().await.unwrap();
    assert!(st["time"].is_number());
    let conf: serde_json::Value = c.get(format!("{base}/luci/lm/conf")).send().await.unwrap().json().await.unwrap();
    assert_eq!(conf["ucid"], hm_sim::VERSION);
    let v: serde_json::Value = c.get(format!("{base}/luci/lm/api/version")).send().await.unwrap().json().await.unwrap();
    assert_eq!(v["api"], 1);
    let pit = c.get(format!("{base}/luci/lm/api/status/temps/0/n")).send().await.unwrap().text().await.unwrap();
    assert_eq!(pit, "Pit");
    // write without key is refused, with key accepted
    let r = c.post(format!("{base}/luci/lm/api/config")).form(&[("sp", "250")]).send().await.unwrap();
    assert_eq!(r.status(), 403);
    let key = app.config().api.key;
    let r = c.post(format!("{base}/luci/lm/api/config")).form(&[("sp", "250"), ("apikey", &key)]).send().await.unwrap();
    assert_eq!(r.status(), 200);
    assert!(r.text().await.unwrap().contains("sp to 250 = OK"));
    // the simulator applies the setpoint
    let mut ok = false;
    for _ in 0..40 {
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        if app.device.read(|c| c.status.set.clone()) == "250" {
            ok = true;
            break;
        }
    }
    assert!(ok, "setpoint not applied");
    app.storage.flush().unwrap();
    let hist = c.get(format!("{base}/luci/lm/hist")).send().await.unwrap().text().await.unwrap();
    assert!(hist.lines().count() >= 1, "{hist}");
}

const HEX: &str = ":100000000C9435000C945D000C945D000C945D0024\n:00000001FF\n";

/// Hand written multipart body (field name, value).
fn multipart(fields: &[(&str, &str)]) -> (String, String) {
    let mut b = String::new();
    for (k, v) in fields {
        let file = if *k == "hexfile" { "; filename=\"a.hex\"" } else { "" };
        b.push_str(&format!("--XX\r\nContent-Disposition: form-data; name=\"{k}\"{file}\r\n\r\n{v}\r\n"));
    }
    b.push_str("--XX--\r\n");
    ("multipart/form-data; boundary=XX".into(), b)
}

async fn wait_for(what: &str, f: impl Fn() -> bool) {
    for _ in 0..100 {
        if f() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    panic!("timed out waiting for {what}");
}

#[tokio::test(flavor = "multi_thread")]
async fn guest_read_off_protects_every_read_endpoint() {
    let (app, addr, _dir) = start().await;
    app.update_config(|c| {
        c.auth.password_hash = http::hash_password("secret1").unwrap();
        c.auth.guest_read = Some(false);
    })
    .unwrap();
    let key = app.config().api.key;
    let c = reqwest::Client::new();
    for p in [
        "luci/lm/hmstatus",
        "luci/lm/rfstatus",
        "luci/lm/conf",
        "luci/lm/hist",
        "luci/lm/stream",
        "luci/lm/light",
        "luci/admin/lm/light",
        "luci/lm/api/status",
        "luci/lm/api/status/set",
        "luci/lm/api/config",
        "luci/lm/api/config/sp",
        "api/v2/status",
        "api/v2/config",
        "api/v2/events",
        "api/v2/sessions",
        "api/v2/sessions/current/history",
        "api/v2/sessions/current/csv",
        "api/v2/diag/peaks",
    ] {
        let st = c.get(format!("http://{addr}/{p}")).send().await.unwrap().status().as_u16();
        assert!(st == 401 || st == 403, "{p} is open without login: {st}");
    }
    // the API key still gives access, also as a query parameter
    let st = c.get(format!("http://{addr}/luci/lm/hmstatus?apikey={key}")).send().await.unwrap().status();
    assert_eq!(st, 200);
    let st = c.get(format!("http://{addr}/api/v2/status")).bearer_auth(&key).send().await.unwrap().status();
    assert_eq!(st, 200);
}

#[tokio::test(flavor = "multi_thread")]
async fn admin_endpoints_need_login() {
    let (app, addr, _dir) = start().await;
    app.update_config(|c| c.auth.password_hash = http::hash_password("secret1").unwrap()).unwrap();
    let c = reqwest::Client::new();
    for (m, p) in [
        ("GET", "settings"),
        ("POST", "reboot"),
        ("POST", "sessions/new"),
        ("POST", "sessions/import"),
        ("DELETE", "sessions/1"),
        ("POST", "sessions/1/continue"),
        ("POST", "apikey/regenerate"),
        ("GET", "firmware"),
        ("POST", "firmware"),
        ("GET", "remote"),
        ("GET", "wifi/status"),
        ("GET", "wifi/scan"),
        ("POST", "wifi/hotspot"),
        ("DELETE", "wifi/hotspot"),
        ("POST", "unkprobe/start"),
    ] {
        let r = c.request(m.parse().unwrap(), format!("http://{addr}/api/v2/{p}")).send().await.unwrap();
        assert_eq!(r.status(), 401, "{m} {p}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn firmware_upload_without_key_touches_nothing() {
    let (_app, addr, _dir) = start().await;
    let file = std::env::temp_dir().join("lm-upload.hex");
    let _ = std::fs::remove_file(&file);
    let (ct, body) = multipart(&[("hexfile", HEX)]);
    let r = reqwest::Client::new()
        .post(format!("http://{addr}/luci/lm/api/fw"))
        .header("content-type", ct)
        .body(body)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 403);
    assert!(!file.exists(), "unauthenticated upload was written to disk");
}

#[tokio::test(flavor = "multi_thread")]
async fn state_changes_resist_cross_site_requests() {
    let (app, addr, _dir) = start().await;
    let key = app.config().api.key;
    let c = reqwest::Client::new();
    let url = format!("http://{addr}/luci/admin/lm/set");
    // a plain link must not change anything, even when no password is set
    assert_eq!(c.get(format!("{url}?sp=300")).send().await.unwrap().status(), 403);
    assert_eq!(c.get(format!("http://{addr}/luci/admin/lm/reboot")).send().await.unwrap().status(), 403);
    // neither may a form or script on another site
    let evil = |u: String| c.post(u).header("origin", "http://evil.example").form(&[("sp", "300")]);
    assert_eq!(evil(url.clone()).send().await.unwrap().status(), 403);
    let r = c.post(format!("http://{addr}/api/v2/reboot")).header("origin", "http://evil.example");
    assert_eq!(r.send().await.unwrap().status(), 403);
    // the device's own pages and API key clients still work
    let r = c.post(&url).header("origin", format!("http://{addr}")).form(&[("sp", "230")]).send().await.unwrap();
    assert_eq!(r.status(), 200);
    assert_eq!(c.get(format!("{url}?sp=231&apikey={key}")).send().await.unwrap().status(), 200);
}

#[tokio::test(flavor = "multi_thread")]
async fn invalid_ap_settings_are_rejected() {
    let (app, addr, _dir) = start().await;
    let c = reqwest::Client::new();
    let url = format!("http://{addr}/api/v2/settings");
    let old = app.config().wifi;
    for (k, v) in [("ap_password", "grill".to_string()), ("ap_ssid", "ä".repeat(20)), ("ap_ssid", String::new())] {
        let mut w = serde_json::to_value(&old).unwrap();
        w[k] = v.clone().into();
        let r = c.patch(&url).json(&serde_json::json!({ "wifi": w })).send().await.unwrap();
        assert_eq!(r.status(), 400, "{k}={v}");
    }
    assert_eq!(app.config().wifi, old);
}

#[tokio::test(flavor = "multi_thread")]
async fn saving_one_section_keeps_the_others() {
    let (app, addr, _dir) = start().await;
    app.update_config(|c| {
        c.ramp.enabled = false;
        c.smtp.password = "hunter2".into();
    })
    .unwrap();
    let r = reqwest::Client::new()
        .patch(format!("http://{addr}/api/v2/settings"))
        .json(&serde_json::json!({ "ui": { "user_css": "body{}", "hide_probes": [3] }, "guest_read": true }))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let cfg = app.config();
    assert_eq!(cfg.ui.user_css, "body{}");
    let info: serde_json::Value =
        reqwest::get(format!("http://{addr}/api/v2/info")).await.unwrap().json().await.unwrap();
    assert_eq!(info["hide_probes"], serde_json::json!([3]));
    assert!(!cfg.ramp.enabled);
    assert_eq!(cfg.smtp.password, "hunter2");
}

/// The boot file is processed while HeaterMeter is already configured, so
/// units must not depend on seeing the config handshake.
#[tokio::test(flavor = "multi_thread")]
async fn boot_config_units_applied_once() {
    let (app, _addr, dir) = start().await;
    wait_for("handshake", || app.device.read(|c| c.config_complete())).await;
    let file = dir.path().join("heatermeter.txt");
    app.device.set("al", "-40,-200,-40,165,0,0,0,0").unwrap();
    app.device.set("pidi", "0.02").unwrap();
    let cfg = |k: &str| app.device.read(|c| c.config_map().get(k).map(|v| v.as_str())).unwrap_or_default();
    wait_for("alarm set", || cfg("palh1") == "165" && cfg("pidi") == "0.02").await;
    let pidp: f64 = cfg("pidp").parse().unwrap();
    std::fs::write(&file, "units = c\n").unwrap();
    bootconfig::apply_file(&app, &file).await;
    let units = || app.device.read(|c| c.config_map().get("u").map(|v| v.as_str()));
    wait_for("Celsius", || units().as_deref() == Some("C")).await;
    wait_for("converted setpoint", || app.device.read(|c| c.status.set.clone()) == "107").await;
    wait_for("remembered", || bootconfig::load_state(&app).contains_key("units")).await;
    // the alarm limits and PID gains follow
    wait_for("alarm in Celsius", || cfg("palh1") == "74" && cfg("pidi") == "0.036").await;
    assert_eq!(cfg("palh0"), "-93", "stays disabled");
    assert!((cfg("pidp").parse::<f64>().unwrap() - pidp * 1.8).abs() < 0.01);
    // and come back, also when typed as "225F" (before other values of the request)
    let vals = vec![("pidd".to_string(), "6".to_string()), ("sp".to_string(), "225f".to_string())];
    http::api::api_set(&app, "test", vals).await;
    wait_for("Fahrenheit", || cfg("u") == "F" && cfg("palh1") == "165" && cfg("pidi") == "0.02" && cfg("pidd") == "6")
        .await;
    assert_eq!(cfg("palh0"), "-199");
    app.device.set_setpoint("107C").unwrap();
    wait_for("Celsius again", || cfg("palh1") == "74").await;
    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    let log = bootconfig::apply_file(&app, &file).await;
    assert!(log.is_empty(), "applied again: {log:?}");
}

/// `linkmeterd --simulate` on a real installation must leave its file alone.
#[tokio::test(flavor = "multi_thread")]
async fn simulate_does_not_change_the_config_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let before = Config::default();
    let o = Overrides { simulate: true, data_dir: Some(dir.path().join("data")), ..Default::default() };
    let app = setup(before.clone(), o, path.clone()).await.unwrap();
    assert_eq!(app.config().daemon.serial_device, "sim");
    app.update_config(|c| c.daemon.lidtrack_enabled = true).unwrap();
    let saved = Config::load(&path).unwrap();
    assert!(saved.daemon.lidtrack_enabled);
    assert_eq!(saved.daemon.serial_device, before.daemon.serial_device);
    assert_eq!(saved.daemon.data_dir, before.daemon.data_dir);
    assert_eq!(saved.firmware, before.firmware);
    assert_eq!(saved.wifi, before.wifi);
}

#[tokio::test(flavor = "multi_thread")]
async fn imports_old_rrd() {
    let (app, addr, _dir) = start().await;
    let rrd = include_bytes!("../testdata/lm-32bit.rrd");
    let send = |data: Vec<u8>| {
        let mut b =
            b"--XX\r\nContent-Disposition: form-data; name=\"rrd\"; filename=\"Kylki 2019.rrd\"\r\n\r\n".to_vec();
        b.extend(data);
        b.extend(b"\r\n--XX--\r\n");
        reqwest::Client::new()
            .post(format!("http://{addr}/api/v2/sessions/import"))
            .header("content-type", "multipart/form-data; boundary=XX")
            .body(b)
            .send()
    };
    assert_eq!(send(rrd.to_vec()).await.unwrap().status(), 200);
    assert_eq!(send(rrd.to_vec()).await.unwrap().status(), 409);
    assert_eq!(send(b"junk".to_vec()).await.unwrap().status(), 400);
    let list = app.storage.sessions().unwrap();
    let s = list.iter().find(|s| s.name == "Kylki 2019").expect("imported cook");
    assert!(!s.current);
    assert_eq!(s.last, 1_700_000_900);
}

/// The noise dump request reaches HeaterMeter and its samples come back.
#[tokio::test(flavor = "multi_thread")]
async fn noise_dump_events() {
    let (app, _addr, _dir) = start().await;
    let mut rx = app.device.subscribe();
    app.device.set("tp", ",5").unwrap();
    let got = tokio::time::timeout(std::time::Duration::from_secs(12), async {
        loop {
            if let Ok(e) = rx.recv().await
                && e.name == "noisedump"
            {
                return e.data.to_string();
            }
        }
    })
    .await
    .expect("noise dump");
    assert!(got.starts_with("\"+"), "{got}");
}

fn self_signed(dir: &std::path::Path, name: &str) -> String {
    let c = rcgen::generate_simple_self_signed([name.to_string()]).unwrap();
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join("fullchain.pem"), c.cert.pem()).unwrap();
    std::fs::write(dir.join("key.pem"), c.signing_key.serialize_pem()).unwrap();
    c.cert.pem()
}

#[tokio::test(flavor = "multi_thread")]
async fn https_with_certificate_on_disk() {
    let (app, _addr, _dir) = start().await;
    let fqdn = "grill.example.com";
    let port = |a: std::net::SocketAddr| a.port();
    let https = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    // plain HTTP with connection info, as in run()
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let http_addr = l.local_addr().unwrap();
    let service = http::router(app.clone()).into_make_service_with_connect_info::<tls::Client>();
    tokio::spawn(axum::serve(l, service).into_future());
    let client = |pem: Option<String>| {
        let mut b = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .resolve(fqdn, "127.0.0.1:0".parse().unwrap());
        if let Some(p) = pem {
            b = b.tls_certs_only([reqwest::Certificate::from_pem(p.as_bytes()).unwrap()]);
        }
        b.build().unwrap()
    };

    app.update_config(|c| {
        c.tls.enabled = true;
        c.tls.fqdn = fqdn.into();
        c.tls.listen = https.to_string();
    })
    .unwrap();
    // no certificate yet: HTTP must keep working
    let url = format!("http://{fqdn}:{}/", port(http_addr));
    assert_eq!(client(None).get(&url).send().await.unwrap().status(), 200);

    let pem = self_signed(&tls::dir(&app), fqdn);
    app.tls.load(&tls::dir(&app)).unwrap();
    let r = client(None).get(format!("{url}settings?x=1")).send().await.unwrap();
    assert_eq!(r.status(), 307);
    assert_eq!(r.headers()["location"], format!("https://{fqdn}:{}/settings?x=1", port(https)));
    // old devices and the other names stay on HTTP
    let legacy = format!("http://{fqdn}:{}/luci/lm/hmstatus", port(http_addr));
    assert_eq!(client(None).get(legacy).send().await.unwrap().status(), 200);
    assert_eq!(client(None).get(format!("http://{http_addr}/")).send().await.unwrap().status(), 200);

    let c = client(Some(pem));
    let base = format!("https://{fqdn}:{}", port(https));
    let mut up = false;
    for _ in 0..50 {
        up = c.get(format!("{base}/luci/lm/hmstatus")).send().await.is_ok_and(|r| r.status() == 200);
        if up {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert!(up, "HTTPS does not answer");
    // changes from our own HTTPS page are accepted, and the login cookie is Secure
    let r = c
        .post(format!("{base}/api/v2/auth/password"))
        .header("origin", &base)
        .json(&serde_json::json!({ "new": "secret1" }))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let cookie = r.headers()["set-cookie"].to_str().unwrap().to_string();
    assert!(cookie.ends_with("; Secure"), "{cookie}");
    let cookie = cookie.split(';').next().unwrap().to_string();
    let r = c.post(format!("{base}/api/v2/reboot")).header("origin", &base).header("cookie", &cookie);
    assert_eq!(r.send().await.unwrap().status(), 200);

    // a renewed certificate is used without a restart
    let pem2 = self_signed(&tls::dir(&app), fqdn);
    app.tls.load(&tls::dir(&app)).unwrap();
    let r = client(Some(pem2)).get(format!("{base}/luci/lm/hmstatus")).send().await;
    assert_eq!(r.unwrap().status(), 200);
}

/// Address records: ours are updated, somebody else's are left alone.
#[tokio::test(flavor = "multi_thread")]
async fn dns_record_is_only_changed_if_ours() {
    use axum::extract::{Path, State};
    use axum::{Json, routing::get, routing::put};
    use serde_json::{Value, json};
    use std::sync::Mutex;
    let (app, _addr, _dir) = start().await;
    type Db = Arc<Mutex<Vec<Value>>>;
    let db: Db = Default::default();
    let ok = |v: Value| Json(json!({ "success": true, "result": v }));
    let zones = move |q: axum::extract::RawQuery| async move {
        // only the parent domain is a zone
        ok(if q.0.as_deref() == Some("name=example.com") { json!([{ "id": "z1" }]) } else { json!([]) })
    };
    let router = axum::Router::new()
        .route("/zones", get(zones))
        .route(
            "/zones/z1/dns_records",
            get(move |State(d): State<Db>| async move { ok(json!(*d.lock().unwrap())) }).post(
                move |State(d): State<Db>, Json(mut r): Json<Value>| async move {
                    r["id"] = "r1".into();
                    d.lock().unwrap().push(r.clone());
                    ok(r)
                },
            ),
        )
        .route(
            "/zones/z1/dns_records/{id}",
            put(move |State(d): State<Db>, Path(id): Path<String>, Json(mut r): Json<Value>| async move {
                r["id"] = id.into();
                *d.lock().unwrap() = vec![r.clone()];
                ok(r)
            }),
        )
        .with_state(db.clone());
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let cfg = config::TlsConfig {
        cloudflare_api: format!("http://{}", l.local_addr().unwrap()),
        cloudflare_token: "t".into(),
        ..Default::default()
    };
    tokio::spawn(axum::serve(l, router).into_future());
    let cf = acme::Cloudflare::new(app.http().unwrap(), &cfg);
    let content = || db.lock().unwrap()[0]["content"].clone();

    assert_eq!(cf.set_address("grill.example.com", "192.168.1.5").await, Ok(true));
    assert_eq!(cf.set_address("grill.example.com", "192.168.1.5").await, Ok(false));
    assert_eq!(cf.set_address("grill.example.com", "192.168.1.6").await, Ok(true));
    assert_eq!(content(), "192.168.1.6");
    db.lock().unwrap()[0]["comment"] = "my web server".into();
    assert!(cf.set_address("grill.example.com", "192.168.1.7").await.is_err());
    assert_eq!(content(), "192.168.1.6");
    // wrong zone: a clear message instead of a guess
    assert!(cf.set_address("grill.other.org", "192.168.1.7").await.unwrap_err().contains("Zone:Read"));
}

#[tokio::test(flavor = "multi_thread")]
async fn boot_config_https_and_tailscale() {
    let (app, _addr, dir) = start().await;
    let file = dir.path().join("heatermeter.txt");
    let text = "fqdn = Grill.Example.com\ncloudflare_api_token = abcdefghijklmnop1234\ndns_address = lan\n\
                tailscale_auth_key = example-auth-key-0001\nletsencrypt_email = me@example.com\n";
    std::fs::write(&file, text).unwrap();
    let log = bootconfig::apply_file(&app, &file).await;
    let cfg = app.config();
    assert!(cfg.tls.enabled, "{log:?}");
    assert_eq!(cfg.tls.fqdn, "grill.example.com");
    assert_eq!(cfg.tls.cloudflare_token, "abcdefghijklmnop1234");
    assert_eq!(cfg.tailscale.auth_key, "example-auth-key-0001");
    let after = std::fs::read_to_string(&file).unwrap();
    assert!(!after.contains("abcdefghijklmnop") && !after.contains("example-auth"), "{after}");
    assert!(!log.join(" ").contains("example-auth"), "secrets must not be logged");
    assert!(bootconfig::apply_file(&app, &file).await.is_empty());
    // a reset from the LCD must not cut off remote access
    app.update_config(Config::factory_reset).unwrap();
    assert_eq!(app.config().tls.fqdn, "grill.example.com");
}

/// Hashes in the format of `local/set-secrets.py`.
#[tokio::test(flavor = "multi_thread")]
async fn boot_config_accepts_password_hash() {
    // Python: hashlib.pbkdf2_hmac("sha256", "grillimestari".encode(), b"0123456789abcdef", 1000)
    let hash = include_str!("../testdata/admin-hash.txt").trim();
    let (app, addr, dir) = start().await;
    let file = dir.path().join("heatermeter.txt");
    std::fs::write(&file, format!("admin_password = {hash}\n")).unwrap();
    bootconfig::apply_file(&app, &file).await;
    assert_eq!(app.config().auth.password_hash, hash, "the hash must not be hashed again");
    let login = |pw: &str| {
        let body = serde_json::json!({ "password": pw });
        reqwest::Client::new().post(format!("http://{addr}/api/v2/auth/login")).json(&body).send()
    };
    assert_eq!(login("wrong").await.unwrap().status(), 401);
    assert_eq!(login(hash).await.unwrap().status(), 401, "the hash itself is not a password");
    assert_eq!(login("grillimestari").await.unwrap().status(), 200);
    assert!(app.config().auth.password_hash.starts_with("$argon2id$"));
    assert_eq!(login("grillimestari").await.unwrap().status(), 200);
    // a truncated hash must not become the password
    std::fs::write(&file, format!("admin_password = {}\n", &hash[..40])).unwrap();
    let log = bootconfig::apply_file(&app, &file).await;
    assert!(log[0].contains("damaged"), "{log:?}");
}
