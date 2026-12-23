//! The picture of a pasted link: the name of the cook, the temperatures and
//! the chart, drawn as an SVG and turned into a PNG.

use crate::App;
use crate::store::{Cook, History};
use resvg::{tiny_skia, usvg};
use std::fmt::Write;
use std::sync::{Arc, LazyLock};

const COLORS: [&str; 4] = ["#bb1869", "#6d55d8", "#00a480", "#d9731a"];
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Shape {
    /// What most programs show for a link
    Wide,
    /// For Slack, which cuts a small square out of the middle of a wide one
    Square,
    /// To post as a story: room for a link sticker below the card
    Story,
}

/// The chart: left, top, right, bottom
const BOX: (f64, f64, f64, f64) = (130.0, 332.0, 1110.0, 592.0);
const STORY_BOX: (f64, f64, f64, f64) = (170.0, 1080.0, 980.0, 1360.0);
const SQUARE_BOX: (f64, f64, f64, f64) = (56.0, 436.0, 574.0, 610.0);
/// Room for the name, before the characters
const NAME_WIDTH: f64 = 780.0;

static FONTS: LazyLock<usvg::FontdbResolver> = LazyLock::new(|| {
    let mut db = usvg::fontdb::Database::new();
    db.load_font_data(include_bytes!("../assets/baloo-2-700.ttf").to_vec());
    usvg::FontdbResolver::new(|| Arc::new(db))
});
static CARD: LazyLock<Option<tiny_skia::Pixmap>> =
    LazyLock::new(|| tiny_skia::Pixmap::decode_png(include_bytes!("../assets/preview-card.png")).ok());
static STORY_CARD: LazyLock<Option<tiny_skia::Pixmap>> =
    LazyLock::new(|| tiny_skia::Pixmap::decode_png(include_bytes!("../assets/preview-story.png")).ok());
static SQUARE_CARD: LazyLock<Option<tiny_skia::Pixmap>> =
    LazyLock::new(|| tiny_skia::Pixmap::decode_png(include_bytes!("../assets/preview-square.png")).ok());

pub fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// `None` when there is no such public cook or nothing to draw.
pub fn png(app: &App, id: i64, shape: Shape) -> Option<Vec<u8>> {
    let cook = app.store.cooks(false).ok()?.into_iter().find(|c| c.id == id)?;
    let h = app.store.history(id, 480, false).ok()??;
    let live = app.live_view().filter(|_| cook.current);
    let fahrenheit = app.unit() == 'F';
    let hide = app.store.hidden_probes();
    let now = live.map(|l| l.temps.iter().map(|p| p.c).collect::<Vec<_>>());
    render(&svg(&cook, &h, now.as_deref(), &hide, fahrenheit, shape), shape)
}

fn render(svg: &str, shape: Shape) -> Option<Vec<u8>> {
    let opt = usvg::Options { font_family: "Baloo 2".into(), ..Default::default() };
    let fonts = usvg::Resolvers { font: &*FONTS, ..Default::default() };
    let tree = usvg::Tree::from_str(svg, &opt, &fonts).map_err(|e| tracing::error!("preview: {e}")).ok()?;
    let card = match shape {
        Shape::Wide => &CARD,
        Shape::Square => &SQUARE_CARD,
        Shape::Story => &STORY_CARD,
    };
    let mut to = (*card).as_ref()?.clone();
    resvg::render(&tree, tiny_skia::Transform::identity(), &mut to.as_mut());
    to.encode_png().ok()
}

fn text(o: &mut String, x: f64, y: f64, size: f64, color: &str, anchor: &str, s: &str) {
    let _ = write!(
        o,
        r#"<text x="{x:.0}" y="{y:.0}" font-family="Baloo 2" font-weight="700" font-size="{size:.0}" fill="{color}" text-anchor="{anchor}">{}</text>"#,
        escape(s)
    );
}

