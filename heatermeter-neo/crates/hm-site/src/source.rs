//! Reads the HeaterMeter: a single event stream, and its history for the parts
//! that were missed. Nothing is ever written to the device.

use crate::store::{History, Sample};
use crate::{App, now};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc;

/// The device sends at least a comment every five seconds
const SILENCE: Duration = Duration::from_secs(30);

/// What viewers see. Temperatures are Celsius.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Live {
    pub time: i64,
    /// Unit the device is set to: the default for viewers
    pub unit: char,
    pub set: Option<f64>,
    /// Manual output %, when there is no setpoint
    pub manual: Option<f64>,
    pub lid: f64,
    pub out: Option<f64>,
    pub fan: Option<f64>,
    pub servo: Option<f64>,
    pub temps: Vec<Probe>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Probe {
    pub n: String,
    pub c: Option<f64>,
    /// Degrees per hour
    pub dph: Option<f64>,
    pub lo: Option<f64>,
    pub hi: Option<f64>,
    pub ring: Option<String>,
}

fn f_to_c(v: f64) -> f64 {
    (v - 32.0) / 1.8
}

fn round(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// Convert a status message of the device. Only the known fields pass.
pub fn parse(v: &Value, unit: char, now: i64) -> Option<Live> {
    let deg = |x: f64| round(if unit == 'F' { f_to_c(x) } else { x });
    let time = v["time"].as_i64()?;
    let set = v["set"].as_f64();
    let limit = |x: &Value| x.as_f64().filter(|l| *l > 0.0).map(deg);
    let temps = v["temps"].as_array()?.iter().take(4).map(|p| Probe {
        n: p["n"].as_str().unwrap_or("").chars().take(40).collect(),
        c: p["c"].as_f64().map(deg),
        dph: p["dph"].as_f64().map(|d| round(if unit == 'F' { d / 1.8 } else { d })),
        lo: limit(&p["a"]["l"]),
        hi: limit(&p["a"]["h"]),
        ring: p["a"]["r"].as_str().map(|s| s.chars().take(1).collect()),
    });
    Some(Live {
        // the device has no clock of its own: right after a start it is behind
        time: if (time - now).abs() > 120 { now } else { time },
        unit,
        set: set.filter(|s| *s > 0.0).map(deg),
        manual: set.filter(|s| *s <= 0.0).map(|s| -s),
        lid: v["lid"].as_f64().unwrap_or(0.0),
        out: v["fan"]["c"].as_f64(),
        fan: v["fan"]["f"].as_f64(),
        servo: v["fan"]["s"].as_f64(),
        temps: temps.collect(),
    })
}

impl Live {
    fn sample(&self) -> Sample {
        let mut temps = [None; 4];
        for (slot, p) in temps.iter_mut().zip(&self.temps) {
            *slot = p.c;
        }
        let out = if self.lid > 0.0 { Some(-self.lid) } else { self.out };
        Sample { t: self.time, sp: self.set, temps, out, fan: self.fan, servo: self.servo }
    }
}

/// Fetched history has no unit. The newest sample of a session is in `unit`;
/// going back, a switch shows as the setpoint and the pit changing at once,
/// the pit exactly by a conversion. The pit alone is not enough: opening the
/// lid can move it by as much.
pub fn to_celsius(mut rows: Vec<Sample>, unit: char) -> Vec<Sample> {
    let mut f = unit == 'F';
    let conv = |v: f64, f: bool| if f { v * 1.8 + 32.0 } else { f_to_c(v) };
    // does going from `a` to the later `b` look like a switch out of the other unit?
    type Key = (i64, Option<f64>, Option<f64>);
    let switched = |a: Key, b: Key, f: bool| match (a, b) {
        ((t0, Some(s0), p0), (t1, Some(s1), p1)) if (s0 - s1).abs() > 15.0 => match (p0, p1) {
            (Some(p0), Some(p1)) if t1 - t0 <= 120 => (p0 - p1).abs() > 15.0 && (conv(p0, f) - p1).abs() < 15.0,
            _ => (conv(s0, f) - s1).abs() < 1.5,
        },
        _ => false,
    };
    let key = |r: &Sample| (r.t, r.sp, r.temps[0]);
    let mut later: Option<Key> = None;
    let mut keep = vec![true; rows.len()];
    for i in (0..rows.len()).rev() {
        let raw = key(&rows[i]);
        if let Some(b) = later {
            if switched(raw, b, f) {
                f = !f;
            } else if raw.1 != b.1 && i > 0 && switched(key(&rows[i - 1]), b, f) {
                // an average over the switch: neither unit
                keep[i] = false;
                continue;
            }
        }
        later = Some(raw);
        if f {
            let r = &mut rows[i];
            for v in r.temps.iter_mut().chain([&mut r.sp]).flatten() {
                *v = f_to_c(*v);
            }
        }
    }
    let mut k = keep.into_iter();
    rows.retain(|_| k.next().unwrap_or(true));
    rows
}

/// The unit an older session ended in, by its last setpoint: smoking is done
/// at 90-150 C, which is 200-300 F.
fn guess_unit(rows: &[Sample], now: char) -> char {
    match rows.iter().rev().find_map(|r| r.sp) {
        Some(sp) => {
            if sp >= 180.0 {
                'F'
            } else {
                'C'
            }
        }
        None => now,
    }
}

/// Splits an event stream into (event, data).
#[derive(Default)]
pub struct Frames(Vec<u8>);

impl Frames {
    pub fn push(&mut self, chunk: &[u8]) -> Vec<(String, String)> {
        self.0.extend_from_slice(chunk);
        let mut out = Vec::new();
        while let Some(end) = self.0.windows(2).position(|w| w == b"\n\n") {
            let raw: Vec<u8> = self.0.drain(..end + 2).collect();
            let (mut ev, mut data) = (String::new(), String::new());
            for l in String::from_utf8_lossy(&raw).lines() {
                if let Some(v) = l.strip_prefix("event: ") {
                    ev = v.into();
                } else if let Some(v) = l.strip_prefix("data: ") {
                    data.push_str(v);
                }
            }
            if !ev.is_empty() {
                out.push((ev, data));
            }
        }
        out
    }
}

type E = Box<dyn std::error::Error + Send + Sync>;

struct Device<'a> {
    app: &'a App,
    http: reqwest::Client,
    /// Fetched hours by (session, start): after a broken connection the
    /// device is not asked for them again
    done: Mutex<HashMap<(i64, i64), Vec<Sample>>>,
}

