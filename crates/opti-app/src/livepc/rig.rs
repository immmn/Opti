//! The model of this PC: which parts stand where, how they rise and turn, and the picture of it all.
//!
//! A desktop part is taken out as in life: its screws turn out, rails and latches open, then it rises
//! (`Pose`). What does not move is drawn once into `rest`; a frame draws only the rectangles with fans,
//! pulses and lights and the one of the part on its way (`overlays`).

use super::dye::{parts_of, Dyes};
use super::hose;
use super::layers::{frame, iso, lanes, Layers, Sprite};
use super::lid::{self, Glow};
use super::screen::{self, Look};
use super::signals::{under_disks, Rates, Signals};
use super::view::{cover, cross, inside, is_empty, size, union, Area, View, FULL};
use super::water::{share, Water};
use super::{Device, Kind, Load};
use opti_win::hardware::Bus;
use std::collections::HashMap;
use std::sync::Arc;
use std::thread::{JoinHandle, ScopedJoinHandle};

/// How far the pump of the cooling rises, scene units.
pub const CPU_UP: f32 = 3.4;
/// Taking a part out, seconds.
const TAKE: f32 = 0.95;
/// The strip of light on the chipset, a box in the scene.
pub const STRIP: [f32; 6] = [12.05, 14.12, 0.59, 14.75, 14.36, 0.61];
/// This far on its way out a part has left its contacts, and this fast its light goes out, per second.
const UNPLUGGED: f32 = 0.34;
const OUT: f32 = 4.0;
/// The screws of each part, scene points.
const RAILS: [f32; 2] = [9.38, 4.42];
const RAIL_SCREWS: [f32; 2] = [3.4, 7.6];
const GPU_SCREWS: [[f32; 3]; 2] = [[-0.38, 11.5, 3.04], [-0.38, 15.1, 3.04]];
const NVME_SCREW: [f32; 3] = [16.825, 15.55, 0.38];
/// Pictures of a screw in a quarter turn, of an opening memory latch and of the latch of the card.
const TURNS: usize = 9;
const LATCHES: usize = 12;
const CATCHES: usize = 10;
/// A notebook: from one memory slot to the other, and the same for the disks.
const RAM_STEP: f32 = 2.3;
const NVME_STEP: f32 = 2.2;
const COOLER_SCREWS: [[f32; 2]; 12] = [
    [7.2, 1.72],
    [9.7, 1.72],
    [7.2, 4.42],
    [9.7, 4.42],
    [11.78, 1.72],
    [14.74, 1.66],
    [11.78, 4.75],
    [15.05, 4.75],
    [1.33, 5.57],
    [5.17, 5.57],
    [16.83, 5.57],
    [20.67, 5.57],
];
const BATTERY_SCREWS: [[f32; 2]; 4] = [[3.67, 11.32], [18.33, 11.32], [3.67, 13.78], [18.33, 13.78]];
/// Where the screw of a disk lies on the board, from its hole: on the free place of the disk. It has this many
/// pictures on its way there.
const LAID: [f32; 3] = [-0.83, 0.17, -0.073];
const TILTS: usize = 6;
/// The cooler of a notebook right of this belongs to the graphics card.
const GPU_SIDE: f32 = 10.3;
/// Time between two pictures of the eye on the pump.
const EYE_FRAME: f32 = 0.031;
/// The fans of the radiator, shifts along x.
const RAD_FANS: [f32; 3] = [-5.5, 0.0, 5.5];

/// The pictures of a screw: how their names begin, where it was rendered, half the width of its hole.
struct Screw {
    name: &'static str,
    at: [f32; 3],
    hole: f32,
}

const DESK_SCREW: Screw = Screw { name: "", at: [9.38, 3.4, 0.39], hole: 0.13 };
const LAP_SCREW: Screw = Screw { name: "l", at: [19.58, 7.425, 0.42], hole: 0.095 };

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
    /// How far it rises when chosen.
    pub up: f32,
    /// The second graphics card lies beside the board on a riser cable.
    second: bool,
    /// The cable from the board, if it has one. It stays down when the part rises.
    cable: Option<&'static str>,
    /// 0 — in its place, 1 — taken out; `speed` is its change per second.
    taken: f32,
    speed: f32,
    shown: f32,
    /// Fan: angle in frames, speed 0–1.
    turn: f32,
    spin: f32,
    light: f32,
    /// 1 — it works, 0 — it is unplugged: dark and still.
    power: f32,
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
            up,
            second: false,
            cable: None,
            taken: 1.0,
            speed: 0.0,
            shown: 0.0,
            turn: 0.0,
            spin: 0.0,
            light: 0.0,
            power: 1.0,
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

    /// Fans on the part itself: layer prefix and shifts along x.
    fn fans(&self) -> (&'static str, &'static [f32]) {
        match self.layer {
            "gpu" => ("fan_gpu", &[-4.62, 0.0, 4.62]),
            "lcool" => ("fan_lap", &[0.0, 15.5]),
            _ => ("", &[]),
        }
    }

    fn pose(&self) -> Pose {
        self.pose_at(self.taken)
    }

    fn pose_at(&self, t: f32) -> Pose {
        let up = self.up;
        let (screw, open) = (span(t, 0.0, 0.45), span(t, 0.36, 0.66));
        let late = up * span(t, 0.56, 1.0);
        match self.layer {
            "cpu" => Pose { body: [0.0, 0.0, late], screw, lift: 0.7 * screw, open, ..Pose::default() },
            "ram" => Pose { body: [0.0, 0.0, up * span(t, 0.3, 1.0)], open: span(t, 0.0, 0.4), ..Pose::default() },
            "gpu" => Pose { body: [0.0, 0.0, late], screw, lift: 0.75 * screw, open, ..Pose::default() },
            "nvme" => {
                let body = [0.0, 0.42 * span(t, 0.45, 0.72), up * span(t, 0.6, 1.0)];
                Pose { body, screw, lift: 0.62 * screw, open, ..Pose::default() }
            }
            "ssd" | "hdd" => {
                let body = [0.9 * span(t, 0.0, 0.5), 0.0, up * span(t, 0.4, 1.0)];
                Pose { body, ..Pose::default() }
            }
            "lcool" => {
                let screw = span(t, 0.0, 0.38);
                let body = [0.0, -0.5 * span(t, 0.5, 0.82), up * span(t, 0.32, 0.82)];
                Pose { body, screw, lift: 0.3 * screw, ..Pose::default() }
            }
            // The chip follows the cooler that lay on it.
            "lcpu" | "lgpu" => Pose { body: [0.0, 0.0, up * span(t, 0.68, 1.0)], ..Pose::default() },
            // The holders let go, the module leaves its slot and rises.
            "lram" => {
                let body = [0.0, 0.24 * span(t, 0.25, 0.5), up * span(t, 0.42, 1.0)];
                Pose { body, open: span(t, 0.0, 0.3), ..Pose::default() }
            }
            "lnvme" => {
                // The screw steps aside, lets the disk pass and lies down in its place.
                let (screw, aside, back) = (span(t, 0.0, 0.38), span(t, 0.36, 0.56), span(t, 0.72, 0.96));
                let body = [0.36 * span(t, 0.42, 0.68), 0.0, up * span(t, 0.58, 1.0)];
                let lift = 0.5 * screw + (LAID[2] - 0.5) * span(t, 0.8, 1.0);
                let away = [0.59 * aside + (LAID[0] - 0.59) * back, LAID[1] * back];
                Pose { body, screw, lift, away, tilt: span(t, 0.76, 0.98), ..Pose::default() }
            }
            "lbat" => {
                let screw = span(t, 0.0, 0.38);
                Pose { body: [0.0, 0.0, up * span(t, 0.38, 1.0)], screw, lift: 0.3 * screw, ..Pose::default() }
            }
            _ => Pose { body: [0.0, 0.0, up * span(t, 0.0, 1.0)], ..Pose::default() },
        }
    }

    /// Lit level strips: lit layer, whether the level is the graphics card's, the box of the strip in the
    /// scene, whether it fills along x (else along y, from the viewer).
    fn bars(&self) -> &'static [(&'static str, bool, [f32; 6], bool)] {
        match self.layer {
            "ram" => &[("ram_on", false, [12.54, 4.45, 2.64, 12.78, 8.7, 3.15], false)],
            "gpu" => &[("gpu_on", false, [5.0, 16.03, 2.0, 11.2, 16.09, 2.3], true)],
            "lram" => &[("lram_on", false, [6.18, 7.89, 0.54, 10.32, 8.06, 0.59], true)],
            "lbat" => &[("lbat_on", false, [4.35, 13.56, 0.565, 17.65, 13.69, 0.6], true)],
            "lcool" => &[
                ("lcool_on", false, [7.73, 1.78, 0.565, 9.17, 1.93, 0.615], true),
                ("lcool_on", true, [12.68, 1.78, 0.565, 14.12, 1.93, 0.615], true),
            ],
            _ => &[],
        }
    }

    /// Which of the fan's eight pictures is seen, and how blurred, in steps no eye tells apart.
    fn turned(&self) -> (usize, u32) {
        (self.turn as usize % 8, cover((self.spin - 0.3) / 0.35).next_multiple_of(16))
    }

    /// Whether it is still in its contacts, on its way out as on its way back.
    fn plugged(&self) -> bool {
        self.taken < UNPLUGGED
    }

    /// The activity light of a disk, scene point.
    fn lamp(&self) -> Option<[f32; 3]> {
        match self.layer {
            "nvme" => Some([16.3, 15.31, 0.45]),
            "ssd" => Some([22.7, 8.2, 0.56]),
            "hdd" => Some([22.9, 10.25, 0.45]),
            "lnvme" => Some([19.29, 6.94, 0.48]),
            _ => None,
        }
    }
}

/// How far a part has been taken out: its shift, how far its screws have turned out and risen, how far
/// the rails or latches around it are open.
#[derive(Default)]
struct Pose {
    body: [f32; 3],
    screw: f32,
    lift: f32,
    open: f32,
    /// How far the screw of a notebook's disk is from its hole, and how far it has lain down.
    away: [f32; 2],
    tilt: f32,
}

