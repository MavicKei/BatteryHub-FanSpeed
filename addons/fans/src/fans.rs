//! Which fan is whose, which one stands still, and what was measured of late.
use crate::sensors::Fan;
use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

/// The longest chart.
pub const KEEP: Duration = Duration::from_secs(15 * 60);
/// So many zeros one after another are a stop.
const STALL_AFTER: u32 = 3;

pub const CPU: usize = 0;
pub const GPU: usize = 1;

#[derive(Clone, Default)]
pub struct Reading {
    pub value: Option<u32>,
    /// A card without Libre Hardware Monitor tells percent only.
    pub percent: bool,
    pub sensor: String,
    pub history: VecDeque<(Instant, u32)>,
}

impl Reading {
    pub fn take(&mut self, found: Option<(u32, bool, String)>, now: Instant) {
        let Some((value, percent, sensor)) = found else {
            self.value = None;
            return self.trim(now);
        };
        // Another fan was chosen: the old line is not its own.
        if !self.sensor.is_empty() && (sensor != self.sensor || percent != self.percent) {
            self.history.clear();
        }
        (self.value, self.percent, self.sensor) = (Some(value), percent, sensor);
        self.history.push_back((now, value));
        self.trim(now);
    }

    fn trim(&mut self, now: Instant) {
        while self.history.front().is_some_and(|p| now.duration_since(p.0) > KEEP) {
            self.history.pop_front();
        }
    }
}

#[derive(Default)]
pub struct Choice {
    /// The CPU fan picked by itself: it stays, also when it stops.
    picked: String,
    /// A fan that has turned: how many times in a row it stood.
    zeros: HashMap<String, u32>,
    /// The CPU and case fans that stopped, by name ("CPU" for the CPU's).
    pub stopped: Vec<String>,
}

fn of_gpu(f: &Fan) -> bool {
    f.id.to_ascii_lowercase().contains("gpu") || f.name.to_ascii_lowercase().contains("gpu")
}

impl Choice {
    /// The CPU's fan, the card's fan, and all that are not the card's. `wanted`: the user's sensor.
    pub fn choose<'a>(&mut self, fans: &'a [Fan], wanted: &str) -> (Option<&'a Fan>, Option<&'a Fan>, Vec<&'a Fan>) {
        let others: Vec<&Fan> = fans.iter().filter(|f| !of_gpu(f)).collect();
        let by_id = |id: &str| others.iter().copied().find(|f| !id.is_empty() && f.id == id);
        let cpu = by_id(wanted).or_else(|| by_id(&self.picked)).or_else(|| {
            let sure = others.iter().find(|f| f.name.to_ascii_lowercase().contains("cpu")).or_else(|| others.iter().find(|f| f.value > 0));
            if let Some(f) = sure {
                self.picked = f.id.clone();
            }
            sure.or(others.first()).copied()
        });
        let gpu = fans.iter().filter(|f| of_gpu(f)).max_by_key(|f| f.value);
        (cpu, gpu, others)
    }

    pub fn watch(&mut self, others: &[&Fan], cpu: Option<&Fan>) {
        self.stopped.clear();
        for f in others {
            if f.value > 0 {
                self.zeros.insert(f.id.clone(), 0);
            } else if let Some(n) = self.zeros.get_mut(&f.id) {
                // Zero from the very start: most likely an empty socket, never counted.
                *n = n.saturating_add(1);
                if *n >= STALL_AFTER {
                    self.stopped.push(if cpu.is_some_and(|c| c.id == f.id) { "CPU".into() } else { f.name.clone() });
                }
            }
        }
    }
}
