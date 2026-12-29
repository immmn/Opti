//! The model of this PC: which parts stand where, how they rise and turn, and the picture of it all.
//!
//! What does not move is drawn once into `rest`; while nothing rises, a frame draws only the
//! rectangles with fans, pulses and lights (`overlays`).

use super::layers::{frame, iso, lanes, Layers, Sprite};
use super::signals::{Rates, Signals};
use super::view::{cover, cross, inside, is_empty, size, union, Area, View, FULL};
use super::{Device, Kind, Load};
use opti_win::hardware::Bus;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

/// A part just put in starts this high above its place, scene units.
const DROP: f32 = 7.0;
const RIM_COLOR: [f32; 3] = [10.0, 127.0, 209.0];

/// One part of the model.
pub struct Item {
    layer: &'static str,
    device: usize,
    /// The graphics card that shares this cooler (a notebook).
    gpu: Option<usize>,
    /// Other devices found in this part.
    also: Vec<usize>,
    dx: f32,
    dy: f32,
    /// Resting height, and how far it rises when chosen.
    z0: f32,
    up: f32,
    /// The second graphics card lies beside the board on a riser cable.
    second: bool,
    /// The cable from the board, if it has one. It stays down when the part rises.
    cable: Option<&'static str>,
    z: f32,
    speed: f32,
    shown: f32,
    /// Fan: angle in frames, speed 0–1.
    turn: f32,
    spin: f32,
    light: f32,
}

impl Item {
    fn new(device: usize, layer: &'static str, dx: f32, dy: f32, up: f32) -> Item {
        Item {
            layer,
            device,
            gpu: None,
            also: Vec::new(),
            dx,
            dy,
            z0: 0.0,
            up,
            second: false,
            cable: None,
            z: DROP,
            speed: 0.0,
            shown: 0.0,
            turn: 0.0,
            spin: 0.0,
            light: 0.0,
        }
    }

    /// Whether the model has this part for the device.
    pub fn stands_for(&self, device: usize) -> bool {
        self.device == device || self.also.contains(&device)
    }

    fn holds(&self, device: usize, devices: &[Device]) -> bool {
        let inside_cpu = self.layer == "cpu" && matches!(devices[device].kind, Kind::Gpu { integrated: true, .. });
        self.stands_for(device) || inside_cpu
    }

    /// Where the fans turn: layer prefix and shifts along x.
    fn fans(&self) -> (&'static str, &'static [f32]) {
        match self.layer {
            "cpu" => ("fan_cpu", &[0.0]),
            "gpu" => ("fan_gpu", &[-4.55, 0.0, 4.55]),
            "lcool" => ("fan_lap", &[0.0, 15.6]),
            _ => ("", &[]),
        }
    }

    /// Lit level strips: lit layer, whether the level is the graphics card's, the box of the strip in the
    /// scene, whether it fills along x (else along y, from the viewer).
    fn bars(&self) -> &'static [(&'static str, bool, [f32; 6], bool)] {
        match self.layer {
            "ram" => &[("ram_on", false, [12.44, 2.1, 2.84, 12.78, 8.1, 3.18], false)],
            "gpu" => &[("gpu_on", false, [6.4, 15.83, 2.07, 9.8, 15.93, 2.49], true)],
            "lram" => &[("lram_on", false, [4.8, 8.7, 0.51, 11.2, 8.94, 0.63], true)],
            "lbat" => &[("lbat_on", false, [1.8, 13.68, 0.53, 20.2, 13.94, 0.63], true)],
            "lcool" => &[
                ("lcool_on", false, [7.5, 4.55, 0.5, 10.3, 4.81, 0.63], true),
                ("lcool_on", true, [11.7, 4.55, 0.5, 14.5, 4.81, 0.63], true),
            ],
            _ => &[],
        }
    }

    /// The activity light of a disk, scene point.
    fn lamp(&self) -> Option<[f32; 3]> {
        match self.layer {
            "nvme" => Some([16.3, 15.2, 0.47]),
            "ssd" => Some([22.7, 8.2, 0.56]),
            "hdd" => Some([22.9, 10.25, 0.45]),
            "lnvme" => Some([19.63, 7.6, 0.57]),
            _ => None,
        }
    }
}