fn svg(
    cook: &Cook,
    h: &History,
    now: Option<&[Option<f64>]>,
    hide: &[usize],
    fahrenheit: bool,
    shape: Shape,
) -> String {
    let deg = |c: f64| if fahrenheit { c * 1.8 + 32.0 } else { c };
    let mut o = String::from(r#"<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="1920">"#);

    if shape != Shape::Square {
        let name: String = match cook.name.as_str() {
            "" => "HeaterMeter".into(),
            n if n.chars().count() > 40 => n.chars().take(39).chain(['…']).collect(),
            n => n.into(),
        };
        let tall = shape == Shape::Story;
        let (width, most) = if tall { (960.0, 120.0) } else { (NAME_WIDTH, 76.0) };
        let size = (width / (name.chars().count() as f64 * 0.56)).min(most);
        let (x, y, anchor) = if tall { (540.0, 350.0, "middle") } else { (44.0, 100.0, "start") };
        text(&mut o, x, y, size, "#3a2a3f", anchor, &name);
        let mins = (cook.last - cook.started) / 60;
        let state = if cook.current { "Käynnissä · " } else { "Kesto " };
        let line = format!("{state}{} h {:02} min", mins / 60, mins % 60);
        let (x, y, size) = if tall { (540.0, 424.0, 48.0) } else { (46.0, 152.0, 36.0) };
        text(&mut o, x, y, size, "#5d4763", anchor, &line);
    }

    // the last probe is inside the controller: not worth a place here
    let series = [&h.t0, &h.t1, &h.t2];
    let shown: Vec<usize> =
        (0..3).filter(|i| (*i == 0 || !hide.contains(i)) && series[*i].iter().any(Option::is_some)).collect();
    for (k, i) in shown.iter().enumerate() {
        let value = now.and_then(|n| n.get(*i).copied().flatten());
        if shape == Shape::Square {
            if let Some(v) = value {
                let x = 315.0 + 180.0 * (k as f64 - (shown.len() - 1) as f64 / 2.0);
                text(&mut o, x, 408.0, 76.0, COLORS[*i], "middle", &format!("{:.0}°", deg(v)));
            }
            continue;
        }
        let (left, apart, down) = if shape == Shape::Story { (104.0, 310.0, 712.0) } else { (80.0, 355.0, 0.0) };
        let x = left + apart * k as f64;
        let _ = write!(o, r#"<circle cx="{}" cy="{}" r="11" fill="{}"/>"#, x + 11.0, 224.0 + down, COLORS[*i]);
        let label: String = cook.probes.get(*i).map_or("", |s| s).chars().take(18).collect();
        text(&mut o, x + 34.0, 234.0 + down, 30.0, "#5d4763", "start", &label);
        if let Some(v) = value {
            let unit = if fahrenheit { 'F' } else { 'C' };
            text(&mut o, x, 294.0 + down, 60.0, "#3a2a3f", "start", &format!("{:.0} °{unit}", deg(v)));
        }
    }

    let (l, t, r, b) = match shape {
        Shape::Wide => BOX,
        Shape::Square => SQUARE_BOX,
        Shape::Story => STORY_BOX,
    };
    let (Some(from), Some(to)) = (h.time.first(), h.time.last()) else { return o + "</svg>" };
    let span = (to - from).max(1) as f64;
    let values = || shown.iter().flat_map(|i| series[*i].iter().flatten().map(|v| deg(*v)));
    // a flare while lighting must not flatten the rest
    let mut sorted: Vec<f64> = values().collect();
    sorted.sort_by(f64::total_cmp);
    let high = sorted.get(sorted.len() * 98 / 100).copied().unwrap_or(100.0);
    let step = [10.0, 25.0, 50.0, 100.0, 200.0].into_iter().find(|s| high * 1.1 / s <= 5.0).unwrap_or(500.0);
    let max = (high * 1.1 / step).ceil().max(1.0) * step;
    let y = |v: f64| b - v.clamp(0.0, max) / max * (b - t);
    for k in 0..=(max / step) as i32 {
        let v = f64::from(k) * step;
        let _ =
            write!(o, r##"<path d="M{l} {0:.1}H{r}" stroke="#3a2a3f" stroke-opacity=".12" stroke-width="2"/>"##, y(v));
        if shape != Shape::Square {
            text(&mut o, l - 14.0, y(v) + 8.0, 24.0, "#8c7590", "end", &format!("{v:.0}°"));
        }
    }
    let gap = (h.step * 5).max(300);
    for i in &shown {
        let (mut d, mut last) = (String::new(), i64::MIN / 2);
        for (at, v) in h.time.iter().zip(series[*i]) {
            let Some(v) = v else { continue };
            let pen = if at - last > gap { 'M' } else { 'L' };
            let _ = write!(d, "{pen}{:.1} {:.1}", l + (at - from) as f64 / span * (r - l), y(deg(*v)));
            last = *at;
        }
        let _ = write!(
            o,
            r#"<path d="{d}" fill="none" stroke="{}" stroke-width="{}" stroke-linejoin="round" stroke-linecap="round"/>"#,
            COLORS[*i],
            if shape == Shape::Square { 11 } else { 5 }
        );
    }
    o + "</svg>"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_a_picture() {
        let cook = Cook {
            marks: vec![],
            id: 1,
            name: "Joulukinkku <2026> & muuta".into(),
            notes: String::new(),
            started: 0,
            last: 17_100,
            hidden: false,
            probes: ["Big Green Egg", "Kinkku 1", "Kinkku 2", "Muu"].map(String::from).to_vec(),
            labels: vec![],
            device_probes: vec![],
            current: true,
        };
        let time: Vec<i64> = (0..480).map(|i| i * 36).collect();
        let line = |a: f64, k: f64| time.iter().map(|t| Some(a + k * *t as f64)).collect::<Vec<_>>();
        let h = History {
            step: 36,
            t0: line(110.0, 0.0),
            t1: line(3.0, 0.002),
            t2: line(4.0, 0.002),
            time,
            ..Default::default()
        };
        let s = svg(&cook, &h, Some(&[Some(110.0), Some(37.0), None]), &[2], true, Shape::Wide);
        assert!(s.contains("230 °F") && s.contains("&lt;2026&gt; &amp;") && !s.contains("Kinkku 2"));
        let empty = svg(&cook, &History::default(), None, &[], false, Shape::Wide);
        let small = svg(&cook, &h, Some(&[Some(110.0), Some(37.0), Some(38.0)]), &[], true, Shape::Square);
        let tall = svg(&cook, &h, Some(&[Some(110.0), Some(37.0), Some(38.0)]), &[], true, Shape::Story);
        assert!(small.contains("230°") && !small.contains("Joulukinkku"));
        for (s, shape) in [(s, Shape::Wide), (empty, Shape::Wide), (small, Shape::Square), (tall, Shape::Story)] {
            let png = render(&s, shape).unwrap();
            if let Ok(to) = std::env::var("HM_PREVIEW_OUT") {
                std::fs::write(format!("{to}/{}.png", png.len()), &png).unwrap();
            }
            assert!(png.starts_with(b"\x89PNG") && png.len() < 300_000, "{}", png.len());
        }
    }
}
