//! The official Fan speed add-on: the CPU's and the graphics card's fan as readings. BatteryHub
//! shows them in the widgets' own style; the icons and the hover card with a chart are drawn here.
#[path = "../../draw.rs"]
mod draw;
#[path = "../../shared.rs"]
mod shared;
#[path = "../../words.rs"]
mod words;
mod card;
mod fans;
mod lang;
mod sensors;
use draw::{Ask, Take};
use fans::{CPU, Choice, GPU, Reading};
use shared::{Got, Host};
use std::ffi::c_void;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use words::tr;

const KEYS: [&str; 2] = ["cpu", "gpu"];
/// So long the stop sign is on, and as long off.
const BLINK: Duration = Duration::from_millis(800);

/// What the drawing needs of what was measured.
#[derive(Default)]
struct State {
    readings: [Reading; 2],
    stopped: Vec<String>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
/// When the hover card was drawn last: while it is open, every reading is said.
static LOOKED: Mutex<Option<Instant>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Clone, Copy)]
struct Limits {
    full: u32,
    yellow: u32,
    red: u32,
    colours: bool,
}

fn limits() -> Limits {
    Limits {
        full: shared::number("MaxRpm", 3000).clamp(500, 20000),
        yellow: shared::number("Yellow", 75),
        red: shared::number("Red", 90),
        colours: shared::flag("Colours", true),
    }
}

fn percent(r: &Reading, l: Limits) -> u32 {
    let full = if r.percent { 100 } else { l.full };
    r.value.map_or(0, |v| ((u64::from(v) * 100 + u64::from(full) / 2) / u64::from(full)).min(100) as u32)
}

/// 0 as usual, 1 yellow, 2 red.
fn level(r: &Reading, l: Limits) -> u32 {
    let p = percent(r, l);
    match r.value {
        None => 0,
        _ if !l.colours => 0,
        _ if p >= l.red => 2,
        _ if p >= l.yellow => 1,
        _ => 0,
    }
}