/// Where the devices stand. The model has room for two graphics cards, two NVMe and two other disks,
/// four memory modules; the rest have only their cards below.
pub fn place(devices: &[Device], laptop: bool) -> Vec<Item> {
    let mut items = Vec::new();
    if laptop {
        // The processor and the graphics card share one cooler, so they rise together.
        let gpus: Vec<usize> = positions(devices, |k| matches!(k, Kind::Gpu { .. }));
        for (i, d) in devices.iter().enumerate() {
            match &d.kind {
                Kind::Cpu { .. } => {
                    let own = gpus.iter().copied().find(|g| !integrated(&devices[*g]));
                    items.push(Item { gpu: own, also: gpus.clone(), ..Item::new(i, "lcool", 0.0, 0.0, 3.0) });
                }
                Kind::Ram { modules, .. } => {
                    for k in 0..modules.count.clamp(1, 2) {
                        let k = k as f32;
                        items.push(Item { z0: 0.4 * k, ..Item::new(i, "lram", 0.0, -0.5 * k, 2.4 + k * 0.5) });
                    }
                }
                Kind::Battery => items.push(Item::new(i, "lbat", 0.0, 0.0, 2.0)),
                _ => {}
            }
        }
        let nvme = positions(devices, |k| matches!(k, Kind::Disk { bus: Bus::Nvme, .. }));
        items.extend(nvme.first().map(|i| Item::new(*i, "lnvme", 0.0, 0.0, 2.4)));
        let order = |i: &Item| ["lcool", "lnvme", "lram", "lbat"].iter().position(|l| *l == i.layer);
        items.sort_by_key(order);
        return items;
    }
    let (mut gpus, mut nvme, mut side) = (0, 0, Vec::new());
    for (i, d) in devices.iter().enumerate() {
        match &d.kind {
            Kind::Cpu { .. } => items.push(Item::new(i, "cpu", 0.0, 0.0, 4.0)),
            Kind::Ram { modules, .. } => {
                let slots: &[f32] = match modules.count {
                    0 | 1 => &[1.0],
                    2 => &[1.0, 3.0],
                    3 => &[0.0, 1.0, 2.0],
                    _ => &[0.0, 1.0, 2.0, 3.0],
                };
                items.extend(slots.iter().map(|x| Item::new(i, "ram", *x, 0.0, 3.4)));
            }
            Kind::Gpu { integrated: false, .. } if gpus < 2 => {
                let second = gpus == 1;
                let (dy, up) = if second { (7.6, 3.0) } else { (0.0, 4.0) };
                items.push(Item { second, cable: second.then_some("riser"), ..Item::new(i, "gpu", 0.0, dy, up) });
                gpus += 1;
            }
            Kind::Disk { bus: Bus::Nvme, .. } if nvme < 2 => {
                items.push(Item::new(i, "nvme", 2.0 * nvme as f32, 0.0, 2.6));
                nvme += 1;
            }
            Kind::Disk { bus, .. } if side.len() < 2 => side.push((i, *bus)),
            _ => {}
        }
    }
    // The smaller one first: every cable below is made for this order.
    side.sort_by_key(|(_, bus)| *bus == Bus::Hdd);
    let below = if side.first().is_some_and(|(_, bus)| *bus == Bus::Hdd) { 9.6 } else { 7.8 };
    for (n, (i, bus)) in side.into_iter().enumerate() {
        let (layer, cable) = match (bus == Bus::Hdd, n) {
            (false, 0) => ("ssd", "cab_ssd"),
            (false, _) => ("ssd", "cab2_ssd"),
            (true, 0) => ("hdd", "cab_hdd"),
            (true, _) if below < 9.0 => ("hdd", "cab2_hdd"),
            (true, _) => ("hdd", "cab3_hdd"),
        };
        items.push(Item { cable: Some(cable), ..Item::new(i, layer, 0.0, below * n as f32, 2.6) });
    }
    // From the far parts to the near ones; the second graphics card is nearest of all.
    let order = |i: &Item| match i.layer {
        _ if i.second => 9,
        "cpu" => 0,
        "ram" => 1,
        "gpu" => 2,
        "nvme" => 3,
        _ => 4,
    };
    items.sort_by(|a, b| order(a).cmp(&order(b)).then(a.dx.total_cmp(&b.dx)).then(a.dy.total_cmp(&b.dy)));
    items
}

fn positions(devices: &[Device], fits: impl Fn(&Kind) -> bool) -> Vec<usize> {
    devices.iter().enumerate().filter(|(_, d)| fits(&d.kind)).map(|(i, _)| i).collect()
}

fn integrated(d: &Device) -> bool {
    matches!(d.kind, Kind::Gpu { integrated: true, .. })
}

/// Size and place of the scene in its picture.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Fit {
    pub size: [i32; 2],
    pub unit: f32,
    origin: [i32; 2],
    /// Left end of the model: beside the open details, and in the middle of the picture without them.
    beside: i32,
    alone: i32,
}

/// Fits the parts, each with the room to rise, into a picture; `most` — the largest unit, pixels.
/// `room` — how much of the width stays free of the details. The model has the same size with them and
/// without, so opening them only moves it.
pub fn fit(items: &[Item], laptop: bool, size: [i32; 2], room: i32, most: f32) -> Fit {
    let mut a = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    let mut take = |name: &str, dx: f32, dy: f32, z: f32| {
        let ([x, y, w, h], [ox, oy]) = (frame(name), iso(dx, dy, z));
        a = [a[0].min(x + ox), a[1].min(y + oy), a[2].max(x + w + ox), a[3].max(y + h + oy)];
    };
    for name in if laptop { ["lap", "lid"].as_slice() } else { &["board"] } {
        take(name, 0.0, 0.0, 0.0);
    }
    for i in items {
        take(i.layer, i.dx, i.dy, 0.0);
        take(i.layer, i.dx, i.dy, i.up + i.z0);
    }
    let ([full, h], w) = (size.map(|v| v as f32), room as f32);
    let unit = (w / (a[2] - a[0])).min(h / (a[3] - a[1])).min(most).max(1.0);
    let middle = |low: f32, high: f32, room: f32| ((room - (low + high) * unit) / 2.0).round() as i32;
    let (beside, alone) = (middle(a[0], a[2], w), middle(a[0], a[2], full));
    Fit { size, unit, origin: [alone, middle(a[1], a[3], h)], beside, alone }
}