impl Device<'_> {
    async fn get<T: for<'d> Deserialize<'d>>(&self, path: &str) -> Result<T, E> {
        let r = self.http.get(format!("{}/api/v2{path}", self.app.source)).timeout(Duration::from_secs(30));
        Ok(r.send().await?.error_for_status()?.json().await?)
    }

    async fn unit(&self) -> Result<char, E> {
        let c: Value = self.get("/config").await?;
        match c["u"].as_str() {
            Some("C") => Ok('C'),
            Some("F") => Ok('F'),
            _ => Err("the device does not know its unit yet".into()),
        }
    }

    /// Fetch what the device recorded after `from`, gently.
    async fn missed(&self, from: i64, unit: char) -> Result<Vec<Sample>, E> {
        #[derive(Deserialize)]
        struct Session {
            id: i64,
            started: i64,
            last: i64,
        }
        let mut sessions: Vec<Session> = self.get("/sessions").await?;
        sessions.sort_by_key(|s| s.started);
        let newest = sessions.last().map(|s| s.id);
        let limit = now() + 120;
        let mut all = Vec::new();
        for s in sessions.iter().filter(|s| s.last > from) {
            let mut rows = Vec::new();
            let mut a = s.started.max(from + 1);
            // every second for a short break, else every ten
            let (step, slice) = if s.last - a <= 900 { (1, 900) } else { (10, 3600) };
            while a <= s.last {
                let b = a + slice - 1;
                let key = (s.id, a);
                let old = self.done.lock().unwrap_or_else(|e| e.into_inner()).get(&key).cloned();
                if let Some(old) = old {
                    rows.extend(old);
                    a = b + 1;
                    continue;
                }
                let h: History = self.get(&format!("/sessions/{}/history?from={a}&to={b}&step={step}", s.id)).await?;
                let at = |c: &[Option<f64>], i: usize| c.get(i).copied().flatten();
                let part: Vec<Sample> = h
                    .time
                    .iter()
                    .enumerate()
                    .map(|(i, t)| Sample {
                        t: *t,
                        sp: at(&h.sp, i),
                        temps: [at(&h.t0, i), at(&h.t1, i), at(&h.t2, i), at(&h.t3, i)],
                        out: at(&h.out, i),
                        fan: at(&h.fan, i),
                        servo: at(&h.servo, i),
                    })
                    .collect();
                if b < s.last {
                    self.done.lock().unwrap_or_else(|e| e.into_inner()).insert(key, part.clone());
                }
                rows.extend(part);
                a = b + 1;
                tokio::time::sleep(Duration::from_millis(self.app.pause_ms)).await;
            }
            // a clock that was ahead would make everything after it look old
            rows.retain(|r| r.t <= limit);
            let u = if Some(s.id) == newest { unit } else { guess_unit(&rows, unit) };
            all.extend(to_celsius(rows, u));
        }
        self.done.lock().unwrap_or_else(|e| e.into_inner()).clear();
        all.sort_by_key(|r: &Sample| r.t);
        all.dedup_by_key(|r| r.t);
        Ok(all)
    }

    async fn follow(&self, connected: &mut bool) -> Result<(), E> {
        let mut unit = self.unit().await?;
        let req = self.http.get(format!("{}/api/v2/events", self.app.source)).send();
        let resp = tokio::time::timeout(SILENCE, req).await??.error_for_status()?;
        let mut stream = resp.bytes_stream();
        let (tx, mut rx) = mpsc::unbounded_channel::<Sample>();

        let first_unit = unit;
        let read = async {
            let mut frames = Frames::default();
            let mut started = false;
            let mut before: Option<(Option<f64>, Option<f64>)> = None;
            loop {
                let chunk = tokio::time::timeout(SILENCE, stream.next()).await?.ok_or("stream ended")??;
                for (ev, data) in frames.push(&chunk) {
                    if ev != "hmstatus" {
                        continue;
                    }
                    let Ok(v) = serde_json::from_str::<Value>(&data) else { continue };
                    // A new stream starts with the last status, however old
                    let first = !std::mem::replace(&mut started, true);
                    if first && v["time"].as_i64().is_none_or(|t| (t - now()).abs() > 120) {
                        continue;
                    }
                    let key = (v["set"].as_f64(), v["temps"][0]["c"].as_f64());
                    let jump = match (before.replace(key), key) {
                        (Some((s0, _)), (s1, _)) if s0 != s1 => true,
                        (Some((_, Some(a))), (_, Some(b))) => (a - b).abs() > 15.0,
                        _ => false,
                    };
                    if jump {
                        unit = self.unit().await?;
                    }
                    if let Some(l) = parse(&v, unit, now()) {
                        self.app.store.set_names(l.temps.iter().map(|p| p.n.clone()).collect())?;
                        let _ = tx.send(l.sample());
                        self.app.set_heard();
                        self.app.publish(l);
                    }
                }
            }
            #[allow(unreachable_code)]
            Ok::<(), E>(())
        };
        let store = async {
            let rows = self.missed(self.app.store.seen(), first_unit).await?;
            if !rows.is_empty() {
                tracing::info!("fetched {} samples from the device", rows.len());
            }
            for s in rows {
                self.app.store.feed(s)?;
            }
            // only now: a failing history must not be retried every few seconds
            *connected = true;
            while let Some(s) = rx.recv().await {
                self.app.store.feed(s)?;
            }
            Ok::<(), E>(())
        };
        tokio::try_join!(read, store).map(|_| ())
    }
}