/// Both readings as BatteryHub takes them (docs/ADDONS.md, "Readings"). `alarm`: a CPU or case fan
/// stands, and whether its sign is on just now.
fn line(readings: &[Reading; 2], l: Limits, numbers: bool, alarm: Option<bool>) -> String {
    let said: Vec<String> = [CPU, GPU].into_iter().map(|i| {
        let r = &readings[i];
        let stall = alarm.filter(|_| i == CPU);
        let text = match r.value {
            _ if !numbers => " ".to_owned(),
            None => "\u{2014}".to_owned(),
            Some(v) if r.percent => format!("{v} %"),
            Some(v) => format!("{v} {}", tr("rpm")),
        };
        let room = if numbers { format!("8888 {}", tr("rpm")) } else { " ".to_owned() };
        // An empty label: BatteryHub takes our icon. "!" it cuts into its corner itself.
        let label = if stall == Some(true) { "!" } else { "" };
        let hot = stall.unwrap_or_else(|| level(r, l) == 2);
        format!(r#"{{"widget":"{}","label":"{label}","text":"{text}","fill":{},"hot":{hot},"room":["{room}"]}}"#, KEYS[i], percent(r, l))
    }).collect();
    format!(r#"{{"readings":[{}]}}"#, said.join(","))
}

/// One look at the sensors.
fn measure(choice: &mut Choice, nvidia: &mut Instant, offered: &mut String) {
    let found = sensors::web();
    let (cpu, gpu, others) = choice.choose(&found, &shared::setting("CpuFan"));
    let list: Vec<_> = others.iter().map(|f| (f.id.clone(), format!("{} ({})", f.name, f.id.trim_matches('/')), String::new())).collect();
    if !list.is_empty() {
        shared::offer(&shared::home(), &list, offered);
    }
    choice.watch(&others, cpu);
    let of = |f: &sensors::Fan| (f.value, false, f.name.clone());
    let cpu = cpu.map(of);
    let mut gpu = gpu.map(of);
    let now = Instant::now();
    if gpu.is_none() && *nvidia <= now {
        gpu = sensors::nvidia().map(|(v, name)| (v, true, name));
        // Without such a card it is not asked for all the time.
        if gpu.is_none() {
            *nvidia = now + Duration::from_secs(60);
        }
    }
    let mut state = lock(&STATE);
    let state = state.get_or_insert_with(State::default);
    state.readings[CPU].take(cpu, now);
    state.readings[GPU].take(gpu, now);
    state.stopped.clone_from(&choice.stopped);
}

/// # Safety
/// Called by BatteryHub with a valid folder and callbacks (see shared.rs).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bh_addon_run(folder: *const u16, len: usize, ctx: *mut c_void, poll: shared::Poll, emit: shared::Emit) {
    shared::init(&unsafe { shared::folder(folder, len) }, &[]);
    let host = Host { ctx, poll, emit };
    shared::watch_panics("fan-speed");
    shared::log("fan-speed", "started");
    let (mut choice, mut offered, mut said) = (Choice::default(), String::new(), String::new());
    let started = Instant::now();
    let (mut due, mut nvidia) = (started, started);
    loop {
        let mut rest = due.saturating_duration_since(Instant::now()).as_millis() as u32 + 1;
        // While a fan stands, its sign blinks.
        if !choice.stopped.is_empty() {
            rest = rest.min(100);
        }
        match host.wait(rest) {
            Got::End => break,
            Got::Command(_) => {}
            Got::Nothing => {
                let timed = due <= Instant::now();
                if timed {
                    measure(&mut choice, &mut nvidia, &mut offered);
                    due = Instant::now() + Duration::from_secs(shared::number("Seconds", 2).clamp(1, 60).into());
                }
                let alarm = (!choice.stopped.is_empty() && shared::flag("Stall", true))
                    .then(|| (started.elapsed().as_millis() / BLINK.as_millis()) % 2 == 0);
                let line = lock(&STATE).as_ref().map(|s| line(&s.readings, limits(), shared::flag("Numbers", true), alarm));
                let Some(line) = line else { continue };
                // A card that is open shows more than the reading: it is drawn again with every one.
                let open = timed && lock(&LOOKED).is_some_and(|t| t.elapsed() < Duration::from_secs(10));
                if line != said || open {
                    if !host.say(&line) {
                        break;
                    }
                    said = line;
                }
            }
        }
    }
    *lock(&STATE) = None;
}

/// The icons and the hover card (docs/ADDONS.md, "Drawing").
///
/// # Safety
/// `ask` is valid for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bh_addon_draw(ask: *const Ask, ctx: *mut c_void, take: Take) -> i32 {
    let a = unsafe { &*ask };
    let kind = match a.key() {
        "cpu" => CPU,
        "gpu" => GPU,
        _ => return 0,
    };
    match a.view {
        2 => {
            let Some(look) = card::Look::new(a.colors(), a.light != 0, a.scale) else { return 0 };
            *lock(&LOOKED) = Some(Instant::now());
            // A copy, so that the sensors do not wait while the card is drawn.
            let (reading, stopped) = lock(&STATE).as_ref().map(|s| (s.readings[kind].clone(), s.stopped.clone())).unwrap_or_default();
            let title = if a.name().is_empty() { tr(if kind == CPU { "CPU fan" } else { "GPU fan" }) } else { a.name().to_owned() };
            let shown = card::Shown {
                title: &title,
                kind,
                reading: &reading,
                level: level(&reading, limits()),
                stopped: if kind == CPU && shared::flag("Stall", true) { &stopped } else { &[] },
                minutes: shared::number("Minutes", 5).clamp(1, 15),
            };
            let c = card::card(&shown, &look, Instant::now());
            let done = draw::hand(ctx, take, &c.px, (c.w, c.h), 0, 0, &[], false);
            draw::give_back(c.px);
            done
        }
        3 if a.h > 0 && a.h <= 256 => {
            let px: Vec<u32> = card::icon(a.h, kind).a.iter().map(|&a| a as u32 * 0x0101_0101).collect();
            draw::hand(ctx, take, &px, (a.h, a.h), 0, 0, &[], false)
        }
        _ => 0,
    }
}

