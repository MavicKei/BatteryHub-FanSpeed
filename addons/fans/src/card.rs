//! The icons (a chip or a graphics card with a fan in the corner) and the hover card with a chart.
use crate::draw::{Mask, filled, line_mask, make_font};
use crate::fans::{CPU, Reading};
use crate::words::{tr, trf};
use std::time::Instant;
use windows::Win32::Graphics::Gdi::{DeleteObject, HFONT, HGDIOBJ};

// ---- icons --------------------------------------------------------------------------------------

/// A processor: a square with legs. Coordinates from -1 to 1.
fn chip_at(x: f32, y: f32) -> bool {
    let (ax, ay) = (x.abs(), y.abs());
    let (far, near) = (ax.max(ay), ax.min(ay));
    (far > 0.26 && far < 0.68) || ((0.68..1.0).contains(&far) && (near < 0.11 || (near > 0.3 && near < 0.52)))
}

/// A graphics card: a board with two fans, a bracket on the left, contacts below.
fn board_at(x: f32, y: f32) -> bool {
    let fans = (x + 0.3).hypot(y + 0.08).min((x - 0.46).hypot(y + 0.08));
    (x > -0.72 && x < 1.0 && y > -0.6 && y < 0.44 && fans > 0.27)
        || (x > -1.0 && x < -0.76 && y.abs() < 0.82)
        || (x > -0.5 && x < 0.4 && (0.44..0.7).contains(&y))
}

/// A hub and four curved blades.
fn fan_at(x: f32, y: f32) -> bool {
    let r = x.hypot(y);
    if r < 0.24 {
        return true;
    }
    let turn = (y.atan2(x) / std::f32::consts::TAU * 4.0 - r * 0.7).rem_euclid(1.0);
    r > 0.36 && r < 1.0 && turn < 0.58
}

/// `n` x `n` coverage values.
pub fn icon(n: i32, kind: usize) -> Mask {
    let shape = if kind == CPU { chip_at } else { board_at };
    let ink = |dx: f32, dy: f32| {
        let (fx, fy) = ((dx - 0.46) / 0.54, (dy - 0.46) / 0.54);
        // The fan and a gap around it; the rest is the main picture, moved into the other corner.
        if fx.hypot(fy) < 1.2 { fan_at(fx, fy) } else { shape((dx + 0.14) / 0.86, (dy + 0.14) / 0.86) }
    };
    let at = |p: i32, s: i32| (p as f32 + (s as f32 + 0.5) / 4.0) / n as f32 * 2.0 - 1.0;
    let cover = |i: i32| (0..16).filter(|s| ink(at(i % n, s % 4), at(i / n, s / 4))).count() as i32;
    Mask { w: n, h: n, a: (0..n * n).map(|i| (cover(i) * 255 / 16) as u8).collect() }
}

// ---- the card -----------------------------------------------------------------------------------

type Rgb = [u32; 3];

const YELLOW: Rgb = [255, 196, 40];
const AMBER_ON_LIGHT: Rgb = [178, 112, 0];
const RED: Rgb = [255, 82, 82];
const RED_ON_LIGHT: Rgb = [196, 32, 32];

/// The theme (docs/ADDONS.md, `colours`).
pub struct Look {
    text: Rgb,
    dim: Rgb,
    stroke: Rgb,
    accent: Rgb,
    yellow: Rgb,
    red: Rgb,
    light: bool,
    s: f32,
}

impl Look {
    pub fn new(colors: &[u32], light: bool, s: f32) -> Option<Look> {
        let &[_panel, text, dim, stroke, accent, ..] = colors else { return None };
        let [text, dim, stroke, accent] = [text, dim, stroke, accent].map(|v| [v & 0xFF, v >> 8 & 0xFF, v >> 16 & 0xFF]);
        let (yellow, red) = if light { (AMBER_ON_LIGHT, RED_ON_LIGHT) } else { (YELLOW, RED) };
        (s > 0.0 && s <= 8.0).then_some(Look { text, dim, stroke, accent, yellow, red, light, s })
    }

    fn px(&self, v: f32) -> i32 {
        (v * self.s).round() as i32
    }
}