pub async fn run(app: Arc<App>) {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let http = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .user_agent("hm-site")
        .build()
        .expect("http client");
    let dev = Device { app: &app, http, done: Default::default() };
    let mut wait = 2;
    loop {
        let mut connected = false;
        if let Err(e) = dev.follow(&mut connected).await {
            tracing::warn!("device: {e}");
        }
        if connected {
            wait = 2;
        }
        tokio::time::sleep(Duration::from_secs(wait)).await;
        wait = (wait * 2).min(60);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn status_in_fahrenheit() {
        let v = json!({"time": 1000, "set": 225, "lid": 0, "ip": "192.168.1.2",
            "fan": {"c": 10, "f": 10, "s": null}, "temps": [
            {"n": "BGE", "c": 212.0, "dph": 18.0, "a": {"l": -40, "h": 250, "r": "H"}}, {"n": "Meat", "c": null, "a": {}}]});
        let l = parse(&v, 'F', 1010).unwrap();
        assert_eq!((l.time, l.set, l.temps[0].c, l.temps[0].dph), (1000, Some(107.22), Some(100.0), Some(10.0)));
        assert_eq!((l.temps[0].lo, l.temps[0].hi, l.temps[1].c), (None, Some(121.11), None));
        assert!(!serde_json::to_string(&l).unwrap().contains("192.168"));
        assert_eq!(parse(&v, 'F', 99_000).unwrap().time, 99_000, "clock not set yet");
    }

    #[test]
    fn unit_switch_in_history() {
        let row = |t, sp, pit| Sample { t, sp: Some(sp), temps: [Some(pit), None, None, None], ..Default::default() };
        // C, then an average over the switch, then F
        let rows = vec![row(10, 117.0, 126.0), row(20, 117.0, 126.0), row(30, 190.0, 200.0), row(40, 243.0, 258.0)];
        let r = to_celsius(rows, 'F');
        assert_eq!(r.iter().map(|s| s.t).collect::<Vec<_>>(), [10, 20, 40]);
        assert!(r.iter().all(|s| (s.temps[0].unwrap() - 126.0).abs() < 1.0 && (s.sp.unwrap() - 117.0).abs() < 1.0));
        // the lid: the pit alone moves as if converted, the setpoint does not
        let r = to_celsius(vec![row(1, 225.0, 245.0), row(2, 225.0, 110.0), row(3, 225.0, 230.0)], 'F');
        assert!(r.iter().all(|s| (s.sp.unwrap() - 107.2).abs() < 0.1), "{r:?}");
        assert!((r[0].temps[0].unwrap() - 118.3).abs() < 0.1);
        // switched by typing another setpoint, and without a pit probe
        let r = to_celsius(vec![row(1, 117.0, 130.0), row(2, 225.0, 266.0)], 'F');
        assert_eq!(r[0].temps[0], Some(130.0));
        let mut two = vec![row(1, 117.0, 0.0), row(2, 243.0, 0.0)];
        two.iter_mut().for_each(|s| s.temps[0] = None);
        assert_eq!(to_celsius(two, 'F')[0].sp, Some(117.0));
        // across a break only an exact conversion of the setpoint counts
        let r = to_celsius(vec![row(1, 107.0, 40.0), row(9_000, 150.0, 2.0)], 'C');
        assert_eq!(r[0].temps[0], Some(40.0));
        assert_eq!((guess_unit(&[row(1, 225.0, 40.0)], 'C'), guess_unit(&[row(1, 107.0, 40.0)], 'F')), ('F', 'C'));
        // normal heating is left alone
        let r = to_celsius(vec![row(1, 107.0, 20.0), row(2, 107.0, 32.0), row(3, 107.0, 60.0)], 'C');
        assert_eq!(r.iter().map(|s| s.temps[0].unwrap()).collect::<Vec<_>>(), [20.0, 32.0, 60.0]);
    }

    #[test]
    fn frames_split_anywhere() {
        let mut f = Frames::default();
        assert!(f.push(b"retry: 1000\n\n:\n\nevent: hmst").is_empty());
        assert_eq!(f.push(b"atus\ndata: {}\n\nev"), [("hmstatus".to_string(), "{}".to_string())]);
    }
}
