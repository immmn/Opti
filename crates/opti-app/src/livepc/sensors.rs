//! The devices of this PC and their readings, taken by the measuring thread of Home.

use super::{Device, Kind, Load};
use opti_core::system::format::short_cpu;
use opti_core::system::history::History;
use opti_core::system::Drive;
use opti_win::gputemp::Card;
use opti_win::hardware::{self, Bus, DiskMeter};
use opti_win::info;
use opti_win::metrics::{GpuLoad, Memory};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// A device that says nothing for so long has no reading to show.
const PATIENCE: Duration = Duration::from_secs(10);

/// A device as measured last.
#[derive(Debug, Clone)]
pub struct Part {
    pub device: Device,
    /// Load or charge, %; a disk — bytes per second.
    pub history: History,
    pub temperature: Option<f32>,
    /// Turns per minute; `None` — not reported.
    pub fan: Option<u32>,
    /// Free and total bytes of a disk's volumes.
    pub space: (u64, u64),
    /// Runs from the mains (a battery); `None` — not known.
    pub plugged: Option<bool>,
    /// When the last reading was taken.
    pub at: Option<Instant>,
}

impl Part {
    fn new(device: Device, points: usize) -> Part {
        let history = History::new(points);
        Part { device, history, temperature: None, fan: None, space: (0, 0), plugged: None, at: None }
    }

    pub fn load(&self) -> Load {
        let now = self.history.last().unwrap_or(0.0) as f32;
        let level = (now / 100.0).clamp(0.0, 1.0);
        let by_level = 0.22 + level * 0.78;
        match &self.device.kind {
            Kind::Disk { bus, .. } => {
                let busy = now / 1e6;
                // What looks like full work for such a disk, MB/s.
                let full = if *bus == Bus::Hdd { 180.0 } else { 400.0 };
                Load { level: (busy / full).min(1.0), fan: 0.0, busy }
            }
            Kind::Gpu { .. } => {
                // A card that does not report the speed turns its fans by its load.
                let fan = self.fan.map_or(by_level, |rpm| rpm as f32 / 3000.0);
                Load { level, fan: fan.min(1.0), busy: 0.0 }
            }
            // Windows does not tell the speed of the processor's fan.
            Kind::Cpu { .. } => Load { level, fan: by_level, busy: 0.0 },
            Kind::Ram { .. } | Kind::Battery => Load { level, fan: 0.0, busy: 0.0 },
        }
    }
}

/// What the thread of Home has measured anyway.
pub struct Measured<'a> {
    pub cpu: Option<f64>,
    pub memory: Option<Memory>,
    pub drives: &'a [Drive],
    pub gpu: Option<&'a GpuLoad>,
    pub cards: &'a [Card],
}

pub struct Sensors {
    points: usize,
    /// The list was made for these drive letters and cards.
    letters: Vec<char>,
    cards: Vec<u64>,
    meters: HashMap<String, DiskMeter>,
    parts: Vec<Part>,
    /// A made-up PC (`OPTI_SCREENSHOT_PC`, snapshots only).
    sample: bool,
}

impl Sensors {
    /// `points` — how many readings to keep of each device.
    pub fn new(points: usize) -> Sensors {
        let kit = std::env::var("OPTI_SCREENSHOT_PC").ok().and_then(|kit| super::sample(&kit));
        let sample = kit.is_some();
        let parts = kit.map(|(devices, _)| made_up(devices, points)).unwrap_or_default();
        Sensors { points, letters: Vec::new(), cards: Vec::new(), meters: HashMap::new(), parts, sample }
    }