/// The layers these parts are drawn with.
pub fn layer_names(items: &[Item], laptop: bool) -> Vec<String> {
    let ground = if laptop { ["sh_lap", "lid", "lap"].as_slice() } else { &["sh_board", "board"] };
    let mut names: Vec<String> = ground.iter().map(|n| (*n).into()).collect();
    for i in items {
        names.push(i.layer.into());
        names.extend(i.cable.map(String::from));
        if i.second {
            names.push("sh_gpu2".into());
        } else {
            names.extend(i.cable.map(|c| format!("sh_{c}")));
            names.extend([format!("sh_{}", i.layer), format!("sh_{}_up", i.layer)]);
        }
        names.extend(i.bars().iter().map(|b| b.0.into()));
        let (fan, _) = i.fans();
        if !fan.is_empty() {
            names.extend((0..8).flat_map(|f| [format!("{fan}_s{f}"), format!("{fan}_b{f}")]));
        }
        match i.layer {
            "cpu" => names.push("cpu_on".into()),
            "hdd" => names.extend((0..3).map(|a| format!("hdd_arm{a}"))),
            _ => {}
        }
    }
    names.sort();
    names.dedup();
    names
}

/// Something that moves on a part which itself stands still, and how much of it the nearer parts leave
/// in sight.
struct Moving {
    item: usize,
    what: What,
    area: Area,
    seen: Vec<u8>,
}

enum What {
    /// Shift of the fan's origin.
    Fan([i32; 2]),
    Lamp([f32; 2]),
    /// The head of a hard disk and the glint on its platter: the part's origin and the platter's centre.
    Platter([i32; 2], [f32; 2]),
}

impl Moving {
    fn seen(&self, x: i32, y: i32) -> u32 {
        let [x0, y0, x1, _] = self.area;
        let v = self.seen[((y - y0) * (x1 - x0) + x - x0) as usize];
        u32::from(v) + u32::from(v > 127)
    }
}

pub struct Rig {
    pub fit: Fit,
    devices: Vec<Device>,
    laptop: bool,
    items: Vec<Item>,
    pub layers: Arc<Layers>,
    signals: Signals,
    loads: Vec<Load>,
    /// The device whose part is raised, and the one under the cursor.
    chosen: Option<usize>,
    hot: Option<usize>,
    /// The window backdrop with the bare board on it, and the whole model without what moves.
    sky: Vec<[u8; 3]>,
    /// The details are open; how far the model has stepped aside for them, 0–1.
    open: bool,
    aside: f32,
    rest: Vec<[u8; 3]>,
    moving: Vec<Moving>,
    overlays: Vec<Area>,
    rims: RefCell<HashMap<&'static str, Sprite>>,
    time: f32,
    arm: usize,
    /// The parts have to be drawn again.
    stale: bool,
    motion: bool,
}

fn origin(fit: &Fit, i: &Item, dx: f32) -> [i32; 2] {
    let q = iso(i.dx + dx, i.dy, i.z + i.z0).map(|v| (v * fit.unit).round() as i32);
    [fit.origin[0] + q[0], fit.origin[1] + q[1]]
}

impl Rig {
    /// `sky` — the window backdrop under the picture. `before` — the model shown until now: its parts
    /// keep their place and their fans go on turning.
    pub fn new(
        devices: Vec<Device>,
        laptop: bool,
        fit: Fit,
        layers: Arc<Layers>,
        sky: Vec<[u8; 3]>,
        before: Option<&Rig>,
        motion: bool,
    ) -> Rig {
        let mut items = place(&devices, laptop);
        if let Some(old) = before.filter(|b| b.devices == devices && b.laptop == laptop) {
            for (new, old) in items.iter_mut().zip(&old.items) {
                (new.z, new.speed, new.shown) = (old.z, old.speed, old.shown);
                (new.turn, new.spin) = (old.turn, old.spin);
            }
        }
        let set = if laptop { &lanes().lap } else { &lanes().desk };
        Rig {
            signals: Signals::new(set, fit.origin, fit.unit),
            loads: vec![Load::default(); devices.len()],
            fit,
            devices,
            laptop,
            items,
            layers,
            chosen: None,
            hot: None,
            sky,
            open: false,
            aside: 0.0,
            rest: Vec::new(),
            moving: Vec::new(),
            overlays: Vec::new(),
            rims: RefCell::default(),
            time: 0.0,
            arm: 0,
            stale: true,
            motion,
        }
    }

    pub fn whole(&self) -> Area {
        [0, 0, self.fit.size[0], self.fit.size[1]]
    }

    pub fn set_loads(&mut self, loads: Vec<Load>) {
        if self.loads != loads && loads.len() == self.devices.len() {
            self.loads = loads;
            self.stale = true;
        }
    }

    pub fn set_motion(&mut self, on: bool) {
        self.motion = on;
    }

    /// The details are open: the model steps aside for them.
    pub fn make_room(&mut self, open: bool) {
        self.open = open;
        if self.rest.is_empty() {
            self.slide(f32::from(u8::from(open)));
        }
    }

