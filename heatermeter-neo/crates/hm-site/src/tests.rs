use crate::{App, http, now, source, store::Store};
use axum::Router;
use axum::routing::get;
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

async fn serve(r: Router) -> String {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let a = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, r).await.unwrap() });
    a
}

/// A device in Fahrenheit with ten minutes of history. Counts its streams.
async fn device(streams: Arc<AtomicUsize>) -> String {
    let t0 = now() - 600;
    let history = move |axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String, i64>>| async move {
        let t: Vec<i64> = (q["from"].max(t0)..=q["to"].min(t0 + 590)).collect();
        let col = |v: f64| vec![Some(v); t.len()];
        axum::Json(json!({"step": 1, "time": t, "sp": col(225.0), "t0": col(212.0), "t1": [], "t2": [], "t3": [],
            "out": col(20.0), "fan": [], "servo": []}))
    };
    let events = move || async move {
        streams.fetch_add(1, Ordering::SeqCst);
        let s = futures_util::stream::unfold((), |()| async {
            tokio::time::sleep(Duration::from_millis(200)).await;
            let v = json!({"time": now(), "set": 225, "lid": 0, "fan": {"c": 20, "f": 20, "s": 20}, "ip": "10.1.2.3",
                "temps": [{"n": "BGE", "c": 212.0, "a": {"l": -40, "h": -200, "r": null}}]});
            Some((Ok::<_, std::convert::Infallible>(format!("event: hmstatus\ndata: {v}\n\n")), ()))
        });
        axum::body::Body::from_stream(s)
    };
    serve(
        Router::new()
            .route("/api/v2/config", get(async || axum::Json(json!({"u": "F"}))))
            .route(
                "/api/v2/sessions",
                get(async move || axum::Json(json!([{"id": 1, "started": t0, "last": t0 + 590}]))),
            )
            .route("/api/v2/sessions/1/history", get(history))
            .route("/api/v2/events", get(events)),
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn one_reader_many_viewers_and_separate_admin() {
    let streams = Arc::new(AtomicUsize::new(0));
    let app = App::new(&device(streams.clone()).await, Store::memory(), 0, "avain");
    tokio::spawn(source::run(app.clone()));
    let (public, admin) = (serve(http::public(app.clone())).await, serve(http::admin(app.clone())).await);
    assert_eq!(reqwest::get(format!("{admin}/hallinta/api/cooks")).await.unwrap().status(), 403, "past the login");
    let mut h = reqwest::header::HeaderMap::new();
    h.insert("x-hm-key", "avain".parse().unwrap());
    let c = reqwest::Client::builder().default_headers(h).build().unwrap();
    let json = async |u: String| c.get(u).send().await.unwrap().json::<Value>().await.unwrap();

    let mut cooks = Value::Null;
    for _ in 0..50 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        cooks = json(format!("{public}/api/cooks")).await;
        if cooks[0]["last"].as_i64().is_some_and(|l| l > now() - 5) {
            break;
        }
    }
    assert_eq!(cooks.as_array().unwrap().len(), 1, "history and live are one cook: {cooks}");
    let h = json(format!("{public}/api/cooks/1/history")).await;
    assert!(h["time"].as_array().unwrap().len() > 590);
    assert!(h["t0"].as_array().unwrap().iter().all(|v| v == 100.0), "all Celsius");

    // a hundred viewers, still one connection to the device
    let mut viewers = Vec::new();
    for i in 0..100 {
        let mut r =
            c.get(format!("{public}/api/events")).header("x-real-ip", format!("192.0.2.{i}")).send().await.unwrap();
        viewers.push(tokio::spawn(async move {
            let mut text = String::new();
            while text.matches("event: state").count() < 3 {
                text.push_str(std::str::from_utf8(&r.chunk().await.unwrap().unwrap()).unwrap());
            }
            text
        }));
    }
    for v in viewers {
        let text = tokio::time::timeout(Duration::from_secs(10), v).await.unwrap().unwrap();
        assert!(text.contains("BGE") && !text.contains("10.1.2.3"));
    }
    assert_eq!(streams.load(Ordering::SeqCst), 1);

    // one visitor cannot take all the places, nor the admin's
    let mut open = Vec::new();
    for i in 0..41 {
        let r = c.get(format!("{public}/api/events")).header("x-real-ip", format!("2001:db8::{i:x}")).send();
        open.push(r.await.unwrap());
    }
    let state = json(format!("{public}/api/state")).await;
    assert!(state["viewers"].as_u64().unwrap() >= 40, "{state}");
    assert_eq!((open[39].status().as_u16(), open[40].status().as_u16()), (200, 503));
    assert_eq!(c.get(format!("{admin}/hallinta/api/events")).send().await.unwrap().status(), 200);
    drop(open);

    // nothing can be changed through the public server
    let edit = json!({"name": "Rinta", "notes": "salainen", "hidden": false, "labels": ["Muna"]});
    for u in ["/api/cooks/1", "/hallinta/api/cooks/1"] {
        let r = c.patch(format!("{public}{u}")).header("origin", &public).json(&edit).send().await.unwrap();
        assert!(!r.status().is_success(), "{u}: {}", r.status());
    }
    let url = format!("{admin}/hallinta/api/cooks/1");
    let r = c.patch(&url).header("origin", "https://evil.example").json(&edit).send().await.unwrap();
    assert_eq!(r.status(), 403);
    assert_eq!(c.patch(&url).json(&edit).send().await.unwrap().status(), 403, "no origin");
    assert_eq!(c.patch(&url).header("origin", &admin).json(&edit).send().await.unwrap().status(), 200);
    let cooks = json(format!("{public}/api/cooks")).await;
    assert_eq!((&cooks[0]["name"], &cooks[0]["notes"]), (&json!("Rinta"), &json!("")), "notes are private");
    assert_eq!((&cooks[0]["probes"], &cooks[0]["device_probes"]), (&json!(["Muna"]), &json!([])));
    let live = json(format!("{public}/api/state")).await;
    assert_eq!(live["live"]["temps"][0]["n"], "Muna");
    assert_eq!(live["hide"], json!([]));
    let r = c
        .patch(format!("{admin}/hallinta/api/probes"))
        .header("origin", &admin)
        .json(&json!({"hide": [0, 3, 9]}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    assert_eq!(json(format!("{public}/api/state")).await["hide"], json!([3]), "the pit cannot be hidden");
    let look = async |on: &str, theme: &str| {
        let r = c.patch(format!("{on}/hallinta/api/theme")).header("origin", on).json(&json!({"theme": theme}));
        r.send().await.unwrap().status().as_u16()
    };
    assert_eq!(live["theme"], "perus");
    assert_eq!((look(&admin, "kawaii").await, look(&admin, "\"><script>").await), (200, 400));
    assert_ne!(look(&public, "perus").await, 200, "only on the admin page");
    assert_eq!(json(format!("{public}/api/state")).await["theme"], "kawaii");
    let mark = async |t: i64| {
        let m = json!({"text": " Savua ", "t": t});
        c.post(format!("{url}/marks")).header("origin", &admin).json(&m).send().await.unwrap().status().as_u16()
    };
    let last = cooks[0]["last"].as_i64().unwrap();
    assert_eq!((mark(last).await, mark(last + 9_000).await, mark(5).await), (200, 400, 400));
    let r = c.post(format!("{public}/api/cooks/1/marks")).header("origin", &public).json(&json!({"text": "x"}));
    assert_ne!(r.send().await.unwrap().status(), 200, "only on the admin page");
    let marks = json(format!("{public}/api/cooks")).await[0]["marks"].clone();
    assert_eq!(marks, json!([{"id": 1, "t": last, "text": "Savua"}]));
    let gone = c.delete(format!("{url}/marks/1")).header("origin", &admin).send().await.unwrap();
    assert_eq!(gone.status(), 200);
    assert_eq!(json(format!("{public}/api/cooks")).await[0]["marks"], json!([]));
    assert_eq!(c.delete(&url).header("origin", &admin).send().await.unwrap().status(), 409, "still going on");

    // the preview of a pasted link
    c.patch(&url).header("origin", &admin).json(&json!({"name": "A \"<b>"})).send().await.unwrap();
    let page = async |p: &str| c.get(format!("{public}/{p}")).send().await.unwrap().text().await.unwrap();
    let html = page("").await;
    assert!(
        html.contains("og:title\" content=\"A &quot;&lt;b&gt;\"") && html.contains(&format!("{public}/preview/1-"))
    );
    let r = c.get(format!("{public}/preview/1-5.png")).send().await.unwrap();
    assert_eq!((r.status().as_u16(), r.headers()["content-type"].to_str().unwrap()), (200, "image/png"));
    assert!(r.bytes().await.unwrap().starts_with(b"\x89PNG"));
    let slack = c.get(&public).header("user-agent", "Slackbot-LinkExpanding 1.0").send().await.unwrap();
    assert!(slack.text().await.unwrap().contains("-s.png"));
    assert_eq!(c.get(format!("{public}/preview/1-5-s.png")).send().await.unwrap().status(), 200);
    assert_eq!(c.get(format!("{public}/tarina.png")).send().await.unwrap().status(), 200);
    assert_eq!(c.get(format!("{public}/preview/2-5.png")).send().await.unwrap().status(), 404);
    assert!(page("g/1").await.contains("A &quot;") && !page("g/2").await.contains("A &quot;"));

    // hiding the cook hides everything about it
    c.patch(&url).header("origin", &admin).json(&json!({"hidden": true})).send().await.unwrap();
    assert_eq!(
        json(format!("{public}/api/state")).await,
        json!({"online": false, "live": null, "hide": [3], "theme": "kawaii", "viewers": 0})
    );
    assert!(!page("").await.contains("A &quot;"));
    assert_eq!(c.get(format!("{public}/preview/1-5.png")).send().await.unwrap().status(), 404, "hidden");
    assert_eq!(c.get(format!("{public}/tarina.png")).send().await.unwrap().status(), 404, "hidden");
    assert_eq!(json(format!("{public}/api/cooks")).await, json!([]));
    assert_eq!(c.get(format!("{public}/api/cooks/1/history")).send().await.unwrap().status(), 404);
    assert_eq!(json(format!("{admin}/hallinta/api/cooks")).await[0]["notes"], "salainen");
    let csv = c.get(format!("{url}/csv")).send().await.unwrap().text().await.unwrap();
    assert!(csv.lines().count() > 590);
}

/// The server's list, the page's list and the page itself go together.
#[test]
fn themes() {
    let web = include_str!("../../../web/src/site/themes/index.ts");
    for t in crate::store::THEMES {
        assert!(web.contains(&format!("id: '{t}'")), "{t} is missing from web/src/site/themes");
    }
    assert_eq!(web.matches("id: '").count(), crate::store::THEMES.len());
    let html = http::themed(include_str!("../../../web/site.html"), "kawaii");
    assert!(html.contains("<html data-skin=\"kawaii\" lang=\"fi\">"));
}

/// Every third history request fails and the clock of an old session is ahead:
/// what was fetched is not asked for again, and recording goes on.
#[tokio::test(flavor = "multi_thread")]
async fn bad_connection_does_not_hammer_the_device() {
    let n = Arc::new(AtomicUsize::new(0));
    let (count, t0) = (n.clone(), now() - 5 * 3600);
    let history = move |axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String, i64>>| async move {
        if count.fetch_add(1, Ordering::SeqCst) % 3 == 2 {
            return Err(axum::http::StatusCode::INTERNAL_SERVER_ERROR);
        }
        let t: Vec<i64> = (q["from"]..=q["to"].min(t0 + 5 * 3600)).step_by(10).collect();
        Ok(axum::Json(json!({"step": 10, "time": t, "sp": vec![107.0; t.len()], "t0": vec![110.0; t.len()]})))
    };
    let events = async || {
        axum::body::Body::from_stream(futures_util::stream::pending::<Result<String, std::convert::Infallible>>())
    };
    let ahead = now() + 86_400;
    let dev = serve(
        Router::new()
            .route("/api/v2/config", get(async || axum::Json(json!({"u": "C"}))))
            .route(
                "/api/v2/sessions",
                get(async move || {
                    axum::Json(json!([{"id": 1, "started": t0, "last": t0 + 5 * 3600 - 20},
                        {"id": 2, "started": ahead, "last": ahead + 10}]))
                }),
            )
            .route("/api/v2/sessions/{id}/history", get(history))
            .route("/api/v2/events", get(events)),
    )
    .await;
    let app = App::new(&dev, Store::memory(), 0, "");
    tokio::spawn(source::run(app.clone()));
    for _ in 0..300 {
        if app.store.seen() > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(app.store.cooks(true).unwrap().len(), 1);
    assert!(app.store.seen() <= now(), "the session ahead of time is left out");
    assert!(n.load(Ordering::SeqCst) <= 10, "{} requests", n.load(Ordering::SeqCst));
}