const MANIFEST: &str = r#"{"name":"Fan speed","description":"CPU and GPU fan speed, with a chart on hover","icon":"EC4A","offers":{"settings":true,"shortcuts":false,"scroll":false,"show":true,"position":true,"lock":true,"hover":true,"click":false,"network":false},"settings":[{"kind":"toggle","key":"Numbers","glyph":"E8D2","name":"Show the numbers","default":1},
  {"kind":"cycle","key":"Seconds","glyph":"E823","name":"Refresh every","values":[1,2,5],"suffix":" s","default":2},
  {"kind":"cycle","key":"MaxRpm","glyph":"EC4A","name":"Ring full at","values":[1500,2000,2500,3000,4000,5000],"suffix":" rpm","default":3000},
  {"kind":"toggle","key":"Colours","glyph":"E790","name":"Colour warnings","default":1},
  {"kind":"cycle","key":"Yellow","glyph":"E7BA","name":"Yellow from","values":[50,60,70,75,80],"suffix":"%","default":75},
  {"kind":"cycle","key":"Red","glyph":"E783","name":"Red from","values":[85,90,95,100],"suffix":"%","default":90},
  {"kind":"choose","key":"CpuFan","glyph":"EEA1","name":"CPU fan sensor","auto":"Automatic","default":""},
  {"kind":"cycle","key":"Minutes","glyph":"E9D2","name":"Chart length","values":[1,5,15],"suffix":" min","default":5},
  {"kind":"toggle","key":"Stall","glyph":"E7BA","name":"Alert when a CPU or case fan stops","default":1}],"widgets":[{"key":"cpu","name":"CPU fan","glyph":"EEA1","card":"fan"},
  {"key":"gpu","name":"GPU fan","glyph":"E7F4","card":"fan"}],"note":"Needs Libre Hardware Monitor run as administrator: Options, Remote Web Server, Run."}"#;

/// What BatteryHub lists of this add-on (see src/addons/widget.rs).
///
/// # Safety
/// `buf` has room for `cap` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bh_addon_manifest(buf: *mut u8, cap: usize) -> usize {
    let n = MANIFEST.len().min(cap);
    unsafe { std::ptr::copy_nonoverlapping(MANIFEST.as_ptr(), buf, n) };
    n
}

#[cfg(test)]
mod tests {
    use super::*;
    use sensors::Fan;

    fn fan(id: &str, name: &str, value: u32) -> Fan {
        Fan { id: id.into(), name: name.into(), value }
    }

    #[test]
    fn the_sensor_tree_is_read() {
        let tree = sensors::parse(r#"{"Text":"PC","Children":[{"Text":"Fan #1","SensorId":"/lpc/fan/0","Value":"1 234,4 RPM","Children":[]},{"Value":"55 °C","Min":1.5,"x":null}]}"#).unwrap();
        let mut fans = Vec::new();
        sensors::walk(&tree, &mut fans);
        assert_eq!(fans, [fan("/lpc/fan/0", "Fan #1", 1234)]);
        assert!(sensors::parse("{\"a\":").is_none() && sensors::parse(&"[".repeat(100_000)).is_none());
    }

    #[test]
    fn a_stopped_fan_is_noticed_and_an_empty_socket_is_not() {
        let mut c = Choice::default();
        let turns = [fan("a", "Fan #1", 900), fan("b", "Fan #2", 0), fan("g", "GPU Fan", 0)];
        let (cpu, gpu, others) = c.choose(&turns, "");
        assert_eq!((cpu.unwrap().id.as_str(), gpu.unwrap().id.as_str(), others.len()), ("a", "g", 2));
        c.watch(&others, cpu);
        let stands = [fan("a", "Fan #1", 0), fan("b", "Fan #2", 0)];
        for n in 1..=3 {
            let (cpu, _, others) = c.choose(&stands, "");
            assert_eq!(cpu.unwrap().id, "a");
            c.watch(&others, cpu);
            assert_eq!(c.stopped.is_empty(), n < 3);
        }
        assert_eq!(c.stopped, ["CPU"]);
    }

    #[test]
    fn a_reading_is_said_in_batteryhubs_protocol() {
        let now = Instant::now();
        let mut r: [Reading; 2] = Default::default();
        r[CPU].take(Some((2400, false, "a".into())), now);
        let l = Limits { full: 3000, yellow: 75, red: 90, colours: true };
        assert_eq!((percent(&r[CPU], l), level(&r[CPU], l)), (80, 1));
        assert!(line(&r, l, true, None).starts_with(r#"{"readings":[{"widget":"cpu","label":"","text":"2400 rpm","fill":80,"hot":false"#));
        assert!(line(&r, l, false, Some(true)).contains(r#""label":"!","text":" ","fill":80,"hot":true"#));
        assert!(sensors::parse(&line(&r, l, true, None)).is_some());
        assert!(sensors::parse(MANIFEST).is_some());
    }
}