/// A drawn card: premultiplied 0xAARRGGBB.
pub struct Card {
    pub w: i32,
    pub h: i32,
    pub px: Vec<u32>,
}

impl Card {
    fn blend(&mut self, x: i32, y: i32, c: Rgb, a: u32) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h || a == 0 {
            return;
        }
        let a = a.min(255);
        let d = &mut self.px[(y * self.w + x) as usize];
        let part = |from: u32, to: u32| (from * a + (*d >> to & 0xFF) * (255 - a)) / 255;
        *d = part(255, 24) << 24 | part(c[0], 16) << 16 | part(c[1], 8) << 8 | part(c[2], 0);
    }

    fn mask(&mut self, m: &Mask, x: i32, y: i32, c: Rgb) {
        for (i, &a) in m.a.iter().enumerate() {
            self.blend(x + i as i32 % m.w, y + i as i32 / m.w, c, a.into());
        }
    }

    /// The line through `points`, `width` px thick, with a faint fill down to `bottom`.
    fn curve(&mut self, points: &[(f32, f32)], width: f32, (top, bottom): (i32, i32), c: Rgb) {
        for l in points.windows(2) {
            let ((x0, y0), (x1, y1)) = (l[0], l[1]);
            for x in x0 as i32..x1 as i32 {
                let start = y0 + (y1 - y0) * (x as f32 - x0) / (x1 - x0).max(0.001);
                for y in start as i32..bottom {
                    self.blend(x, y, c, (50 * (bottom - y) / (bottom - top).max(1)).max(0) as u32);
                }
            }
        }
        // The line's own coverage first, so that where two pieces meet is not darker.
        let mut cover = vec![0u8; (self.w * self.h) as usize];
        let single = [points.last().copied().unwrap_or_default(); 2];
        for l in points.windows(2).chain([single.as_slice()]) {
            let ((x0, y0), (x1, y1)) = (l[0], l[1]);
            let (dx, dy) = (x1 - x0, y1 - y0);
            let length = (dx * dx + dy * dy).max(0.001);
            for y in (y0.min(y1) - width) as i32..=(y0.max(y1) + width) as i32 {
                for x in (x0.min(x1) - width) as i32..=(x0.max(x1) + width) as i32 {
                    if x < 0 || y < 0 || x >= self.w || y >= self.h {
                        continue;
                    }
                    let t = (((x as f32 + 0.5 - x0) * dx + (y as f32 + 0.5 - y0) * dy) / length).clamp(0.0, 1.0);
                    let far = (x as f32 + 0.5 - x0 - t * dx).hypot(y as f32 + 0.5 - y0 - t * dy);
                    let a = ((width / 2.0 + 0.5 - far).clamp(0.0, 1.0) * 255.0) as u8;
                    let kept = &mut cover[(y * self.w + x) as usize];
                    *kept = (*kept).max(a);
                }
            }
        }
        for (i, &a) in cover.iter().enumerate() {
            self.blend(i as i32 % self.w, i as i32 / self.w, c, a.into());
        }
    }
}

/// What the card shows.
pub struct Shown<'a> {
    pub title: &'a str,
    pub kind: usize,
    pub reading: &'a Reading,
    /// 0 as usual, 1 yellow, 2 red.
    pub level: u32,
    pub stopped: &'a [String],
    pub minutes: u32,
}

/// The fonts of one drawing, deleted with it (a card is drawn once a reading at most).
struct Font(HFONT);

impl Font {
    fn new(t: &Look, px: f32, weight: i32) -> Font {
        Font(make_font(t.px(px), weight, "Segoe UI Variable Text", "Segoe UI", 0))
    }
}

impl Drop for Font {
    fn drop(&mut self) {
        crate::draw::forget_masks();
        let _ = unsafe { DeleteObject(HGDIOBJ(self.0.0)) };
    }
}