    fn slide(&mut self, aside: f32) {
        let Fit { beside, alone, .. } = self.fit;
        self.aside = aside;
        let left = alone + ((beside - alone) as f32 * aside).round() as i32;
        if left != self.fit.origin[0] {
            self.signals.shift((left - self.fit.origin[0]) as f32);
            self.fit.origin[0] = left;
            self.stale = true;
        }
    }

    pub fn choose(&mut self, device: Option<usize>) {
        self.stale |= self.chosen != device;
        self.chosen = device;
    }

    /// Lights the part under the cursor (or the one whose card is).
    pub fn light(&mut self, device: Option<usize>) {
        self.stale |= self.hot != device;
        self.hot = device;
    }

    fn at(&self, x: f32, y: f32, z: f32) -> [f32; 2] {
        let q = iso(x, y, z);
        [self.fit.origin[0] as f32 + q[0] * self.fit.unit, self.fit.origin[1] as f32 + q[1] * self.fit.unit]
    }

    /// Where the origin of a part's layers is now.
    fn origin(&self, i: &Item, dx: f32) -> [i32; 2] {
        origin(&self.fit, i, dx)
    }

    fn sliding(&self) -> bool {
        self.aside != f32::from(u8::from(self.open))
    }

    /// A part is on its way up or down, or the whole model aside.
    pub fn rising(&self) -> bool {
        self.sliding() || self.items.iter().any(|i| i.shown < 1.0 || i.speed != 0.0)
    }

    fn load(&self, device: usize) -> Load {
        self.loads[device]
    }

    fn raised(&self, i: &Item) -> bool {
        self.chosen.is_some_and(|d| i.holds(d, &self.devices))
    }

    /// Moves the model on by `dt` seconds. `true` — the parts themselves have to be drawn again.
    pub fn step(&mut self, dt: f32) -> bool {
        self.time += dt;
        if self.sliding() {
            let goal = f32::from(u8::from(self.open));
            let next = self.aside + (goal - self.aside) * (1.0 - (-11.0 * dt).exp());
            self.slide(if self.motion && (goal - next).abs() > 0.004 { next } else { goal });
        }
        for n in 0..self.items.len() {
            let i = &self.items[n];
            let goal = if self.raised(i) { i.up } else { 0.0 };
            let load = self.load(i.device);
            // A notebook's fans follow the busier of the two chips they cool.
            let spin = i.gpu.map_or(load.fan, |g| load.fan.max(self.load(g).fan));
            let lamp = i.lamp().is_some();
            let (roll, wait) = (self.signals.random(), self.time < n as f32 * 0.07 + 0.05);
            let (time, motion) = (self.time, self.motion);
            let i = &mut self.items[n];
            if !motion {
                self.stale |= i.z != goal || i.shown < 1.0;
                (i.z, i.speed, i.shown, i.light) = (goal, 0.0, 1.0, 0.0);
                continue;
            }
            if !wait || i.shown > 0.0 || time > 2.0 {
                let still = i.shown >= 1.0 && (i.z - goal).abs() < 0.004 && i.speed.abs() < 0.05;
                if still {
                    self.stale |= i.z != goal;
                    (i.z, i.speed) = (goal, 0.0);
                } else {
                    // A spring; short steps keep it steady.
                    let h = dt.min(0.05) / 4.0;
                    for _ in 0..4 {
                        i.speed += ((goal - i.z) * 190.0 - i.speed * 19.0) * h;
                        i.z += i.speed * h;
                    }
                    i.shown = (i.shown + dt * 5.0).min(1.0);
                    self.stale = true;
                }
            }
            // Fans pick up and lose speed slowly.
            i.spin += (spin - i.spin) * (dt * 1.6).min(1.0);
            if i.spin >= 0.01 {
                // Never slower than one of its eight pictures per frame: it would look jerky.
                i.turn = (i.turn + (48.0 + i.spin * 72.0) * dt) % 8.0;
            }
            if lamp {
                i.light = (i.light - dt * 9.0).max(0.0);
                if roll < dt * (0.3 + load.busy * 0.35).min(16.0) {
                    i.light = 1.0;
                }
                if i.layer == "hdd" && load.busy > 1.0 && roll < dt * 6.0 {
                    self.arm = (self.arm + 1) % 3;
                }
            }
        }
        if self.motion {
            self.signals.step(dt, &self.rates());
        }
        self.stale
    }

    /// The more a device works, the more pulses run to it.
    fn rates(&self) -> Rates {
        let most = |fits: fn(&Kind) -> bool| {
            let busy = self.devices.iter().zip(&self.loads).filter(|(d, _)| fits(&d.kind)).map(|(_, l)| l.level);
            busy.fold(0.0, f32::max)
        };
        let cpu = most(|k| matches!(k, Kind::Cpu { .. }));
        let gpu = most(|k| matches!(k, Kind::Gpu { .. }));
        let nvme = most(|k| matches!(k, Kind::Disk { bus: Bus::Nvme, .. }));
        let side = most(|k| matches!(k, Kind::Disk { bus: Bus::Ssd | Bus::Hdd | Bus::Unknown, .. }));
        Rates {
            ram: 0.35 + cpu * 3.0,
            gpu: 0.25 + gpu * 3.0,
            nvme: 0.45 + nvme * 3.5,
            side: 0.35 + side * 3.5,
            power: 0.45 + (cpu + gpu) * 1.5,
            sys: 0.35 + (cpu + nvme) * 1.1,
        }
    }