/// The share of the way from `a` to `b`, slow at both ends.
fn span(t: f32, a: f32, b: f32) -> f32 {
    let t = ((t - a) / (b - a)).clamp(0.0, 1.0);
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// Where the devices stand. The model has room for two graphics cards, two NVMe and two other disks,
/// four memory modules; the rest have only their cards below.
pub fn place(devices: &[Device], laptop: bool) -> Vec<Item> {
    let mut items = Vec::new();
    if laptop {
        // The processor and the graphics card share one cooler: it rises for both, and then the chip chosen.
        let gpus: Vec<usize> = positions(devices, |k| matches!(k, Kind::Gpu { .. }));
        let (inside, own): (Vec<_>, Vec<_>) = gpus.iter().copied().partition(|g| integrated(&devices[*g]));
        items.extend(own.first().map(|i| Item { also: own.clone(), ..Item::new(*i, "lgpu", 0.0, 0.0, 1.0) }));
        for (i, d) in devices.iter().enumerate() {
            match &d.kind {
                Kind::Cpu { .. } => {
                    let gpu = own.first().or(inside.first()).copied();
                    items.push(Item { gpu, also: gpus.clone(), ..Item::new(i, "lcool", 0.0, 0.0, 4.2) });
                    items.push(Item { also: inside.clone(), ..Item::new(i, "lcpu", 0.0, 0.0, 1.0) });
                }
                Kind::Ram { modules, .. } => {
                    let slots = 0..modules.count.clamp(1, 2);
                    items.extend(slots.map(|k| Item::new(i, "lram", 0.0, RAM_STEP * k as f32, 2.5)));
                }
                Kind::Battery => items.push(Item::new(i, "lbat", 0.0, 0.0, 1.9)),
                _ => {}
            }
        }
        let nvme = positions(devices, |k| matches!(k, Kind::Disk { bus: Bus::Nvme, .. }));
        let slots = (0..2).zip(nvme);
        items.extend(slots.map(|(k, i)| Item::new(i, "lnvme", 0.0, NVME_STEP * k as f32, 2.3)));
        let order = |i: &Item| ["lcpu", "lgpu", "lcool", "lnvme", "lram", "lbat"].iter().position(|l| *l == i.layer);
        items.sort_by_key(order);
        return items;
    }
    let (mut gpus, mut nvme, mut side) = (0, 0, Vec::new());
    for (i, d) in devices.iter().enumerate() {
        match &d.kind {
            Kind::Cpu { .. } => items.push(Item::new(i, "cpu", 0.0, 0.0, CPU_UP)),
            Kind::Ram { modules, .. } => {
                let slots: &[f32] = match modules.count {
                    0 | 1 => &[1.0],
                    2 => &[1.0, 3.0],
                    3 => &[0.0, 1.0, 2.0],
                    _ => &[0.0, 1.0, 2.0, 3.0],
                };
                items.extend(slots.iter().map(|x| Item::new(i, "ram", *x, 0.0, 3.0)));
            }
            Kind::Gpu { integrated: false, .. } if gpus < 2 => {
                let second = gpus == 1;
                let dy = if second { 7.6 } else { 0.0 };
                items.push(Item { second, cable: second.then_some("riser"), ..Item::new(i, "gpu", 0.0, dy, 3.2) });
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
        items.push(Item { cable: Some(cable), ..Item::new(i, layer, 0.0, below * n as f32, 2.4) });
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

impl Fit {
    /// The same picture `k` times larger.
    pub fn times(self, k: f32) -> Fit {
        let by = |v: i32| (v as f32 * k).round() as i32;
        let Fit { size, origin, beside, alone, .. } = self;
        let unit = self.unit * k;
        Fit { size: size.map(by), unit, origin: origin.map(by), beside: by(beside), alone: by(alone) }
    }

    /// The model alone in a picture as large as the window; `corner` — where its own picture is there.
    /// `aside` — it stands beside the open details.
    pub fn in_window(self, window: [i32; 2], corner: [i32; 2], aside: bool) -> Fit {
        let left = corner[0] + if aside { self.beside } else { self.alone };
        Fit { size: window, origin: [left, corner[1] + self.origin[1]], beside: left, alone: left, ..self }
    }

    /// The same, so many pixels lower.
    pub fn lower(self, by: i32) -> Fit {
        Fit { origin: [self.origin[0], self.origin[1] + by], ..self }
    }

    /// Where the scene's origin is in the picture.
    pub fn origin(&self) -> [i32; 2] {
        self.origin
    }
}

/// Fits the parts, each with the room to rise, into a picture; `most` — the largest unit, pixels.
/// `room` — how much of the width stays free of the details, and how much of the height is the model's
/// own. The model has the same size with the details and without, so opening them only moves it.
pub fn fit(items: &[Item], laptop: bool, size: [i32; 2], room: [i32; 2], most: f32) -> Fit {
    let mut a = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    let mut take = |name: &str, dx: f32, dy: f32, z: f32| {
        let ([x, y, w, h], [ox, oy]) = (frame(name), iso(dx, dy, z));
        a = [a[0].min(x + ox), a[1].min(y + oy), a[2].max(x + w + ox), a[3].max(y + h + oy)];
    };
    for name in if laptop { ["lap"].as_slice() } else { &["board", "rad", "tank", "gpu_post"] } {
        take(name, 0.0, 0.0, 0.0);
    }
    for i in items {
        take(i.layer, i.dx, i.dy, 0.0);
        let [x, y, z] = i.pose_at(1.0).body;
        take(i.layer, i.dx + x, i.dy + y, z);
    }
    let ([w, h], full) = (room.map(|v| v as f32), size[0] as f32);
    let unit = (w / (a[2] - a[0])).min(h / (a[3] - a[1])).min(most).max(1.0);
    let middle = |low: f32, high: f32, room: f32| ((room - (low + high) * unit) / 2.0).round() as i32;
    let (beside, alone) = (middle(a[0], a[2], w), middle(a[0], a[2], full));
    Fit { size, unit, origin: [alone, middle(a[1], a[3], h)], beside, alone }
}

/// The layers these parts are drawn with.
pub fn layer_names(items: &[Item], laptop: bool) -> Vec<String> {
    let ground = if laptop {
        ["sh_lap", "lap", "lap_over", "lram_over", "lnvme_over", "lclip0", "lclip1", "lshaft"].as_slice()
    } else {
        &["sh_board", "board", "rad", "tank", "tank_wet", "tank_top"]
    };
    let mut names: Vec<String> = ground.iter().map(|n| (*n).into()).collect();
    if laptop {
        names.extend((0..TURNS).map(|n| format!("lbolt{n}")));
        names.extend((0..TILTS).map(|n| format!("lscrew{n}")));
    } else {
        let few = ["tube0", "tube1", "rail0", "rail1", "shaft", "gpu_post"];
        names.extend(few.map(String::from));
        names.extend((0..TURNS).map(|n| format!("bolt{n}")));
        names.extend((0..LATCHES).flat_map(|n| [format!("latch0_0_{n}"), format!("latch0_1_{n}")]));
        names.extend((0..CATCHES).map(|n| format!("gpu_latch_{n}")));
        names.extend((0..8).flat_map(|n| [format!("fan_rad_s{n}"), format!("fan_rad_b{n}")]));
    }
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
        if i.layer == "hdd" {
            names.extend((0..3).map(|a| format!("hdd_arm{a}")));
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
    /// For a fan, its eight pictures as they look in the scene, once they have been shown.
    turns: [Option<Turn>; 8],
}

/// A picture of a fan at its place: how blurred it is and the pixels that differ from the still scene, in
/// pieces of rows (row, column, length).
struct Turn {
    blur: u32,
    power: u32,
    rows: Vec<(i32, i32, i32)>,
    px: Vec<[u8; 3]>,
}

impl Turn {
    fn lay(&self, view: &mut View) {
        let mut px = &self.px[..];
        for &(y, x, len) in &self.rows {
            let (row, rest) = px.split_at(len as usize);
            view.copy(y, x, row);
            px = rest;
        }
    }
}

enum What {
    /// The fan's pictures and the shift of their origin.
    Fan(&'static str, [i32; 2]),
    /// The screen of the pump: its corners.
    Eye([[f32; 2]; 3]),
    /// The screen of a notebook.
    Lid,
    /// The light on the chipset.
    Strip,
    Lamp([f32; 2]),
    /// The bubbles of a hose, and the reservoir with its surface.
    Hose(usize),
    Tank,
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

#[derive(Clone, Copy, PartialEq)]
enum Role {
    /// Under all the parts: they do not lie on it as on a picture, but stand there.
    Ground,
    /// The board, with the digits on it.
    Board,
    Radiator,
    /// The reservoir of the cooling.
    Tank,
    /// The part itself, with its levels, fans and lights.
    Body,
    /// Screws, latches.
    Small,
    /// One of the two, of clear plastic.
    Hose(usize),
}

/// One picture of the scene in its place.
struct Piece<'a> {
    sprite: &'a Sprite,
    /// The same with its light out, and how much of the light is on.
    off: &'a Sprite,
    power: f32,
    at: [i32; 2],
    alpha: f32,
    item: Option<usize>,
    role: Role,
    /// The stem of a screw goes into a hole here (its place and half its width): below it there is nothing
    /// to see.
    hole: Option<[f32; 3]>,
}

impl Piece<'_> {
    fn area(&self) -> Area {
        let (x, y) = (self.at[0] + self.sprite.x, self.at[1] + self.sprite.y);
        [x, y, x + self.sprite.w, y + self.sprite.h]
    }

    fn covers(&self, x: i32, y: i32) -> u8 {
        self.sprite.alpha(x - self.at[0], y - self.at[1])
    }
}

/// The hoses as they lie with the pump at some height.
#[derive(Default)]
struct Hoses {
    up: f32,
    power: f32,
    sprites: Vec<Sprite>,
    /// Their middle lines, pixels from the scene's origin.
    lines: Vec<Vec<[f32; 2]>>,
}

pub struct Rig {
    pub fit: Fit,
    devices: Vec<Device>,
    laptop: bool,
    items: Vec<Item>,
    pub layers: Arc<Layers>,
    /// Those that shine, with their light out (`dye::dark`); empty until a part is chosen for the first time.
    pub off: Arc<Layers>,
    /// The light follows what is set here, not whether a part is in its place.
    levels: Option<Levels>,
    /// The light on the chipset is a level strip on the page of optimizations.
    strip: Option<Strip>,
    /// Only the board, without the parts; how bright its traces are drawn.
    bare: Option<f32>,
    signals: Signals,
    loads: Vec<Load>,
    /// The device whose part is raised, and the one under the cursor.
    chosen: Option<usize>,
    hot: Option<usize>,
    /// The part whose colours are being chosen (`pclook::PARTS`).
    dyed: Option<usize>,
    /// The window backdrop with the bare board on it, and the whole model without what moves.
    sky: Vec<[u8; 3]>,
    /// The details are open; how far the model has stepped aside for them, 0–1.
    open: bool,
    aside: f32,
    rest: Vec<[u8; 3]>,
    moving: Vec<Moving>,
    overlays: Vec<Area>,
    /// Lines around the parts that have been under the cursor or raised.
    rims: HashMap<&'static str, Sprite>,
    /// The colour of the lines around parts.
    rim: [u8; 3],
    time: f32,
    arm: usize,
    hoses: Hoses,
    water: Water,
    /// The eye on the pump, its picture and when that was drawn.
    eye: String,
    look: Option<Look>,
    /// The next picture of the eye, on its way from another thread.
    looking: Option<JoinHandle<Look>>,
    looked: f32,
    /// The same for the screen of a notebook, and its light with the eye open, which is part of `rest`.
    glow: Option<Glow>,
    /// The picture before it, while one turns into the other, and since when.
    was: Option<Glow>,
    came: f32,
    glowing: Option<JoinHandle<Glow>>,
    still: Option<Arc<Glow>>,
    /// The whole picture was drawn in the middle of a blink.
    blinked: bool,
    /// The state of the PC, 0–100, and how good it is (`screen::digits`).
    score: Option<(u32, usize)>,
    /// The parts have to be drawn again.
    stale: bool,
    /// Where the parts have changed since the whole picture was drawn.
    moved: Option<Area>,
    motion: bool,
}

/// The strip of light on the chipset, lit: `now` of its length, on its way to `goal`.
struct Strip {
    lit: Arc<Sprite>,
    now: f32,
    goal: f32,
}

/// How much of the light of each part (`zone`) is on, and where that goes.
struct Levels {
    now: [f32; 5],
    goal: [f32; 5],
}

/// The parts keep their places and their fans go on turning.
fn go_on(items: &mut [Item], old: &[Item]) {
    for (new, old) in items.iter_mut().zip(old) {
        (new.taken, new.speed, new.shown) = (old.taken, old.speed, old.shown);
        (new.turn, new.spin, new.power) = (old.turn, old.spin, old.power);
    }
}

/// A shift in the scene as a shift of the origin of a layer.
fn origin(fit: &Fit, shift: [f32; 3]) -> [i32; 2] {
    let q = iso(shift[0], shift[1], shift[2]).map(|v| (v * fit.unit).round() as i32);
    [fit.origin[0] + q[0], fit.origin[1] + q[1]]
}

/// How far a part's own layers are from where they were rendered.
fn shift(i: &Item) -> [f32; 3] {
    let [x, y, z] = i.pose().body;
    [i.dx + x, i.dy + y, z]
}

/// The layers with their light on and off, and how the light is shared out.
#[derive(Clone, Copy)]
struct Set<'a> {
    layers: &'a Layers,
    off: &'a Layers,
    levels: Option<&'a [f32; 5]>,
}

impl Set<'_> {
    /// How much of the light of a layer is on. The board without the cooling loses the light of its fans.
    fn power(&self, layer: &str, item: Option<usize>, items: &[Item]) -> f32 {
        match self.levels {
            // A screw belongs to what it holds.
            Some(levels) => zone(layer).or(item.and_then(|n| zone(items[n].layer))).map_or(1.0, |z| levels[z]),
            None if layer == "board" => items.iter().find(|i| i.layer == "cpu").map_or(1.0, |i| i.power),
            None => item.map_or(1.0, |n| items[n].power),
        }
    }
}

/// The processor with its cooling, the graphics card, the memory, the disks, the board.
pub const ZONES: usize = 5;

/// The part a layer belongs to; shadows and screws belong to none.
pub fn zone(layer: &str) -> Option<usize> {
    let starts = |names: &[&str]| names.iter().any(|n| layer.starts_with(n));
    if starts(&["sh_", "bolt", "shaft", "lbolt", "lshaft", "lscrew"]) {
        None
    } else if starts(&["cpu", "lcpu", "lcool", "rad", "rail", "tube", "tank", "fan_rad", "fan_lap"]) {
        Some(0)
    } else if starts(&["gpu", "lgpu", "fan_gpu", "riser"]) {
        Some(1)
    } else if layer.ends_with("_over") {
        Some(4)
    } else if starts(&["ram", "lram", "latch", "lclip"]) {
        Some(2)
    } else if starts(&["nvme", "lnvme", "ssd", "hdd", "cab"]) {
        Some(3)
    } else {
        Some(4)
    }
}

/// All pictures of the scene, from the far ones to the near ones.
fn pieces<'a>(items: &'a [Item], fit: &Fit, set: Set<'a>, hoses: &'a Hoses, laptop: bool) -> Vec<Piece<'a>> {
    let zero = [0.0; 3];
    let screw = if laptop { &LAP_SCREW } else { &DESK_SCREW };
    let mut scene = Scene { out: Vec::new(), fit, set, items, screw };
    if laptop {
        notebook(&mut scene, items);
        return scene.out;
    }
    let cooler = items.iter().position(|i| i.layer == "cpu");
    scene.put("sh_board", zero, 0.75, None, Role::Ground);
    scene.put("rad", zero, 1.0, cooler, Role::Radiator);
    scene.put("tank", zero, 1.0, cooler, Role::Tank);
    scene.put("board", zero, 1.0, None, Role::Board);
    for (n, i) in items.iter().enumerate() {
        if let Some(cable) = i.cable {
            scene.put(cable, zero, i.shown, None, Role::Small);
        }
        if i.layer != "cpu" {
            continue;
        }
        let pose = i.pose();
        for (k, hose) in hoses.sprites.iter().enumerate() {
            scene.lay(hose, zero, i.shown, Some(n), Role::Hose(k));
        }
        // The far rail lies behind the pump, the near one in front of it.
        for (rail, away) in [("rail1", -0.6), ("rail0", 1.25)] {
            if rail == "rail0" {
                scene.put("cpu", shift(i), i.shown, Some(n), Role::Body);
            }
            let away = away * pose.open;
            scene.put(rail, [away, 0.0, 0.0], i.shown, Some(n), Role::Small);
            let x = RAILS[usize::from(rail == "rail1")] + away;
            RAIL_SCREWS.iter().for_each(|y| scene.screw([x, *y, DESK_SCREW.at[2]], &pose, i.shown, n));
        }
    }
    for slot in 0..4 {
        let x = slot as f32;
        let module = items.iter().enumerate().find(|(_, i)| i.layer == "ram" && i.dx == x);
        let open = module.map_or(0.0, |(_, i)| i.pose().open);
        let latch = |end: usize| format!("latch0_{end}_{}", still(open, LATCHES));
        let owner = module.map(|(n, _)| n);
        scene.put(&latch(0), [x, 0.0, 0.0], 1.0, owner, Role::Small);
        if let Some((n, i)) = module {
            scene.put("ram", shift(i), i.shown, Some(n), Role::Body);
        }
        scene.put(&latch(1), [x, 0.0, 0.0], 1.0, owner, Role::Small);
    }
    // The only latch a card has is on the board.
    let first = items.iter().position(|i| i.layer == "gpu" && !i.second);
    let catch = still(first.map_or(0.0, |n| items[n].pose().open), CATCHES);
    scene.put(&format!("gpu_latch_{catch}"), zero, 1.0, first, Role::Small);
    for (n, i) in items.iter().enumerate().filter(|(_, i)| i.layer != "cpu" && i.layer != "ram") {
        let pose = i.pose();
        if i.layer == "gpu" {
            scene.put("gpu_post", [i.dx, i.dy, 0.0], i.shown, Some(n), Role::Small);
        }
        scene.put(i.layer, shift(i), i.shown, Some(n), Role::Body);
        match i.layer {
            // The card takes its screws along.
            "gpu" => {
                let up = pose.body[2];
                GPU_SCREWS.iter().for_each(|[x, y, z]| scene.screw([*x, y + i.dy, z + up], &pose, i.shown, n));
            }
            "nvme" => {
                let [x, y, z] = NVME_SCREW;
                scene.screw([x + i.dx, y + 0.8 * pose.open, z], &pose, i.shown, n);
            }
            _ => {}
        }
    }
    scene.out
}

/// The same for a notebook. What lies on it nearer than the parts in their places (its edge, the top of a
/// slot) is drawn once more over them.
fn notebook(scene: &mut Scene, items: &[Item]) {
    let zero = [0.0; 3];
    scene.put("lap", zero, 1.0, None, Role::Board);
    for (n, i) in items.iter().enumerate() {
        let (pose, own) = (i.pose(), Some(n));
        let risen = pose.body[2] > 0.0;
        // The hook of the far holder is over the module until it opens; the module rises past it.
        if i.layer == "lram" && risen {
            scene.holders(i.dy, pose.open, own, &[0]);
        }
        scene.put(i.layer, shift(i), i.shown, own, Role::Body);
        let by = [0.0, i.dy, 0.0];
        match i.layer {
            "lram" => {
                if !risen {
                    scene.put("lram_over", by, i.shown, own, Role::Small);
                }
                scene.holders(i.dy, pose.open, own, if risen { &[1] } else { &[0, 1] });
            }
            "lnvme" => {
                if !risen {
                    scene.put("lnvme_over", by, i.shown, own, Role::Small);
                }
                let [x, y] = pose.away;
                if pose.tilt == 0.0 {
                    let seat = LAP_SCREW.at;
                    scene.screw([seat[0] + x, seat[1] + y + i.dy, seat[2]], &pose, i.shown, n);
                } else {
                    // Only the last picture has the shadow on the board.
                    let last = TILTS - 1;
                    let tilt = if pose.tilt == 1.0 { last } else { still(pose.tilt, TILTS).min(last - 1) };
                    let by = [x - LAID[0], y - LAID[1] + i.dy, pose.lift - LAID[2]];
                    scene.put(&format!("lscrew{tilt}"), by, i.shown, own, Role::Small);
                }
            }
            // The cooler and the battery take their screws along.
            "lcool" | "lbat" => {
                let [_, y, z] = pose.body;
                let (places, seat): (&[[f32; 2]], _) =
                    if i.layer == "lbat" { (&BATTERY_SCREWS, 0.44) } else { (&COOLER_SCREWS, 0.57) };
                for (k, [sx, sy]) in places.iter().enumerate() {
                    // The ears of the fans are a little lower.
                    let seat = if k < 8 { seat } else { 0.55 };
                    scene.screw([*sx, sy + y, seat + z], &pose, i.shown, n);
                }
            }
            _ => {}
        }
    }
    let modules = items.iter().filter(|i| i.layer == "lram").count();
    (modules..2).for_each(|slot| scene.holders(slot as f32 * RAM_STEP, 0.0, None, &[0, 1]));
    scene.put("lap_over", zero, 1.0, None, Role::Small);
}

/// The rectangle with all these points.
fn around(corners: &[[f32; 2]]) -> Area {
    let one = |[x, y]: &[f32; 2]| [*x as i32 - 1, *y as i32 - 1, *x as i32 + 2, *y as i32 + 2];
    corners.iter().map(one).reduce(union).unwrap_or_default()
}

/// Which of the `count` pictures shows a latch this far open.
fn still(open: f32, count: usize) -> usize {
    (open * (count - 1) as f32).round() as usize
}

struct Scene<'a, 'b> {
    out: Vec<Piece<'a>>,
    fit: &'b Fit,
    set: Set<'a>,
    items: &'a [Item],
    screw: &'static Screw,
}

impl<'a> Scene<'a, '_> {
    fn put(&mut self, layer: &str, by: [f32; 3], alpha: f32, item: Option<usize>, role: Role) {
        self.lay(self.set.layers.get(layer), by, alpha, item, role);
        let power = self.set.power(layer, item, self.items);
        let last = self.out.last_mut().expect("just laid");
        (last.off, last.power) = (self.set.off.get(layer), power);
    }

    fn lay(&mut self, sprite: &'a Sprite, by: [f32; 3], alpha: f32, item: Option<usize>, role: Role) {
        let at = origin(self.fit, by);
        self.out.push(Piece { sprite, off: sprite, power: 1.0, at, alpha, item, role, hole: None });
    }

    /// The steel holders of a notebook's memory: the far one and the near one, `dy` from the first slot's.
    fn holders(&mut self, dy: f32, open: f32, owner: Option<usize>, ends: &[usize]) {
        for end in ends {
            let away = [-0.16, 0.16][*end] * open;
            self.put(["lclip0", "lclip1"][*end], [away, dy, 0.0], 1.0, owner, Role::Small);
        }
    }

    /// A screw whose head sits at `seat` when it is in.
    fn screw(&mut self, seat: [f32; 3], pose: &Pose, alpha: f32, item: usize) {
        let Screw { name, at, hole: half } = self.screw;
        let mut by = [0, 1, 2].map(|k| seat[k] - at[k]);
        let hole = iso(seat[0], seat[1], seat[2]);
        by[2] += pose.lift;
        if pose.lift > 0.01 {
            self.put(&format!("{name}shaft"), by, alpha, Some(item), Role::Small);
            let [x, y] = [0, 1].map(|k| self.fit.origin[k] as f32 + hole[k] * self.fit.unit);
            self.out.last_mut().expect("just put").hole = Some([x, y, half * self.fit.unit]);
        }
        let turn = (900.0 * pose.screw / 10.0) as usize % TURNS;
        self.put(&format!("{name}bolt{turn}"), by, alpha, Some(item), Role::Small);
    }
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
        let same = before.filter(|b| b.devices == devices && b.laptop == laptop);
        if let Some(old) = same {
            go_on(&mut items, &old.items);
        }
        let set = if laptop { &lanes().lap } else { &lanes().desk };
        Rig {
            signals: Signals::new(set.iter(), fit.origin, fit.unit),
            loads: vec![Load::default(); devices.len()],
            fit,
            devices,
            laptop,
            items,
            layers,
            off: Arc::new(Layers::of(HashMap::new())),
            levels: None,
            strip: None,
            bare: None,
            chosen: None,
            hot: None,
            dyed: None,
            sky,
            open: false,
            aside: 0.0,
            rest: Vec::new(),
            moving: Vec::new(),
            overlays: Vec::new(),
            rims: HashMap::new(),
            rim: [15, 122, 209],
            time: same.map_or(0.0, |b| b.time),
            arm: 0,
            hoses: Hoses::default(),
            water: same.map_or_else(Water::default, |b| b.water),
            eye: String::new(),
            look: None,
            looking: None,
            looked: 0.0,
            glow: None,
            was: None,
            came: 0.0,
            glowing: None,
            still: None,
            blinked: false,
            score: before.and_then(|b| b.score),
            stale: true,
            moved: None,
            motion,
        }
    }

    /// Everything is in its place at once, as if the model had been there for `time` seconds.
    pub fn settle(&mut self, time: f32) {
        self.time = time;
        let levels = self.levels.is_some();
        for n in 0..self.items.len() {
            let taken = f32::from(u8::from(self.raised(&self.items[n])));
            let i = &mut self.items[n];
            (i.shown, i.taken) = (1.0, taken);
            i.power = if levels { 1.0 } else { 1.0 - taken };
        }
        self.stale = true;
    }

    /// Goes on from where another picture of the same PC is.
    pub fn go_on(&mut self, from: &Rig) {
        if from.devices == self.devices {
            go_on(&mut self.items, &from.items);
            (self.time, self.water, self.stale) = (from.time, from.water, true);
            // Its eye was drawn for the time before, still shut.
            (self.look, self.looking) = (None, None);
            (self.glow, self.was, self.glowing) = (None, None, None);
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

    /// The eye that looks from the pump.
    pub fn set_eye(&mut self, id: &str) {
        if self.eye != id {
            self.eye = id.into();
            (self.look, self.looking) = (None, None);
            (self.glow, self.was, self.glowing, self.still) = (None, None, None, None);
            self.stale = true;
        }
    }

    pub fn set_rim(&mut self, color: [u8; 3]) {
        if self.rim != color {
            self.rim = color;
            self.rims.clear();
            self.stale = true;
        }
    }

    pub fn set_score(&mut self, score: Option<(u32, usize)>) {
        self.stale |= self.score != score;
        self.score = score;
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

    /// Lights the part whose colours are being chosen.
    pub fn light_part(&mut self, part: Option<usize>) {
        self.stale |= self.dyed != part;
        self.dyed = part;
    }

    /// How much of the light of each part is on, instead of their being in place.
    pub fn set_levels(&mut self, goal: [f32; 5]) {
        let levels = self.levels.get_or_insert(Levels { now: goal, goal });
        self.stale |= levels.goal != goal;
        levels.goal = goal;
    }

    /// The board alone in the same place: its traces run where the parts were.
    pub fn bare(&self, color: [u8; 3]) -> Rig {
        let mut sprites = self.layers.sprites.clone();
        sprites.retain(|name, _| !["rad", "tank", "sh_board", "sh_lap"].contains(&name.as_str()));
        let layers = Arc::new(Layers::of(sprites));
        let mut rig = Rig::new(Vec::new(), self.laptop, self.fit, layers, self.sky.clone(), None, self.motion);
        let (lanes, more): (_, &[_]) = if self.laptop { (&lanes().lap, &[]) } else { (&lanes().desk, under_disks()) };
        rig.signals = Signals::new(lanes.iter().chain(more), self.fit.origin, self.fit.unit);
        // The traces of a notebook lie closer together: wide ones would run into one.
        let wide = if self.laptop { 0.055 } else { 0.09 };
        rig.signals.on_bare_board(color.map(f32::from), self.fit.unit, wide);
        rig.bare = Some(0.55);
        rig.off = self.off.clone();
        rig.strip = self.strip.as_ref().map(|s| Strip { lit: s.lit.clone(), ..*s });
        rig.light_part(Some(3));
        rig
    }

    /// The light on the chipset becomes a level strip: on the board it goes out.
    pub fn set_strip(&mut self) {
        let (Some(lit), Some(off)) = (self.layers.sprites.get("board"), self.off.sprites.get("board")) else { return };
        let (lit, off) = (lit.clone(), off.clone());
        let corners = self.corners(STRIP, true, 1.0, [0.0; 3]);
        let [x, y] = self.fit.origin;
        let mut carved = Sprite::clone(&lit);
        let view = |n: usize, p: &mut [u8; 4]| {
            let at = [x + lit.x + n as i32 % lit.w, y + lit.y + n as i32 / lit.w].map(|v| v as f32 + 0.5);
            if inside(&corners, at[0], at[1]) > 0.0 {
                *p = off.px[n];
            }
        };
        carved.px.iter_mut().enumerate().for_each(|(n, p)| view(n, p));
        let mut sprites = self.layers.sprites.clone();
        sprites.insert("board".into(), Arc::new(carved));
        self.layers = Arc::new(Layers::of(sprites));
        self.strip = Some(Strip { lit, now: 0.0, goal: 0.0 });
        self.stale = true;
    }

    pub fn fill_strip(&mut self, goal: f32) {
        if let Some(strip) = &mut self.strip {
            strip.goal = goal;
        }
    }

    /// Something is still changing, though no part moves.
    pub fn unsettled(&self) -> bool {
        let fills = self.strip.as_ref().is_some_and(|s| s.now != s.goal);
        self.stale || self.moving() || fills || self.levels.as_ref().is_some_and(|l| l.now != l.goal)
    }

    /// These readings fill the level strips differently.
    pub fn refilled(&self, loads: &[Load]) -> bool {
        self.loads.iter().zip(loads).any(|(a, b)| a.level != b.level)
    }

    /// The model without its backdrop.
    pub fn draw_on_black(&mut self, px: &mut Vec<[u8; 3]>) {
        let black = vec![[0; 3]; (self.fit.size[0] * self.fit.size[1]) as usize];
        let rest = std::mem::replace(&mut self.rest, black);
        let mut own = std::mem::take(&mut self.rest);
        self.in_strips(self.whole(), &mut own, |view| self.draw_parts(view));
        self.rest = own;
        self.light_lid(self.whole());
        let own = std::mem::replace(&mut self.rest, rest);
        px.clone_from(&own);
        self.in_strips(self.whole(), px, |view| self.draw_moving(view));
    }

    /// The layers with their light out.
    pub fn set_off(&mut self, off: Arc<Layers>) {
        self.off = off;
        self.hoses.sprites.clear();
        self.stale = true;
    }

    /// The same model in other colours.
    pub fn dye(&mut self, layers: Arc<Layers>) {
        self.layers = layers;
        self.off = Arc::new(Layers::of(HashMap::new()));
        self.hoses.sprites.clear();
        self.stale = true;
    }

    fn at(&self, x: f32, y: f32, z: f32) -> [f32; 2] {
        let q = iso(x, y, z);
        [self.fit.origin[0] as f32 + q[0] * self.fit.unit, self.fit.origin[1] as f32 + q[1] * self.fit.unit]
    }

    /// The same for a point of a part, wherever the part is now.
    fn on(&self, i: &Item, [x, y, z]: [f32; 3]) -> [f32; 2] {
        let [dx, dy, dz] = shift(i);
        self.at(x + dx, y + dy, z + dz)
    }

    fn pieces(&self) -> Vec<Piece<'_>> {
        pieces(&self.items, &self.fit, self.set(), &self.hoses, self.laptop)
    }

    fn set(&self) -> Set<'_> {
        Set { layers: &self.layers, off: &self.off, levels: self.levels.as_ref().map(|l| &l.now) }
    }

    /// How much of the light of this layer of a part is on.
    fn power(&self, layer: &str, item: usize) -> f32 {
        self.set().power(layer, Some(item), &self.items)
    }

    fn sliding(&self) -> bool {
        self.aside != f32::from(u8::from(self.open))
    }

    /// A part is on its way out or back, or the whole model aside.
    pub fn moving(&self) -> bool {
        self.restless() || self.items.iter().any(|i| i.speed != 0.0)
    }

    /// The whole picture is new every frame: the model moves aside or its parts are just appearing.
    pub fn restless(&self) -> bool {
        self.sliding() || self.items.iter().any(|i| i.shown < 1.0)
    }

    fn load(&self, device: usize) -> Load {
        self.loads[device]
    }

    fn raised(&self, i: &Item) -> bool {
        self.chosen.is_some_and(|d| i.holds(d, &self.devices))
    }

    /// Moves the model on by `dt` seconds. `true` — the whole picture has to be drawn again.
    pub fn step(&mut self, dt: f32) -> bool {
        self.time += dt;
        let mut changed = Vec::new();
        if self.sliding() {
            let goal = f32::from(u8::from(self.open));
            let next = self.aside + (goal - self.aside) * (1.0 - (-11.0 * dt).exp());
            self.slide(if self.motion && (goal - next).abs() > 0.004 { next } else { goal });
        }
        let before: Vec<_> = (0..self.items.len()).map(|n| self.on_way(n).then(|| self.reach(n))).collect();
        self.shine(dt);
        for n in 0..self.items.len() {
            let i = &self.items[n];
            let goal = f32::from(u8::from(self.raised(i)));
            let rate = 1.0 / TAKE;
            let load = self.load(i.device);
            // A notebook's fans follow the busier of the two chips they cool.
            let spin = i.gpu.map_or(load.fan, |g| load.fan.max(self.load(g).fan));
            let lamp = i.lamp().is_some();
            let (roll, wait) = (self.signals.random(), self.time < n as f32 * 0.07 + 0.05);
            let (time, motion, levels) = (self.time, self.motion, self.levels.is_some());
            let i = &mut self.items[n];
            if !motion {
                self.stale |= i.taken != goal || i.shown < 1.0;
                (i.taken, i.speed, i.shown, i.light, i.power) = (goal, 0.0, 1.0, 0.0, 1.0 - goal);
                continue;
            }
            if (!wait || i.shown > 0.0 || time > 2.0) && (i.shown < 1.0 || i.taken != goal) {
                // A part called back halfway slows down before it turns round.
                let full = (goal - i.taken).signum() * rate;
                i.speed += (full - i.speed) * (1.0 - (-16.0 * dt).exp());
                let next = i.taken + i.speed * dt;
                let there = i.taken == goal || (goal - next) * full <= 0.0;
                (i.taken, i.speed) = if there { (goal, 0.0) } else { (next.clamp(0.0, 1.0), i.speed) };
                self.stale |= i.shown < 1.0 || there;
                i.shown = (i.shown + dt * 5.0).min(1.0);
                changed.push(n);
            }
            // On a page where the light tells something else, a part taken out goes on working.
            let plugged = i.plugged() || levels;
            let power = if plugged { (i.power + dt * OUT).min(1.0) } else { (i.power - dt * OUT).max(0.0) };
            if power != i.power {
                i.power = power;
                changed.push(n);
                // The light of its fans lies on the whole model.
                self.stale |= i.layer == "cpu" || power.fract() == 0.0;
            }
            // Fans pick up and lose speed slowly.
            let spin = if plugged { spin } else { 0.0 };
            i.spin += (spin - i.spin) * (dt * if plugged { 1.6 } else { 5.0 }).min(1.0);
            if i.spin >= 0.01 {
                // Never slower than one of its eight pictures per frame: it would look jerky.
                i.turn = (i.turn + (48.0 + i.spin * 72.0) * dt) % 8.0;
            }
            if lamp {
                i.light = (i.light - dt * 9.0).max(0.0);
                if plugged && roll < dt * (0.3 + load.busy * 0.35).min(16.0) {
                    i.light = 1.0;
                }
                if i.layer == "hdd" && plugged && load.busy > 1.0 && roll < dt * 6.0 {
                    self.arm = (self.arm + 1) % 3;
                }
            }
        }
        if self.motion {
            self.signals.step(dt, &self.rates());
            let pump = self.items.iter().find(|i| i.layer == "cpu");
            let (cpu, power) = pump.map_or((0.0, 0.0), |i| (self.load(i.device).level, i.power));
            self.water.step(dt, cpu, power);
        }
        if !self.stale && !changed.is_empty() {
            self.redraw(&changed, &before);
        }
        if self.laptop {
            self.watch_lid();
        } else if self.bare.is_none() {
            self.watch();
        }
        if self.motion && !self.moving() && !self.stale {
            self.keep_turns();
        }
        self.stale
    }

    /// The light of the parts goes on or out.
    fn shine(&mut self, dt: f32) {
        let motion = self.motion;
        if let Some(Strip { now, goal, .. }) = self.strip.as_mut().filter(|s| s.now != s.goal) {
            let next = *now + (*goal - *now) * (1.0 - (-4.0 * dt).exp());
            *now = if motion && (*goal - next).abs() > 0.004 { next } else { *goal };
            self.stale |= !motion;
        }
        let Some(Levels { now, goal }) = self.levels.as_mut().filter(|l| l.now != l.goal) else { return };
        for (now, goal) in now.iter_mut().zip(goal) {
            let step = (*goal - *now) * (1.0 - (-6.0 * dt).exp());
            *now = if motion && (*goal - *now).abs() > 0.01 { *now + step } else { *goal };
        }
        self.stale = true;
    }

    /// The more a device works, the more pulses run to it; to one that is unplugged none do, and without the
    /// processor there are none at all.
    fn rates(&self) -> Rates {
        let most = |fits: fn(&Kind) -> bool| {
            let busy = self.devices.iter().zip(&self.loads).filter(|(d, _)| fits(&d.kind)).map(|(_, l)| l.level);
            busy.fold(0.0, f32::max)
        };
        let cpu = most(|k| matches!(k, Kind::Cpu { .. }));
        let gpu = most(|k| matches!(k, Kind::Gpu { .. }));
        let nvme = most(|k| matches!(k, Kind::Disk { bus: Bus::Nvme, .. }));
        let side = most(|k| matches!(k, Kind::Disk { bus: Bus::Ssd | Bus::Hdd | Bus::Unknown, .. }));
        let works = |layers: &[&str]| {
            let own = self.items.iter().filter(|i| layers.contains(&i.layer));
            own.map(|i| i.power).reduce(f32::max).unwrap_or(1.0)
        };
        let all = match &self.levels {
            Some(levels) => levels.now[4],
            None => works(&["cpu", "lcool"]),
        };
        Rates {
            ram: (0.35 + cpu * 3.0) * all * works(&["ram", "lram"]),
            gpu: (0.25 + gpu * 3.0) * all * works(&["gpu"]),
            nvme: (0.45 + nvme * 3.5) * all * works(&["nvme", "lnvme"]),
            side: (0.35 + side * 3.5) * all * works(&["ssd", "hdd"]),
            power: (0.45 + (cpu + gpu) * 1.5) * all,
            sys: (0.35 + (cpu + nvme) * 1.1) * all,
        }
    }

    /// The whole picture. Draws the parts again if they changed and finds anew what moves on them.
    pub fn draw(&mut self, px: &mut Vec<[u8; 3]>) {
        if std::mem::take(&mut self.stale) {
            self.bend_hoses();
            self.draw_rims();
            let mut rest = std::mem::take(&mut self.rest);
            rest.clone_from(&self.sky);
            self.in_strips(self.whole(), &mut rest, |view| self.draw_parts(view));
            self.rest = rest;
            self.moved = None;
            self.find_moving(self.whole());
            self.light_lid(self.whole());
            if let Some(alpha) = self.bare {
                let alpha = alpha * self.levels.as_ref().map_or(1.0, |l| l.now[4]);
                let mut rest = std::mem::take(&mut self.rest);
                self.in_strips(self.whole(), &mut rest, |view| self.signals.draw_lanes(view, alpha));
                self.rest = rest;
            }
        }
        self.blinked = self.glow.as_ref().is_some_and(|g| g.wide);
        px.clone_from(&self.rest);
        self.in_strips(self.whole(), px, |view| self.draw_moving(view));
    }

    fn on_way(&self, n: usize) -> bool {
        self.items[n].taken != f32::from(u8::from(self.raised(&self.items[n])))
    }

    /// The shadows a part throws on the board: their layers, places and strength.
    fn shadows(&self, i: &Item) -> Vec<(String, [i32; 2], f32)> {
        let (lift, alpha) = (i.pose().body[2] / i.up, i.shown * 0.85);
        if i.second {
            return vec![("sh_gpu2".into(), self.fit.origin, alpha * (1.0 - lift * 0.6))];
        }
        let at = origin(&self.fit, [i.dx, i.dy, 0.0]);
        vec![(format!("sh_{}", i.layer), at, alpha * (1.0 - lift)), (format!("sh_{}_up", i.layer), at, alpha * lift)]
    }

    /// The rectangle with everything that moves when a part is taken out.
    fn reach(&self, n: usize) -> Area {
        let pad = (EDGE * self.fit.unit / super::layers::K).ceil() as i32 + 1;
        let own = |p: &&Piece| p.item == Some(n) && !matches!(p.role, Role::Radiator | Role::Tank);
        let pieces = self.pieces();
        let parts = pieces.iter().filter(own).map(|p| {
            let [x0, y0, x1, y1] = p.area();
            [x0 - pad, y0 - pad, x1 + pad, y1 + pad]
        });
        let shadows = self.shadows(&self.items[n]).into_iter().map(|(name, at, _)| {
            let s = self.layers.get(&name);
            [at[0] + s.x, at[1] + s.y, at[0] + s.x + s.w, at[1] + s.y + s.h]
        });
        cross(parts.chain(shadows).reduce(union).unwrap_or_default(), self.whole())
    }

    /// Draws again only where the `changed` parts were and are now.
    fn redraw(&mut self, changed: &[usize], before: &[Option<Area>]) {
        self.bend_hoses();
        let now = changed.iter().map(|n| self.reach(*n));
        let Some(area) = now.chain(changed.iter().filter_map(|n| before[*n])).reduce(union) else { return };
        let (line, width) = (self.fit.size[0], (area[2] - area[0]) as usize);
        let rows = |y: i32| {
            let from = (y * line + area[0]) as usize;
            from..from + width
        };
        let mut px: Vec<_> = (area[1]..area[3]).flat_map(|y| &self.sky[rows(y)]).copied().collect();
        self.in_strips(area, &mut px, |view| self.draw_parts(view));
        for (y, row) in (area[1]..area[3]).zip(px.chunks_exact(width)) {
            self.rest[rows(y)].copy_from_slice(row);
        }
        self.moved = Some(self.moved.map_or(area, |m| union(m, area)));
        self.find_moving(area);
        self.light_lid(area);
    }

    fn draw_rims(&mut self) {
        for i in &self.items {
            let lined = self.raised(i) || self.hot.is_some_and(|d| i.holds(d, &self.devices));
            if lined && !self.rims.contains_key(i.layer) {
                self.rims.insert(i.layer, outline(self.layers.get(i.layer), self.fit.unit, self.rim));
            }
        }
        // Colours belong to more than the devices: the radiator and the board have them too.
        let around: &[_] = if self.laptop { &["lap"] } else { &["rad", "tank", "board"] };
        let own = self.items.iter().map(|i| i.layer).filter(|l| !l.ends_with("nvme")).chain(around.iter().copied());
        for layer in own.filter(|l| self.dyed.is_some_and(|d| parts_of(l).contains(&Some(d)))) {
            self.rims.entry(layer).or_insert_with(|| outline(self.layers.get(layer), self.fit.unit, self.rim));
        }
    }

    /// Draws a picture in strips, one a thread: a part on its way needs a whole new one every frame.
    fn in_strips(&self, area: Area, px: &mut [[u8; 3]], draw: impl Fn(&mut View) + Sync) {
        let (width, height) = (area[2] - area[0], area[3] - area[1]);
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get().clamp(1, 8)) as i32;
        let rows = (height + threads - 1) / threads;
        std::thread::scope(|scope| {
            for (n, px) in (0..).zip(px.chunks_mut((width * rows) as usize)) {
                let draw = &draw;
                let top = area[1] + n * rows;
                let area = [area[0], top, area[2], top + px.len() as i32 / width];
                scope.spawn(move || draw(&mut View { area, px }));
            }
        });
    }

    /// The corners of the pump's screen now.
    fn pump(&self) -> Option<[[f32; 2]; 3]> {
        let i = self.items.iter().find(|i| i.layer == "cpu")?;
        Some(screen::CORNERS.map(|c| self.on(i, c)))
    }

    fn paint_fan(&self, view: &mut View, m: &Moving, fan: &str, at: [i32; 2], (frame, blur): (usize, u32)) {
        let power = self.fan_power(m, fan);
        let both = |name: &str| [self.layers.get(name), self.off.get(name)];
        view.glow(both(&format!("{fan}_s{frame}")), power, at, m.area, |x, y| m.seen(x, y));
        if blur > 0 {
            view.glow(both(&format!("{fan}_b{frame}")), power, at, m.area, |x, y| (m.seen(x, y) * blur) >> 8);
        }
    }

    /// The right fan of a notebook's cooler is the graphics card's.
    fn fan_power(&self, m: &Moving, fan: &str) -> f32 {
        let right = fan == "fan_lap" && m.area[0] > self.at(GPU_SIDE, 0.0, 0.0)[0] as i32;
        self.power(if right { "gpu" } else { fan }, m.item)
    }

    /// Lays the fans' pictures of this frame into the scene and keeps them: they come back every turn, and
    /// a ready row is only copied.
    fn keep_turns(&mut self) {
        let mut moving = std::mem::take(&mut self.moving);
        for m in &mut moving {
            let What::Fan(fan, at) = m.what else { continue };
            let (frame, blur) = self.items[m.item].turned();
            let power = cover(self.fan_power(m, fan));
            if m.turns[frame].as_ref().is_some_and(|t| t.blur == blur && t.power == power) {
                continue;
            }
            let [x0, y0, x1, y1] = m.area;
            let line = self.fit.size[0];
            let still = |y: i32| &self.rest[(y * line + x0) as usize..(y * line + x1) as usize];
            let mut px: Vec<_> = (y0..y1).flat_map(still).copied().collect();
            self.paint_fan(&mut View { area: m.area, px: &mut px }, m, fan, at, (frame, blur));
            let mut turn = Turn { blur, power, rows: Vec::new(), px: Vec::new() };
            for (y, row) in (y0..y1).zip(px.chunks_exact((x1 - x0) as usize)) {
                let mut x = x0;
                for piece in row.iter().zip(still(y)).collect::<Vec<_>>().chunk_by(|a, b| (a.0 == a.1) == (b.0 == b.1))
                {
                    if piece[0].0 != piece[0].1 {
                        turn.rows.push((y, x, piece.len() as i32));
                        turn.px.extend(piece.iter().map(|p| *p.0));
                    }
                    x += piece.len() as i32;
                }
            }
            m.turns[frame] = Some(turn);
        }
        self.moving = moving;
    }

    /// Brings the eye on the pump up to date. It takes milliseconds to draw, so another thread does it;
    /// only the first picture is waited for. Without motion the eye is open and still.
    fn watch(&mut self) {
        if self.look.is_none() {
            let time = if self.motion { self.time } else { 3.0 };
            self.look = Some(Look::new(&self.eye, time, self.fit.unit, self.pump()));
        }
        if let Some(done) = self.looking.take_if(|l| l.is_finished()) {
            self.look = done.join().ok().or(self.look.take());
        }
        if self.motion && self.looking.is_none() && self.time - self.looked >= EYE_FRAME {
            self.looked = self.time;
            let (id, time, unit, pump) = (self.eye.clone(), self.time, self.fit.unit, self.pump());
            let draw = move || Look::new(&id, time, unit, pump);
            self.looking = std::thread::Builder::new().name("opti-eye".into()).spawn(draw).ok();
        }
    }

    /// The same for the screen of a notebook.
    fn watch_lid(&mut self) {
        let still = self.still.get_or_insert_with(|| {
            self.stale = true;
            Arc::new(Glow::still(&self.eye, self.fit.unit))
        });
        if !self.motion {
            self.glow = None;
            return;
        }
        let done = match self.glow {
            None => Some(Glow::now(&self.eye, self.time, self.fit.unit, still)),
            Some(_) => self.glowing.take_if(|l| l.is_finished()).and_then(|l| l.join().ok()),
        };
        if self.glowing.is_none() && self.time - self.looked >= Glow::lasts(&self.eye, self.time) {
            self.looked = self.time;
            let (id, time, unit, still) = (self.eye.clone(), self.time, self.fit.unit, still.clone());
            let draw = move || Glow::now(&id, time, unit, &still);
            self.glowing = std::thread::Builder::new().name("opti-eye".into()).spawn(draw).ok();
        }
        if let Some(new) = done {
            let wide = new.wide;
            self.was = self.glow.replace(new).filter(|old| old.wide == wide);
            if self.was.is_none() {
                self.spread();
                self.stale |= self.blinked && !wide;
            }
            self.came = self.time;
        }
    }

    /// The light of the open eye is part of the still scene.
    fn light_lid(&mut self, area: Area) {
        let mut rest = std::mem::take(&mut self.rest);
        if let (Some(still), Some(m)) = (&self.still, self.moving.iter().find(|m| matches!(m.what, What::Lid))) {
            let area = cross(m.area, area);
            let line = self.fit.size[0];
            for (y, row) in (0..).zip(rest.chunks_exact_mut(line as usize)).skip(area[1].max(0) as usize) {
                if y >= area[3] || is_empty(area) {
                    break;
                }
                let px = &mut row[area[0] as usize..area[2] as usize];
                still.lay(&mut View { area: [area[0], y, area[2], y + 1], px }, self.fit.origin, None, None, |x, y| {
                    m.seen(x, y)
                });
            }
        }
        self.rest = rest;
    }

    /// The hoses go after the pump.
    fn bend_hoses(&mut self) {
        let Some(pump) = self.items.iter().position(|i| i.layer == "cpu") else { return };
        let (up, power) = (self.items[pump].pose().body[2], self.power("tube0", pump));
        if self.hoses.sprites.is_empty() || self.hoses.up != up || self.hoses.power != power {
            let bend = |n| {
                let layer = format!("tube{n}");
                let rest = lit(self.layers.get(&layer), self.off.get(&layer), power);
                hose::bend(rest.as_ref(), n, up, self.fit.unit)
            };
            let sprites = std::thread::scope(|scope| {
                let other = scope.spawn(|| bend(1));
                vec![bend(0), other.join().expect("a bent hose")]
            });
            let lines = (0..2).map(|n| hose::middle(n, up, self.fit.unit)).collect();
            self.hoses = Hoses { up, power, sprites, lines };
        }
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
        let pieces = self.pieces();
        let ground =
            pieces.iter().take_while(|p| matches!(p.role, Role::Ground | Role::Radiator | Role::Tank | Role::Board));
        let ground = ground.count();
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
        if self.laptop {
            shadow(view, "sh_lap", origin, 0.75);
        }
        self.draw_pieces(view, &pieces[..ground]);
        for i in &self.items {
            let Some(cable) = i.cable else { continue };
            if !i.second {
                shadow(view, &format!("sh_{cable}"), origin, i.shown * 0.85);
            }
        }
        // All shadows first: they lie on the board, not on the parts.
        for i in &self.items {
            self.shadows(i).into_iter().for_each(|(name, at, alpha)| shadow(view, &name, at, alpha));
        }
        self.draw_pieces(view, &pieces[ground..]);
    }

    /// The layer whose colours a piece has: small ones go with what they hold.
    fn layer_of(&self, p: &Piece) -> &'static str {
        match p.role {
            Role::Ground => "",
            _ if self.laptop => p.item.map_or("lap", |n| self.items[n].layer),
            Role::Board => "board",
            Role::Radiator => "rad",
            Role::Tank => "tank",
            _ => p.item.map_or("board", |n| self.items[n].layer),
        }
    }

    fn draw_pieces(&self, view: &mut View, pieces: &[Piece]) {
        for p in pieces {
            let layer = self.layer_of(p);
            let dyed = parts_of(layer).map(|part| part.is_some() && part == self.dyed);
            if let Some(line) = self.rims.get(layer).filter(|_| !matches!(p.role, Role::Small | Role::Hose(_))) {
                match dyed {
                    [false, false] => {}
                    [_, false] if layer != "lcool" => view.over(line, p.at, p.alpha),
                    // Half of a notebook's cooler.
                    [_, right] => view.paint(line, p.at, self.whole(), |x, y| {
                        if (self.across(p.at, x, y) > GPU_SIDE) == right {
                            cover(p.alpha)
                        } else {
                            0
                        }
                    }),
                }
            }
            let Some(i) = p.item.map(|n| &self.items[n]).filter(|_| p.role == Role::Body) else {
                let (both, all) = ([p.sprite, p.off], cover(p.alpha));
                match p.hole {
                    None if all == 0 => {}
                    None => view.glow(both, p.power, p.at, self.whole(), |_, _| all),
                    Some([x, y, r]) => {
                        view.glow(both, p.power, p.at, self.whole(), |px, py| {
                            let dx = (px as f32 + 0.5 - x).abs().min(r);
                            let edge = y + (r * r - dx * dx).sqrt() * 0.577 - py as f32;
                            (all as f32 * edge.clamp(0.0, 1.0)) as u32
                        });
                    }
                }
                if let Some((score, level)) = self.score.filter(|_| p.role == Role::Board) {
                    let at = if self.laptop { screen::LAP_DIGITS } else { screen::DESK_DIGITS };
                    screen::digits(view, self.fit.origin, self.fit.unit, at, score, level);
                }
                continue;
            };
            let hot = self.hot.is_some_and(|d| i.holds(d, &self.devices));
            let rim = match (hot, self.raised(i)) {
                (true, _) => i.shown,
                (_, true) => i.shown * 0.55,
                _ => 0.0,
            };
            if rim > 0.0 {
                if let Some(line) = self.rims.get(i.layer) {
                    view.over(line, p.at, rim);
                }
            }
            let (both, all) = ([p.sprite, p.off], cover(p.alpha));
            if all > 0 {
                match self.levels.as_ref().filter(|_| i.layer == "lcool").map(|l| l.now) {
                    None => view.glow(both, p.power, p.at, self.whole(), |_, _| all),
                    // Each half of a notebook's cooler has its own light.
                    Some([left, right, ..]) => {
                        for (power, side) in [(left, false), (right, true)] {
                            view.glow(both, power, p.at, self.whole(), |x, y| {
                                if (self.across(p.at, x, y) > GPU_SIDE) == side {
                                    all
                                } else {
                                    0
                                }
                            });
                        }
                    }
                }
            }
            if i.shown < 1.0 {
                continue;
            }
            let level = self.load(i.device).level * if self.levels.is_some() { 1.0 } else { i.power };
            if level <= 0.0 {
                continue;
            }
            for (lit, of_gpu, strip, along_x) in i.bars() {
                let level = if *of_gpu { i.gpu.map_or(0.0, |g| self.load(g).level) } else { level };
                self.draw_strip(view, i, p.at, self.layers.get(lit), *strip, *along_x, level);
            }
        }
    }

    /// The outline of a level strip filled to `level`, `by` — how far its part is from its place.
    fn corners(&self, strip: [f32; 6], along_x: bool, level: f32, by: [f32; 3]) -> [[f32; 2]; 6] {
        let [x0, mut y0, z0, mut x1, y1, z1] = strip;
        if along_x {
            x1 = x0 + (x1 - x0) * level;
        } else {
            y0 = y1 - (y1 - y0) * level;
        }
        // A little wider than the strip: its glow is cut only where the level ends.
        const E: f32 = 0.05;
        let corner = |x: f32, y: f32, z: f32| self.at(x + by[0], y + by[1], z + by[2]);
        [
            corner(x0 - E, y1 + E, z0 - E),
            corner(x0 - E, y1 + E, z1 + E),
            corner(x0 - E, y0 - E, z1 + E),
            corner(x1, y0 - E, z1 + E),
            corner(x1, y0 - E, z0 - E),
            corner(x1, y1 + E, z0 - E),
        ]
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
        let corners = self.corners(strip, along_x, level, shift(i));
        let area = around(&corners);
        view.paint(lit, at, area, |x, y| cover(inside(&corners, x as f32 + 0.5, y as f32 + 0.5)));
    }

    /// After the parts are drawn: what turns and blinks on them, and what of it is in sight.
    /// Outside `changed` nothing has.
    fn find_moving(&mut self, changed: Area) {
        let (layers, off) = (self.layers.clone(), self.off.clone());
        let set = Set { layers: &layers, off: &off, levels: None };
        let pieces = pieces(&self.items, &self.fit, set, &self.hoses, self.laptop);
        let mut moving = Vec::new();
        for (p, piece) in pieces.iter().enumerate() {
            // The screen of a notebook belongs to no part.
            if self.laptop && piece.role == Role::Board {
                let ([x, y], b) = (self.fit.origin, lid::bounds(self.fit.unit));
                moving.push((p, 0, What::Lid, [b[0] + x, b[1] + y, b[2] + x, b[3] + y]));
            }
            if self.strip.is_some() && piece.role == Role::Board {
                moving.push((p, 0, What::Strip, around(&self.corners(STRIP, true, 1.0, [0.0; 3]))));
            }
            let Some(n) = piece.item.filter(|n| self.items[*n].shown >= 1.0) else { continue };
            let i = &self.items[n];
            let water = match piece.role {
                Role::Tank => Some(What::Tank),
                Role::Hose(k) => Some(What::Hose(k)),
                _ => None,
            };
            if let Some(what) = water {
                moving.push((p, n, what, piece.area()));
                continue;
            }
            let (fan, shifts): (_, &[f32]) = match piece.role {
                Role::Radiator => ("fan_rad", &RAD_FANS),
                Role::Body => i.fans(),
                _ => continue,
            };
            for dx in shifts {
                let q = iso(*dx, 0.0, 0.0).map(|v| (v * self.fit.unit).round() as i32);
                let (at, s) = ([piece.at[0] + q[0], piece.at[1] + q[1]], layers.get(&format!("{fan}_s0")));
                // The frames differ by a pixel in size.
                let area = [at[0] + s.x - 2, at[1] + s.y - 2, at[0] + s.x + s.w + 2, at[1] + s.y + s.h + 2];
                moving.push((p, n, What::Fan(fan, at), area));
            }
            if piece.role != Role::Body {
                continue;
            }
            if i.layer == "cpu" {
                let corners = screen::CORNERS.map(|c| self.on(i, c));
                moving.push((p, n, What::Eye(corners), screen::bounds(corners)));
            }
            if i.layer == "hdd" {
                let (at, s) = (piece.at, layers.get("hdd_arm0"));
                let area = [at[0] + s.x, at[1] + s.y, at[0] + s.x + s.w, at[1] + s.y + s.h];
                moving.push((p, n, What::Platter(at, self.on(i, [25.3, 4.6, 0.95])), area));
            }
            if let Some(lamp) = i.lamp() {
                let ([x, y], r) = (self.on(i, lamp), self.fit.unit * 0.5);
                let area = [(x - r) as i32, (y - r) as i32, (x + r) as i32 + 1, (y + r) as i32 + 1];
                moving.push((p, n, What::Lamp([x, y]), area));
            }
        }
        let whole = self.whole();
        let seen = |place: usize, area: Area| {
            let mut seen = vec![255u8; size(area) as usize];
            let width = (area[2] - area[0]) as usize;
            for piece in &pieces[place + 1..] {
                let over = cross(area, piece.area());
                for y in over[1]..over[3] {
                    let row = (y - area[1]) as usize * width;
                    for x in over[0]..over[2] {
                        let left = &mut seen[row + (x - area[0]) as usize];
                        *left = (u32::from(*left) * (255 - u32::from(piece.covers(x, y))) / 255) as u8;
                    }
                }
            }
            seen
        };
        let mut known = std::mem::take(&mut self.moving);
        // What stands on the board hides its lanes.
        let over: Vec<_> =
            pieces.iter().filter(|p| matches!(p.role, Role::Body | Role::Small | Role::Hose(_))).collect();
        let signals = &mut self.signals;
        self.moving = std::thread::scope(|scope| {
            let seen = &seen;
            let look = |(place, item, what, area)| {
                let area = cross(area, whole);
                if is_empty(area) {
                    return None;
                }
                let same = known.iter().position(|m: &Moving| m.item == item && m.area == area);
                let same = same.filter(|_| is_empty(cross(area, changed))).map(|n| {
                    let m = known.swap_remove(n);
                    (m.seen, m.turns)
                });
                let work = if same.is_none() { Some(scope.spawn(move || seen(place, area))) } else { None };
                Some((item, what, area, same, work))
            };
            let looks: Vec<_> = moving.into_iter().filter_map(look).collect();
            signals.aim(changed, |x, y| over.iter().any(|p| p.covers(x, y) > 90));
            let done =
                |(item, what, area, same, work): (_, _, _, Option<(Vec<u8>, _)>, Option<ScopedJoinHandle<_>>)| {
                    let (seen, turns) = same.or_else(|| Some((work?.join().ok()?, Default::default())))?;
                    Some(Moving { item, what, area, seen, turns })
                };
            looks.into_iter().filter_map(done).collect()
        });
        self.spread();
    }

    /// The rectangles of what moves.
    fn spread(&mut self) {
        let area = |m: &Moving| match (&m.what, &self.glow) {
            // An open eye turns only in the middle of the screen.
            (What::Lid, Some(glow)) => cross(m.area, glow.at(self.fit.origin)),
            _ => m.area,
        };
        let mut areas: Vec<Area> = self.moving.iter().map(area).collect();
        areas.extend(self.moved);
        areas.extend(self.signals.area().map(|a| cross(a, self.whole())).filter(|a| !is_empty(*a)));
        self.overlays = merge(areas);
    }

    fn draw_moving(&self, view: &mut View) {
        if self.motion {
            self.signals.draw(view);
        }
        for m in &self.moving {
            let within = cross(view.area, m.area);
            if is_empty(within) {
                continue;
            }
            if let (What::Strip, Some(strip)) = (&m.what, &self.strip) {
                let corners = self.corners(STRIP, true, strip.now, [0.0; 3]);
                view.paint(&strip.lit, self.fit.origin, within, |x, y| {
                    (m.seen(x, y) * cover(inside(&corners, x as f32 + 0.5, y as f32 + 0.5))) >> 8
                });
                continue;
            }
            // The board alone has no parts.
            let blank = Item::new(0, "", 0.0, 0.0, 0.0);
            let i = self.items.get(m.item).unwrap_or(&blank);
            match m.what {
                What::Fan(fan, at) => {
                    let (frame, blur) = i.turned();
                    let power = cover(self.fan_power(m, fan));
                    match m.turns[frame].as_ref().filter(|t| t.blur == blur && t.power == power) {
                        Some(turn) => turn.lay(view),
                        None => self.paint_fan(view, m, fan, at, (frame, blur)),
                    }
                }
                What::Eye(corners) => {
                    if let Some(look) = &self.look {
                        // Where the light tells of optimizations, the eye only grows dim.
                        let least = if self.levels.is_some() { 0.3 } else { 0.0 };
                        let k = cover(least + (1.0 - least) * self.power("cpu", m.item));
                        look.shine(view, within, corners, |x, y| (m.seen(x, y) * k) >> 8);
                    }
                }
                What::Lid => {
                    if let Some(glow) = &self.glow {
                        let turned = (self.time - self.came) / Glow::lasts(&self.eye, self.time);
                        let was = self.was.as_ref().filter(|w| !w.wide).map(|w| (w, cover(turned) as i32));
                        glow.lay(view, self.fit.origin, self.still.as_deref(), was, |x, y| m.seen(x, y));
                    }
                }
                What::Hose(n) => {
                    if let Some(line) = self.hoses.lines.get(n) {
                        let scene = (self.fit.origin, self.fit.unit);
                        self.water.draw_hose(view, within, (line, n), scene, |x, y| share(m.seen(x, y)));
                    }
                }
                What::Tank => {
                    let scene = (self.fit.origin, self.fit.unit);
                    let both = ["tank_top", "tank_wet"].map(|n| [self.layers.get(n), self.off.get(n)]);
                    let light = (both, self.power("tank", m.item));
                    self.water.draw_tank(view, within, light, scene, |x, y| share(m.seen(x, y)));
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
                What::Lamp(_) | What::Strip => {}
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
        let pieces = self.pieces();
        let on = |p: &&Piece| p.alpha > 0.5 && p.covers(x, y) > 60;
        let p = pieces.iter().rev().filter(|p| p.item.is_some()).find(on)?;
        let i = &self.items[p.item?];
        let gpu = i.gpu.filter(|_| self.across(origin(&self.fit, shift(i)), x, y) > GPU_SIDE);
        Some(gpu.unwrap_or(i.device))
    }

    /// The board itself is at this point, not a part on it.
    pub fn on_board(&self, x: i32, y: i32) -> bool {
        self.pieces().iter().any(|p| p.role == Role::Board && p.covers(x, y) > 60)
    }

    /// How far along x a point of a notebook's cooler is; `at` — the origin of its picture.
    fn across(&self, at: [i32; 2], x: i32, y: i32) -> f32 {
        let [x, y] = [x - at[0], y - at[1]].map(|v| (v as f32 + 0.5) / self.fit.unit);
        (x / 0.707_106_77 + (y + 0.57 * 0.816_496_6) / 0.408_248_3) / 2.0
    }

    /// The part with colours of its own at a point, and whether it is its light there.
    pub fn hit_part(&self, x: i32, y: i32, dyes: &Dyes) -> Option<(usize, bool)> {
        let pieces = self.pieces();
        let on = |p: &&Piece| p.role != Role::Ground && p.alpha > 0.5 && p.covers(x, y) > 60;
        let p = pieces.iter().rev().find(on)?;
        let layer = self.layer_of(p);
        let [part, right] = parts_of(layer);
        let part = right.filter(|_| self.across(p.at, x, y) > GPU_SIDE).or(part)?;
        let at = |dx: f32| {
            let q = iso(dx, 0.0, 0.0).map(|v| (v * self.fit.unit).round() as i32);
            (x - p.at[0] - q[0], y - p.at[1] - q[1])
        };
        let (name, fans): (_, &[f32]) = match (p.role, p.item) {
            (Role::Radiator, _) => ("fan_rad", &RAD_FANS),
            (Role::Body, Some(n)) if self.laptop => self.items[n].fans(),
            _ => ("", &[]),
        };
        let fan = |dx: &f32| {
            let (x, y) = at(*dx);
            self.layers.get(&format!("{name}_s0")).alpha(x, y) > 60
        };
        let (u, v) = at(0.0);
        let fans = fans.iter().any(fan);
        // A hose is nothing but its water.
        let water = matches!(p.role, Role::Hose(_));
        Some((part, fans || water || (p.role != Role::Small && dyes.shines(layer, u, v))))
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

/// The picture with `power` of its light.
pub fn lit<'a>(on: &'a Sprite, off: &'a Sprite, power: f32) -> std::borrow::Cow<'a, Sprite> {
    use std::borrow::Cow;
    let k = cover(power);
    if k == FULL || off.px.len() != on.px.len() {
        return Cow::Borrowed(on);
    }
    let mix = |p: u8, q: u8| ((u32::from(p) * k + u32::from(q) * (FULL - k)) >> 8) as u8;
    let px = on.px.iter().zip(&off.px).map(|(p, q)| [0, 1, 2, 3].map(|i| mix(p[i], q[i]))).collect();
    Cow::Owned(Sprite { px, ..*on })
}

/// How far the line around a part and its glow reach, pixels of the file.
const EDGE: f32 = 10.0;

/// A bright line with a soft glow around a part.
fn outline(body: &Sprite, unit: f32, color: [u8; 3]) -> Sprite {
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
    let [r, g, b] = color.map(f32::from);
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
        let fit = fit(&items, laptop, [500, 300], [400, 300], 26.0);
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

    impl Rig {
        fn picture(&mut self) -> Vec<[u8; 3]> {
            let mut px = Vec::new();
            self.draw(&mut px);
            px
        }
    }

    /// The maps for "my" and for "note", unpacked once.
    fn dyes(r: &Rig) -> &'static Dyes {
        static DYES: [std::sync::OnceLock<Dyes>; 2] = [std::sync::OnceLock::new(), std::sync::OnceLock::new()];
        DYES[usize::from(r.laptop)].get_or_init(|| Dyes::load(layer_names(&r.items, r.laptop), r.fit.unit))
    }

    fn settle(r: &mut Rig) {
        for _ in 0..150 {
            r.step(0.033);
            r.picture();
        }
        assert!(!r.step(0.0), "stands still");
    }

    #[test]
    fn every_pc_fits_with_all_its_layers() {
        for kit in ["my", "gpus", "disks", "igpu", "note", "note2"] {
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
                for p in r.pieces().iter().filter(|p| p.role == Role::Body) {
                    let a = p.area();
                    assert!(a[1] >= -1 && a[0] >= -1 && a[2] <= 401, "{kit}: {a:?}");
                }
            }
        }
    }

    /// The kept pictures of the fans are the ones drawn afresh, at any point of a turn, at any speed, and
    /// after a part has been chosen and put back.
    #[test]
    fn a_kept_turn_looks_like_a_new_one() {
        let mut r = rig("my", true);
        settle(&mut r);
        for (chosen, fan) in [(None, 0.2), (None, 0.5), (Some(1), 0.5), (None, 0.9)] {
            r.set_loads(vec![Load { level: 0.4, fan, busy: 30.0 }; r.devices.len()]);
            r.choose(chosen);
            let mut kept = 0;
            for _ in 0..70 {
                r.step(0.033);
                let shown = r.picture();
                kept += r.moving.iter().flat_map(|m| &m.turns).flatten().count();
                r.moving.iter_mut().for_each(|m| m.turns = Default::default());
                assert!(r.picture() == shown, "{chosen:?} {fan}");
            }
            assert!(kept > 0);
        }
    }

    /// Between two full pictures only the overlays change.
    #[test]
    fn overlays_hold_everything_that_moves() {
        for kit in ["my", "disks", "note", "note2"] {
            let mut r = rig(kit, true);
            r.set_loads(vec![Load { level: 0.8, fan: 0.6, busy: 90.0 }; r.devices.len()]);
            r.choose(Some(0));
            settle(&mut r);
            let before = r.picture();
            (0..5).for_each(|_| assert!(!r.step(0.033)));
            let after = r.picture();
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

    /// A part taken out stops: no light, no turning, no level. Put back, it works again.
    #[test]
    fn a_part_taken_out_goes_out_and_comes_back() {
        for (kit, n) in [("my", 0), ("my", 1), ("my", 2), ("note", 0)] {
            let mut r = rig(kit, true);
            r.set_off(Arc::new(crate::livepc::dye::dark(
                layer_names(&r.items, r.laptop),
                r.fit.unit,
                &Default::default(),
            )));
            r.set_loads(vec![Load { level: 0.8, fan: 0.6, busy: 40.0 }; r.devices.len()]);
            settle(&mut r);
            let own = |r: &Rig| r.items.iter().filter(|i| i.device == n).map(|i| (i.power, i.spin)).collect::<Vec<_>>();
            assert!(own(&r).iter().all(|(power, _)| *power == 1.0), "{kit} {n}");
            let turns = own(&r)[0].1;
            r.choose(Some(n));
            settle(&mut r);
            assert!(own(&r).iter().all(|(power, spin)| *power == 0.0 && *spin < 0.05), "{kit} {n}: {:?}", own(&r));
            let rates = r.rates();
            if n == 0 {
                assert_eq!((rates.ram, rates.power), (0.0, 0.0), "nothing runs without the processor");
            }
            r.choose(None);
            settle(&mut r);
            let back = own(&r)[0];
            assert!(back.0 == 1.0 && back.1 > turns * 0.9, "{kit} {n}: {back:?}");
        }
    }

    #[test]
    fn a_click_finds_the_part_under_it() {
        for kit in ["my", "note"] {
            let mut r = rig(kit, true);
            settle(&mut r);
            // The chips of a notebook are under the cooler, and it is theirs.
            let chip = |p: &Piece| p.item.is_some_and(|n| matches!(r.items[n].layer, "lcpu" | "lgpu"));
            for p in r.pieces().iter().filter(|p| p.role == Role::Body && !chip(p)) {
                let mut hits = vec![0; r.devices.len()];
                let a = p.area();
                for (x, y) in (a[1]..a[3]).flat_map(|y| (a[0]..a[2]).map(move |x| (x, y))) {
                    if p.covers(x, y) > 200 {
                        r.hit(x, y).into_iter().for_each(|d| hits[d] += 1);
                    }
                }
                let item = &r.items[p.item.expect("a part")];
                for d in [Some(item.device), item.gpu].into_iter().flatten() {
                    assert!(hits[d] * 3 > hits.iter().sum::<i32>(), "{} {d}: {hits:?}", item.layer);
                }
            }
            assert_eq!(r.hit(1, 1), None);
            assert_eq!(r.hit(-5, 900), None);
        }
    }

    #[test]
    fn without_motion_the_model_is_complete_and_still() {
        let mut r = rig("disks", false);
        r.choose(Some(1));
        assert!(r.step(0.0));
        let first = r.picture();
        assert!(!r.step(1.0));
        assert!(first == r.picture());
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
        assert!(new.items.iter().zip(&r.items).all(|(a, b)| (a.taken - b.taken).abs() < 0.05 && a.shown == 1.0));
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
        assert!(r.restless() && r.fit.origin[0] < alone, "on its way");
        settle(&mut r);
        let moved = r.fit.origin[0] - alone;
        assert_eq!(moved, r.fit.beside - r.fit.alone);
        assert!(moved < -30);
        // The pulses and the fans moved with it.
        assert_eq!(r.overlays().len(), free.len());
        assert!(r.overlays().iter().all(|a| a[2] <= 401));
    }

    /// While a part is on its way, the picture with the overlays is what a whole new one would be.
    #[test]
    fn a_part_on_its_way_is_redrawn_where_it_moves() {
        for kit in ["my", "gpus", "disks", "note", "note2"] {
            let mut r = rig(kit, true);
            r.make_room(true);
            settle(&mut r);
            for d in 0..r.devices.len() {
                r.choose(Some(d));
                r.step(0.0);
                let mut shown = r.picture();
                for _ in 0..40 {
                    if r.step(0.033) {
                        shown = r.picture();
                        continue;
                    }
                    let mut now = shown.clone();
                    for area in r.overlays().to_vec() {
                        let mut px = vec![[0; 3]; size(area) as usize];
                        r.draw_overlay(area, &mut px);
                        let width = (area[2] - area[0]) as usize;
                        for (y, row) in (area[1]..area[3]).zip(px.chunks_exact(width)) {
                            let from = (y * 500 + area[0]) as usize;
                            now[from..from + width].copy_from_slice(row);
                        }
                    }
                    let moved = r.moved;
                    r.stale = true;
                    let whole = r.picture();
                    assert!(now == whole, "{kit}: device {d}, {moved:?}");
                    shown = whole;
                }
            }
        }
    }

    /// First the screws, then what they hold, then the part itself; and all of it backwards.
    #[test]
    fn a_part_is_unscrewed_before_it_rises() {
        for (layer, up) in [("cpu", CPU_UP), ("gpu", 3.2), ("nvme", 2.6), ("lnvme", 2.3)] {
            let pose = |taken: f32| Item { taken, ..Item::new(0, layer, 0.0, 0.0, up) }.pose();
            let (rest, half, out) = (pose(0.0), pose(0.45), pose(1.0));
            assert_eq!((rest.body, rest.screw, rest.lift, rest.open), ([0.0; 3], 0.0, 0.0, 0.0), "{layer}");
            assert!(half.screw == 1.0 && half.lift > 0.4 && half.body[2] == 0.0, "{layer}");
            assert!((out.body[2] - up).abs() < 0.001, "{layer}");
            // The screw of a notebook's disk lies on the board.
            assert_eq!((out.open, out.tilt), if layer == "lnvme" { (0.0, 1.0) } else { (1.0, 0.0) }, "{layer}");
        }
    }

    #[test]
    fn the_eye_and_the_score_show_on_the_model() {
        let mut r = rig("my", true);
        r.set_eye("tide");
        settle(&mut r);
        let plain = r.picture();
        r.set_score(Some((98, 0)));
        assert!(r.step(0.0) && r.picture() != plain, "digits");
        let before = r.look.as_ref().map(|l| l.eye.data().to_vec());
        r.set_eye("dawn");
        r.step(0.0);
        assert!(r.look.as_ref().map(|l| l.eye.data().to_vec()) != before);
    }

    #[test]
    fn a_click_tells_the_light_from_the_body() {
        for kit in ["my", "note"] {
            let mut r = rig(kit, true);
            settle(&mut r);
            let dyes = dyes(&r);
            let mut found = std::collections::HashSet::new();
            for (x, y) in (0..300).step_by(4).flat_map(|y| (0..500).step_by(4).map(move |x| (x, y))) {
                found.extend(r.hit_part(x, y, dyes));
            }
            for part in 0..4 {
                let both = found.contains(&(part, false)) && found.contains(&(part, true));
                assert!(both, "{kit} {part}: {found:?}");
            }
            assert_eq!(r.hit_part(1, 1, dyes), None);
        }
    }

    #[test]
    fn the_part_in_new_colours_is_lined_and_the_model_repainted() {
        for (kit, hoses) in [("my", 2), ("note", 0)] {
            let mut r = rig(kit, true);
            settle(&mut r);
            let plain = r.picture();
            for part in 0..4 {
                r.light_part(Some(part));
                assert!(r.step(0.0) && r.picture() != plain, "{kit} {part}");
            }
            r.light_part(None);
            r.dye(Arc::new(dyes(&r).layers(&crate::livepc::dye::snow(), None)));
            assert!(r.step(0.0), "drawn again");
            settle(&mut r);
            assert_eq!(r.hoses.sprites.len(), hoses);
        }
    }

    /// A model that goes on from the launch screen's one has its eye at once: it does not open anew.
    #[test]
    fn the_eye_goes_on_open() {
        let [mut shown, mut home] = [(); 2].map(|_| rig("my", true));
        for r in [&mut shown, &mut home] {
            r.set_eye("tide");
        }
        home.step(0.0);
        let eye = |r: &Rig| r.look.as_ref().map(|l| l.eye.data().to_vec());
        let shut = eye(&home);
        shown.settle(3.0);
        shown.step(0.0);
        home.go_on(&shown);
        home.step(0.0);
        assert!(eye(&home) != shut);
        assert!(eye(&home) == eye(&shown));
    }

    #[test]
    fn rectangles_are_joined_down_to_three() {
        let apart = vec![[0, 0, 10, 10], [100, 0, 110, 10], [0, 100, 10, 110]];
        assert_eq!(merge(apart.clone()).len(), 3);
        assert_eq!(merge([apart, vec![[12, 0, 22, 10]]].concat()).len(), 3);
        assert_eq!(merge(vec![[0, 0, 10, 10], [2, 2, 5, 5]]), [[0, 0, 10, 10]]);
    }
}