    /// Takes a reading of every device; the list is made anew when a drive or a card comes or goes.
    pub fn sample(&mut self, m: &Measured) -> &[Part] {
        if self.sample {
            return &self.parts;
        }
        let letters: Vec<char> = m.drives.iter().map(|d| d.letter).collect();
        let cards: Vec<u64> = m.cards.iter().map(|c| c.luid).collect();
        let battery = hardware::battery();
        let had_battery = self.parts.iter().any(|p| p.device.kind == Kind::Battery);
        // A disk changed for another one keeps the letter, but its meter falls silent.
        let lost = self.meters.values().any(DiskMeter::lost);
        let same = self.letters == letters && self.cards == cards && had_battery == battery.is_some();
        if self.parts.is_empty() || !same || lost {
            (self.letters, self.cards) = (letters, cards);
            self.find(m);
        }
        let single = m.cards.len() == 1;
        for part in &mut self.parts {
            let value = match &part.device.kind {
                Kind::Cpu { .. } => m.cpu,
                Kind::Ram { .. } => m.memory.map(|v| v.used_pct),
                Kind::Gpu { .. } => {
                    let Some(card) = m.cards.iter().find(|c| gpu_id(c) == part.device.id) else { continue };
                    part.temperature = card.temperature;
                    part.fan = card.fan;
                    m.gpu.map(|g| {
                        let own = g.cards.iter().find(|(id, _)| *id == card.luid).map(|(_, v)| *v);
                        own.unwrap_or(if single && g.cards.is_empty() { g.total } else { 0.0 })
                    })
                }
                Kind::Disk { letters, .. } => {
                    let own = m.drives.iter().filter(|d| letters.contains(&d.letter));
                    part.space = own.fold((0, 0), |(free, total), d| (free + d.free, total + d.total));
                    self.meters.get_mut(&part.device.id).and_then(DiskMeter::sample)
                }
                Kind::Battery => battery.and_then(|b| {
                    part.plugged = b.plugged;
                    b.charge.map(f64::from)
                }),
            };
            if let Some(v) = value {
                part.history.push(v);
                part.at = Some(Instant::now());
            } else if part.at.is_some_and(|at| at.elapsed() > PATIENCE) {
                (part.history, part.at) = (History::new(self.points), None);
            }
        }
        &self.parts
    }

    fn find(&mut self, m: &Measured) {
        let device = |id: String, kind| Device { id, kind };
        let mut found =
            vec![device("cpu".into(), Kind::Cpu { name: short_cpu(&info::cpu_name()), threads: info::threads() })];
        if let Some(memory) = m.memory {
            found.push(device("ram".into(), Kind::Ram { total: memory.total, modules: hardware::memory_modules() }));
        }
        for card in m.cards {
            let kind = Kind::Gpu { name: card.name.clone(), integrated: card.integrated };
            found.push(device(gpu_id(card), kind));
        }
        let mut meters = HashMap::new();
        for disk in hardware::disks(&self.letters) {
            let id = format!("disk{}", disk.number);
            let system = m.drives.iter().any(|d| d.system && disk.letters.contains(&d.letter));
            meters.extend(DiskMeter::open(disk.number).map(|meter| (id.clone(), meter)));
            found.push(device(id, Kind::Disk { bus: disk.bus, model: disk.model, letters: disk.letters, system }));
        }
        if hardware::battery().is_some() {
            found.push(device("battery".into(), Kind::Battery));
        }
        self.meters = meters;
        // A device that was there keeps its history.
        let mut old = std::mem::take(&mut self.parts);
        let points = self.points;
        self.parts = found
            .into_iter()
            .map(|device| match old.iter().position(|p| p.device == device) {
                Some(i) => old.swap_remove(i),
                None => Part::new(device, points),
            })
            .collect();
    }
}

fn gpu_id(card: &Card) -> String {
    format!("gpu{:x}", card.luid)
}