    /// The whole picture. Draws the parts again if they changed and finds anew what moves on them.
    pub fn draw(&mut self) -> Vec<[u8; 3]> {
        if std::mem::take(&mut self.stale) {
            let mut rest = std::mem::take(&mut self.rest);
            rest.clone_from(&self.sky);
            self.draw_parts(&mut View { area: self.whole(), px: &mut rest });
            self.rest = rest;
            self.find_moving();
        }
        let mut px = self.rest.clone();
        self.draw_moving(&mut View { area: self.whole(), px: &mut px });
        px
    }

    /// The rectangles that change from frame to frame while no part moves.
    pub fn overlays(&self) -> &[Area] {
        &self.overlays
    }

    /// One of the `overlays` as it looks now.
    pub fn draw_overlay(&self, area: Area, px: &mut [[u8; 3]]) {
        let (width, line) = ((area[2] - area[0]) as usize, self.fit.size[0]);
        for (y, row) in (area[1]..area[3]).zip(px.chunks_exact_mut(width)) {
            let from = (y * line + area[0]) as usize;
            row.copy_from_slice(&self.rest[from..from + width]);
        }
        self.draw_moving(&mut View { area, px });
    }

    fn draw_parts(&self, view: &mut View) {
        let origin = self.fit.origin;
        let ground: &[(&str, f32)] = if self.laptop {
            &[("sh_lap", 0.75), ("lid", 1.0), ("lap", 1.0)]
        } else {
            &[("sh_board", 0.75), ("board", 1.0)]
        };
        for (name, alpha) in ground {
            view.over(self.layers.get(name), origin, *alpha);
        }
        // A shadow that reaches past the picture fades out before its edge.
        let ([w, h], soft) = (self.fit.size, self.fit.unit * 0.9);
        let shadow = |view: &mut View, name: &str, at: [i32; 2], alpha: f32| {
            if alpha > 0.0 {
                view.paint(self.layers.get(name), at, self.whole(), |x, y| {
                    let edge = x.min(y).min(w - 1 - x).min(h - 1 - y) as f32 + 0.5;
                    cover(alpha * (edge / soft).min(1.0))
                });
            }
        };
        for i in &self.items {
            let Some(cable) = i.cable else { continue };
            if !i.second {
                shadow(view, &format!("sh_{cable}"), origin, i.shown * 0.85);
            }
            view.over(self.layers.get(cable), origin, i.shown);
        }
        // All shadows first: they lie on the board, not on the parts.
        for i in &self.items {
            let (lift, alpha) = (i.z.max(0.0) / 4.0, i.shown * 0.85);
            if i.second {
                shadow(view, "sh_gpu2", origin, alpha * (1.0 - lift * 0.6));
                continue;
            }
            let q = iso(i.dx, i.dy, 0.0).map(|v| (v * self.fit.unit).round() as i32);
            let at = [origin[0] + q[0], origin[1] + q[1]];
            shadow(view, &format!("sh_{}", i.layer), at, alpha * (1.0 - lift).max(0.0));
            shadow(view, &format!("sh_{}_up", i.layer), at, alpha * lift.min(1.0));
        }
        for i in &self.items {
            let (at, body) = (self.origin(i, 0.0), self.layers.get(i.layer));
            let hot = self.hot.is_some_and(|d| i.holds(d, &self.devices));
            let rim = i.shown
                * if hot {
                    1.0
                } else if self.raised(i) {
                    0.55
                } else {
                    0.0
                };
            if rim > 0.0 {
                let mut rims = self.rims.borrow_mut();
                view.over(rims.entry(i.layer).or_insert_with(|| outline(body, self.fit.unit)), at, rim);
            }
            view.over(body, at, i.shown);
            if i.shown < 1.0 {
                continue;
            }
            let level = self.load(i.device).level;
            if i.layer == "cpu" {
                self.draw_ring(view, i, at, level);
            }
            for (lit, of_gpu, strip, along_x) in i.bars() {
                let level = if *of_gpu { i.gpu.map_or(0.0, |g| self.load(g).level) } else { level };
                self.draw_strip(view, i, at, self.layers.get(lit), *strip, *along_x, level);
            }
        }
    }