pub fn card(s: &Shown, t: &Look, now: Instant) -> Card {
    let px = |v: f32| t.px(v);
    let (small, meta, name, big) = (Font::new(t, 11.0, 400), Font::new(t, 12.0, 400), Font::new(t, 13.0, 600), Font::new(t, 32.0, 600));
    let line = |text: &str, font: &Font| line_mask(text, font.0, t.light);
    let (w, h, pad) = (px(316.0), px(184.0), px(14.0));
    let mut cv = Card { w, h, px: filled((w * h) as usize, 0) };
    let show = |v: Option<u32>| match v {
        None => "\u{2014}".into(),
        Some(v) if s.reading.percent => format!("{v} %"),
        Some(v) => format!("{v} {}", tr("rpm")),
    };
    let right_of = |cv: &mut Card, m: Mask, top: f32, c: Rgb| cv.mask(&m, w - pad - m.w, px(top), c);

    cv.mask(&icon(px(18.0).max(8), s.kind), pad, px(10.0), t.text);
    cv.mask(&line(s.title, &name), pad + px(24.0), px(10.0), t.text);

    let warn = match s.level {
        1 => Some(t.yellow),
        2 => Some(t.red),
        _ => None,
    };
    cv.mask(&line(&show(s.reading.value), &big), pad, px(28.0), warn.unwrap_or(t.text));

    let since = std::time::Duration::from_secs(u64::from(s.minutes) * 60);
    let past: Vec<(f32, u32)> = s.reading.history.iter()
        .map(|p| (now.saturating_duration_since(p.0), p.1))
        .filter(|p| p.0 <= since)
        .map(|p| (p.0.as_secs_f32(), p.1))
        .collect();
    let average = (!past.is_empty()).then(|| (past.iter().map(|p| u64::from(p.1)).sum::<u64>() as f64 / past.len() as f64).round() as u32);
    let (least, most) = (past.iter().map(|p| p.1).min(), past.iter().map(|p| p.1).max());
    right_of(&mut cv, line(&format!("{} {}", tr("Average"), show(average)), &meta), 36.0, t.text);
    right_of(&mut cv, line(&format!("{} {}", tr("max"), show(most)), &small), 54.0, t.dim);

    if !s.stopped.is_empty() {
        let names: Vec<String> = s.stopped.iter().map(|n| tr(n)).collect();
        let text: String = format!("{}: {}", tr("Stopped"), names.join(", ")).chars().take(42).collect();
        cv.mask(&line(&text, &small), pad, px(72.0), t.red);
    } else {
        let text: String = s.reading.sensor.chars().take(40).collect();
        cv.mask(&line(&text, &small), pad, px(72.0), t.dim);
    }

    let (top, bottom, left, right) = (px(90.0), px(148.0), pad, w - pad - px(54.0));
    let step = if s.reading.percent { 10 } else { 100 };
    let low = (least.unwrap_or(0) / step).saturating_sub(1) * step;
    let high = (most.unwrap_or(step) / step + 2) * step;
    for (y, dashed) in [(top, false), ((top + bottom) / 2, true), (bottom, false)] {
        for x in left..right {
            if !dashed || (x - left) % px(5.0).max(1) < px(2.0) {
                cv.blend(x, y, t.stroke, 200);
            }
        }
    }
    right_of(&mut cv, line(&show(Some(high)), &small), 82.0, t.dim);
    right_of(&mut cv, line(&show(Some(low)), &small), 140.0, t.dim);

    let colour = if s.stopped.is_empty() { warn.unwrap_or(t.accent) } else { t.red };
    let points: Vec<(f32, f32)> = past.iter().map(|&(ago, v)| {
        let x = right as f32 - (right - left) as f32 * ago / since.as_secs_f32().max(1.0);
        let y = bottom as f32 - (bottom - top) as f32 * (v - low) as f32 / (high - low) as f32;
        (x, y)
    }).collect();
    if points.is_empty() {
        cv.mask(&line(&tr("No data. Start LHM"), &small), left, px(108.0), t.dim);
    } else {
        cv.curve(&points, 2.0 * t.s, (top, bottom), colour);
    }
    let period = if s.minutes == 1 { "Last 1 minute".to_owned() } else { format!("Last {} minutes", s.minutes) };
    cv.mask(&line(&trf(&period, &[]), &small), left, px(156.0), t.dim);
    let last = line(&tr("Now"), &small);
    cv.mask(&last, right - last.w, px(156.0), t.text);
    cv
}