/// The same readings every time, so that two snapshots can be compared.
fn made_up(devices: Vec<Device>, points: usize) -> Vec<Part> {
    let part = |(n, device): (usize, Device)| {
        let mut p = Part::new(device, points);
        let middle = match &p.device.kind {
            Kind::Cpu { .. } => 32.0,
            Kind::Ram { .. } => 38.0,
            Kind::Gpu { .. } => 64.0 / (n as f64 - 1.0),
            Kind::Disk { .. } => 24e6 / n as f64,
            Kind::Battery => 74.0,
        };
        for i in 0..points {
            let wave = (i as f64 * 0.7).sin() * (i as f64 * 0.23 + n as f64).cos();
            let still = matches!(p.device.kind, Kind::Battery | Kind::Ram { .. });
            p.history.push(middle * if still { 1.0 } else { 1.0 + 0.5 * wave });
        }
        if let Kind::Gpu { integrated: false, .. } = p.device.kind {
            (p.temperature, p.fan) = (Some(56.0), Some(1780));
        }
        if let Kind::Disk { .. } = p.device.kind {
            p.space = ((330 + 250 * (n as u64 - 3)) << 30, 953 << 30);
        }
        p.plugged = Some(true);
        p
    };
    devices.into_iter().enumerate().map(part).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(luid: u64) -> Card {
        Card { luid, name: "RTX".into(), integrated: false, temperature: Some(41.0), fan: Some(1200) }
    }

    #[test]
    fn this_pc_is_found_and_keeps_its_history() {
        let drives = opti_win::metrics::fixed_drives();
        let memory = opti_win::metrics::memory();
        let cards = [card(1), card(2)];
        let load = GpuLoad { total: 70.0, cards: vec![(2, 70.0)] };
        let m = Measured { cpu: Some(20.0), memory, drives: &drives, gpu: Some(&load), cards: &cards };
        let mut s = Sensors::new(10);
        s.sample(&m);
        let parts = s.sample(&m);
        let kinds = |f: fn(&Kind) -> bool| parts.iter().filter(|p| f(&p.device.kind)).count();
        assert_eq!((kinds(|k| matches!(k, Kind::Cpu { .. })), kinds(|k| matches!(k, Kind::Ram { .. }))), (1, 1));
        assert_eq!(parts.iter().filter(|p| matches!(p.device.kind, Kind::Disk { system: true, .. })).count(), 1);
        assert_eq!(parts[0].history.len(), 2);
        let gpu = |id: &str| parts.iter().find(|p| p.device.id == id).map(|p| p.load());
        assert_eq!(gpu("gpu1"), Some(Load { level: 0.0, fan: 0.4, busy: 0.0 }));
        assert_eq!(gpu("gpu2"), Some(Load { level: 0.7, fan: 0.4, busy: 0.0 }));
        // The second card is gone: the others are the same devices.
        let one = Measured { cards: &cards[..1], ..m };
        let parts = s.sample(&one);
        assert_eq!(parts[0].history.len(), 3);
        assert!(parts.iter().all(|p| p.device.id != "gpu2"));
    }

    #[test]
    fn a_silent_device_loses_its_old_reading() {
        let cards = [card(1)];
        // The load of another card, gone by now, is not given to this one.
        let load = GpuLoad { total: 95.0, cards: vec![(7, 95.0)] };
        let m = Measured { cpu: Some(20.0), memory: None, drives: &[], gpu: Some(&load), cards: &cards };
        let mut s = Sensors::new(10);
        let gpu = |parts: &[Part]| parts.iter().find(|p| p.device.id == "gpu1").expect("the card").history.last();
        assert_eq!(gpu(s.sample(&m)), Some(0.0));
        let silent = Measured { gpu: None, ..m };
        assert_eq!(gpu(s.sample(&silent)), Some(0.0), "one missed reading");
        for p in &mut s.parts {
            p.at = Instant::now().checked_sub(PATIENCE * 2);
        }
        assert_eq!(gpu(s.sample(&silent)), None);
    }

    #[test]
    fn fans_stand_still_only_when_the_card_says_so() {
        let kind = Kind::Gpu { name: String::new(), integrated: false };
        let mut p = Part::new(Device { id: "g".into(), kind }, 4);
        p.history.push(50.0);
        assert!(p.load().fan > 0.5, "nothing reported: by the load");
        p.fan = Some(0);
        assert_eq!(p.load().fan, 0.0, "a cold card");
        p.fan = Some(1500);
        assert_eq!(p.load().fan, 0.5);
    }
}