    /// The ring around the processor's fan, lit clockwise from the top up to `level`.
    fn draw_ring(&self, view: &mut View, i: &Item, at: [i32; 2], level: f32) {
        // Circles lie flat, so on screen they are 0.577 as high.
        const FLAT: f32 = 0.577_35;
        let ([cx, cy], r) = (self.at(7.0 + i.dx, 5.5 + i.dy, 4.35 + i.z), self.fit.unit * 3.4);
        let area = [(cx - r) as i32, (cy - r * FLAT) as i32, (cx + r) as i32 + 1, (cy + r * FLAT) as i32 + 1];
        view.paint(self.layers.get("cpu_on"), at, area, |x, y| {
            let (dx, dy) = (x as f32 + 0.5 - cx, (y as f32 + 0.5 - cy) / FLAT);
            let turn = dx.atan2(-dy) / std::f32::consts::TAU;
            let from_end = level - if turn < 0.0 { turn + 1.0 } else { turn };
            cover(from_end * std::f32::consts::TAU * dx.hypot(dy) + 0.5)
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_strip(
        &self,
        view: &mut View,
        i: &Item,
        at: [i32; 2],
        lit: &Sprite,
        strip: [f32; 6],
        along_x: bool,
        level: f32,
    ) {
        let [x0, mut y0, z0, mut x1, y1, z1] = strip;
        if along_x {
            x1 = x0 + (x1 - x0) * level;
        } else {
            y0 = y1 - (y1 - y0) * level;
        }
        // A little wider than the strip: its glow is cut only where the level ends.
        const E: f32 = 0.05;
        let corner = |x: f32, y: f32, z: f32| self.at(x + i.dx, y + i.dy, z + i.z + i.z0);
        let corners = [
            corner(x0 - E, y1 + E, z0 - E),
            corner(x0 - E, y1 + E, z1 + E),
            corner(x0 - E, y0 - E, z1 + E),
            corner(x1, y0 - E, z1 + E),
            corner(x1, y0 - E, z0 - E),
            corner(x1, y1 + E, z0 - E),
        ];
        let around = |[x, y]: [f32; 2]| [x as i32 - 1, y as i32 - 1, x as i32 + 2, y as i32 + 2];
        let area = corners.map(around).into_iter().reduce(union).unwrap_or_default();
        view.paint(lit, at, area, |x, y| cover(inside(&corners, x as f32 + 0.5, y as f32 + 0.5)));
    }

    /// After the parts are drawn: what turns and blinks on them, and what of it is in sight.
    fn find_moving(&mut self) {
        self.moving.clear();
        self.overlays.clear();
        let mut moving = Vec::new();
        for (n, i) in self.items.iter().enumerate().filter(|(_, i)| i.shown >= 1.0) {
            let (fan, shifts) = i.fans();
            for dx in shifts {
                let (at, s) = (self.origin(i, *dx), self.layers.get(&format!("{fan}_s0")));
                // The frames differ by a pixel in size.
                let area = [at[0] + s.x - 2, at[1] + s.y - 2, at[0] + s.x + s.w + 2, at[1] + s.y + s.h + 2];
                moving.push((n, What::Fan(at), area));
            }
            if i.layer == "hdd" {
                let (at, s) = (self.origin(i, 0.0), self.layers.get("hdd_arm0"));
                let area = [at[0] + s.x, at[1] + s.y, at[0] + s.x + s.w, at[1] + s.y + s.h];
                moving.push((n, What::Platter(at, self.at(25.3 + i.dx, 4.6 + i.dy, 0.95 + i.z)), area));
            }
            if let Some([x, y, z]) = i.lamp() {
                let ([x, y], r) = (self.at(x + i.dx, y + i.dy, z + i.z + i.z0), self.fit.unit * 0.5);
                let area = [(x - r) as i32, (y - r) as i32, (x + r) as i32 + 1, (y + r) as i32 + 1];
                moving.push((n, What::Lamp([x, y]), area));
            }
        }
        for (item, what, area) in moving {
            let area = cross(area, self.whole());
            if is_empty(area) {
                continue;
            }
            let mut seen = Vec::with_capacity(size(area) as usize);
            let nearer: Vec<_> =
                self.items[item + 1..].iter().map(|i| (self.origin(i, 0.0), self.layers.get(i.layer))).collect();
            for y in area[1]..area[3] {
                for x in area[0]..area[2] {
                    let left = nearer
                        .iter()
                        .fold(255u32, |left, (at, s)| left * (255 - u32::from(s.alpha(x - at[0], y - at[1]))) / 255);
                    seen.push(left as u8);
                }
            }
            self.moving.push(Moving { item, what, area, seen });
        }
        let Rig { items, layers, fit, signals, .. } = self;
        let mut parts: Vec<_> = items.iter().map(|i| (origin(fit, i, 0.0), layers.get(i.layer))).collect();
        parts.extend(items.iter().filter_map(|i| i.cable).map(|c| (fit.origin, layers.get(c))));
        signals.aim(|x, y| {
            let hides = |(at, s): &([i32; 2], &Sprite)| s.alpha(x - at[0], y - at[1]) > 90;
            parts.iter().any(hides)
        });
        let mut areas: Vec<Area> = self.moving.iter().map(|m| m.area).collect();
        areas.extend(self.signals.area().map(|a| cross(a, self.whole())).filter(|a| !is_empty(*a)));
        self.overlays = merge(areas);
    }

    fn draw_moving(&self, view: &mut View) {
        if self.motion {
            self.signals.draw(view);
        }
        for m in &self.moving {
            let i = &self.items[m.item];
            let within = cross(view.area, m.area);
            if is_empty(within) {
                continue;
            }
            match m.what {
                What::Fan(at) => {
                    let (frame, blur) = (i.turn as usize % 8, cover((i.spin - 0.3) / 0.35));
                    let (fan, _) = i.fans();
                    view.paint(self.layers.get(&format!("{fan}_s{frame}")), at, within, |x, y| m.seen(x, y));
                    if blur > 0 {
                        let soft = self.layers.get(&format!("{fan}_b{frame}"));
                        view.paint(soft, at, within, |x, y| (m.seen(x, y) * blur) >> 8);
                    }
                }
                What::Platter(at, center) => {
                    let arm = self.layers.get(&format!("hdd_arm{}", self.arm));
                    view.paint(arm, at, within, |x, y| m.seen(x, y));
                    if self.motion {
                        self.draw_glint(view, m, within, center);
                    }
                }
                What::Lamp([cx, cy]) if i.light > 0.02 => {
                    let r = self.fit.unit * 0.5;
                    let glow = |d: f32| if d < 0.18 { 1.0 } else { ((1.0 - d) / 0.82).max(0.0) };
                    let seen = |x: f32, y: f32| m.seen(x as i32, y as i32) as f32 / FULL as f32 * i.light;
                    let near = |x: f32, y: f32| (x - cx).hypot(y - cy) / r;
                    view.tint(within, [80.0, 238.0, 152.0], |x, y| glow(near(x, y)) * seen(x, y));
                    view.tint(within, [255.0; 3], |x, y| (1.0 - near(x, y) / 0.18).max(0.0) * seen(x, y));
                }
                What::Lamp(_) => {}
            }
        }
    }

    /// Two faint rays that turn over the platter of a hard disk.
    fn draw_glint(&self, view: &mut View, m: &Moving, within: Area, [cx, cy]: [f32; 2]) {
        use std::f32::consts::PI;
        let r = self.fit.unit * 2.7;
        view.tint(within, [255.0; 3], |x, y| {
            let (dx, dy) = (x - cx, (y - cy) / 0.577_35);
            let d = dx.hypot(dy) / r;
            if !(0.3..1.0).contains(&d) || (dy.atan2(dx) - self.time * 5.0).rem_euclid(PI) > 0.35 {
                return 0.0;
            }
            0.16 * m.seen(x as i32, y as i32) as f32 / FULL as f32
        });
    }

    /// The device at a point of the picture: the nearest part that is not transparent there.
    pub fn hit(&self, x: i32, y: i32) -> Option<usize> {
        let i = self.items.iter().rev().filter(|i| i.shown > 0.5).find(|i| {
            let at = self.origin(i, 0.0);
            self.layers.get(i.layer).alpha(x - at[0], y - at[1]) > 60
        })?;
        // The right half of a notebook's cooler is over the graphics card.
        let gpu = i.gpu.filter(|_| x as f32 > self.at(11.0, 3.6, i.z + 0.5)[0]);
        Some(gpu.unwrap_or(i.device))
    }
}

/// Joins rectangles while one around two is hardly bigger than both: up to three are left, as many as
/// the renderer keeps apart.
fn merge(mut areas: Vec<Area>) -> Vec<Area> {
    loop {
        let mut best: Option<(i32, usize, usize)> = None;
        for a in 0..areas.len() {
            for b in a + 1..areas.len() {
                let waste = size(union(areas[a], areas[b])) - size(areas[a]) - size(areas[b]);
                if best.is_none_or(|(w, ..)| waste < w) {
                    best = Some((waste, a, b));
                }
            }
        }
        match best {
            Some((waste, a, b)) if waste <= 0 || areas.len() > 3 => {
                let second = areas.swap_remove(b);
                areas[a] = union(areas[a], second);
            }
            _ => return areas,
        }
    }
}

/// A bright line with a soft glow around a part.
fn outline(body: &Sprite, unit: f32) -> Sprite {
    const EDGE: f32 = 10.0;
    let scale = unit / super::layers::K;
    let pad = (EDGE * scale).ceil() as i32;
    let (w, h) = (body.w + pad * 2, body.h + pad * 2);
    let mut alpha = vec![0f32; (w * h) as usize];
    for (radius, strength) in [(8.0, 0.08), (5.0, 0.14), (2.4, 1.0)] {
        for k in 0..20 {
            let (sin, cos) = (k as f32 * std::f32::consts::TAU / 20.0).sin_cos();
            let shift = |v: f32| pad + (v * radius * scale).round() as i32;
            let (dx, dy) = (shift(cos), shift(sin));
            for (y, row) in body.px.chunks_exact(body.w as usize).enumerate() {
                let start = ((y as i32 + dy) * w + dx) as usize;
                for (a, p) in alpha[start..start + body.w as usize].iter_mut().zip(row) {
                    *a += f32::from(p[3]) / 255.0 * strength * (1.0 - *a);
                }
            }
        }
    }
    let [r, g, b] = RIM_COLOR;
    let px = alpha.iter().map(|a| [r * a, g * a, b * a, 255.0 * a].map(|v| v.round() as u8)).collect();
    Sprite { x: body.x - pad, y: body.y - pad, w, h, px }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::livepc::tests::pc;
    use std::sync::Mutex;

    fn rig(kit: &str, motion: bool) -> Rig {
        let (devices, laptop) = pc(kit);
        let items = place(&devices, laptop);
        let fit = fit(&items, laptop, [500, 300], 400, 26.0);
        // Unpacking takes seconds in a test build: once for each PC.
        static LOADED: Mutex<Vec<(String, Arc<Layers>)>> = Mutex::new(Vec::new());
        let mut loaded = LOADED.lock().expect("no test failed here");
        let known = loaded.iter().find(|(k, _)| k == kit).map(|(_, l)| l.clone());
        let layers = known.unwrap_or_else(|| {
            let new = Arc::new(Layers::load(layer_names(&items, laptop), fit.unit));
            loaded.push((kit.into(), new.clone()));
            new
        });
        drop(loaded);
        Rig::new(devices, laptop, fit, layers, vec![[200; 3]; 500 * 300], None, motion)
    }

    fn settle(r: &mut Rig) {
        for _ in 0..150 {
            r.step(0.033);
            r.draw();
        }
        assert!(!r.step(0.0), "stands still");
    }

    #[test]
    fn every_pc_fits_with_all_its_layers() {
        for kit in ["my", "gpus", "disks", "igpu", "note"] {
            let mut r = rig(kit, true);
            for name in layer_names(&r.items, r.laptop) {
                assert!(r.layers.get(&name).w > 0, "{kit}: {name}");
            }
            r.make_room(true);
            for d in 0..r.devices.len() {
                r.choose(Some(d));
                settle(&mut r);
                assert!((1..=3).contains(&r.overlays().len()), "{kit}: {:?}", r.overlays());
                // Raised parts stay in the picture.
                for i in &r.items {
                    let (at, s) = (r.origin(i, 0.0), r.layers.get(i.layer));
                    assert!(at[1] + s.y >= -1 && at[0] + s.x >= -1 && at[0] + s.x + s.w <= 401, "{kit} {}", i.layer);
                }
            }
        }
    }

    /// Between two full pictures only the overlays change.
    #[test]
    fn overlays_hold_everything_that_moves() {
        for kit in ["my", "disks", "note"] {
            let mut r = rig(kit, true);
            r.set_loads(vec![Load { level: 0.8, fan: 0.6, busy: 90.0 }; r.devices.len()]);
            r.choose(Some(0));
            settle(&mut r);
            let before = r.draw();
            (0..5).for_each(|_| assert!(!r.step(0.033)));
            let after = r.draw();
            let mut patched = before.clone();
            for area in r.overlays().to_vec() {
                let mut px = vec![[0; 3]; size(area) as usize];
                r.draw_overlay(area, &mut px);
                let width = (area[2] - area[0]) as usize;
                for (y, row) in (area[1]..area[3]).zip(px.chunks_exact(width)) {
                    let from = (y * 500 + area[0]) as usize;
                    patched[from..from + width].copy_from_slice(row);
                }
            }
            assert!(before != after, "{kit}: something moves");
            assert!(patched == after, "{kit}");
        }
    }

    #[test]
    fn a_click_finds_the_part_under_it() {
        let mut r = rig("my", true);
        settle(&mut r);
        for item in 0..r.items.len() {
            let (at, s) = (r.origin(&r.items[item], 0.0), r.layers.get(r.items[item].layer));
            let mut hits = vec![0; r.devices.len()];
            for y in 0..s.h {
                for x in 0..s.w {
                    if s.px[(y * s.w + x) as usize][3] > 200 {
                        r.hit(at[0] + s.x + x, at[1] + s.y + y).into_iter().for_each(|d| hits[d] += 1);
                    }
                }
            }
            let own = hits[r.items[item].device];
            assert!(own * 3 > hits.iter().sum::<i32>(), "{}: {hits:?}", r.items[item].layer);
        }
        assert_eq!(r.hit(1, 1), None);
        assert_eq!(r.hit(-5, 900), None);
    }

    #[test]
    fn without_motion_the_model_is_complete_and_still() {
        let mut r = rig("disks", false);
        r.choose(Some(1));
        assert!(r.step(0.0));
        let first = r.draw();
        assert!(!r.step(1.0));
        assert!(first == r.draw());
        assert!(r.items.iter().all(|i| i.shown == 1.0));
    }

    #[test]
    fn a_resized_model_keeps_its_parts_in_place() {
        let mut r = rig("my", true);
        r.choose(Some(0));
        settle(&mut r);
        let (devices, laptop) = pc("my");
        let mut new = Rig::new(devices, laptop, r.fit, r.layers.clone(), vec![[200; 3]; 500 * 300], Some(&r), true);
        new.choose(Some(0));
        new.step(0.033);
        assert!(new.items.iter().zip(&r.items).all(|(a, b)| (a.z - b.z).abs() < 0.01 && a.shown == 1.0));
    }

    #[test]
    fn the_model_steps_aside_for_the_details() {
        let mut r = rig("my", true);
        r.make_room(false);
        settle(&mut r);
        let alone = r.fit.origin[0];
        let free = r.overlays().to_vec();
        r.make_room(true);
        r.step(0.033);
        assert!(r.rising() && r.fit.origin[0] < alone, "on its way");
        settle(&mut r);
        let moved = r.fit.origin[0] - alone;
        assert_eq!(moved, r.fit.beside - r.fit.alone);
        assert!(moved < -30);
        // The pulses and the fans moved with it.
        assert_eq!(r.overlays().len(), free.len());
        assert!(r.overlays().iter().all(|a| a[2] <= 401));
    }

    #[test]
    fn rectangles_are_joined_down_to_three() {
        let apart = vec![[0, 0, 10, 10], [100, 0, 110, 10], [0, 100, 10, 110]];
        assert_eq!(merge(apart.clone()).len(), 3);
        assert_eq!(merge([apart, vec![[12, 0, 22, 10]]].concat()).len(), 3);
        assert_eq!(merge(vec![[0, 0, 10, 10], [2, 2, 5, 5]]), [[0, 0, 10, 10]]);
    }
}
