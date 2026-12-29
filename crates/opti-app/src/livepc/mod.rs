//! The live Home: a 3D model of this very PC, its fans, levels and pulses driven by the readings.
//!
//! `sensors` finds the devices and measures them (the thread of `home`), `rig` draws the model,
//! `page` joins both with the window.

mod colors;
mod dye;
mod hose;
mod layers;
mod lid;
mod page;
mod rig;
mod screen;
mod sensors;
mod signals;
pub mod splash;
mod view;
mod water;

pub use page::{connect, drawn, fill, follow_eye, forget, rest, shown};
pub use sensors::{Measured, Part, Sensors};

use opti_win::hardware::{Bus, Modules};

/// The colour theme with the live Home (`data/themes.json`). The model is drawn for its light mode
/// only so far; its dark mode shows the usual Home.
pub const THEME: &str = "pc";

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Cpu {
        name: String,
        threads: usize,
    },
    Ram {
        total: u64,
        modules: Modules,
    },
    Gpu {
        name: String,
        integrated: bool,
    },
    Disk {
        bus: Bus,
        model: String,
        letters: Vec<char>,
        /// Windows is on it.
        system: bool,
    },
    Battery,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Device {
    /// Stays the same while the program runs.
    pub id: String,
    pub kind: Kind,
}

/// What the model shows of a device.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Load {
    /// 0–1.
    pub level: f32,
    /// Fan speed, 0–1.
    pub fan: f32,
    /// Reading and writing, MB per second.
    pub busy: f32,
}

/// Made-up PCs for snapshots (`OPTI_SCREENSHOT_PC`) and tests: the devices and whether it is a notebook.
pub fn sample(kit: &str) -> Option<(Vec<Device>, bool)> {
    let device = |id: &str, kind| Device { id: id.into(), kind };
    let cpu = |name: &str, threads| device("cpu", Kind::Cpu { name: name.into(), threads });
    let ram = |count, gb: u64, kind: &str, speed| {
        let modules = Modules { count, kind: kind.into(), speed };
        device("ram", Kind::Ram { total: (count as u64 * gb) << 30, modules })
    };
    let gpu = |id: &str, name: &str, integrated| device(id, Kind::Gpu { name: name.into(), integrated });
    let disk = |n: usize, bus, model: &str, letters: &str| {
        let letters: Vec<char> = letters.chars().collect();
        let system = letters.contains(&'C');
        device(&format!("disk{n}"), Kind::Disk { bus, model: model.into(), letters, system })
    };
    let devices = match kit {
        "my" => vec![
            cpu("Intel Core i5-12400F", 12),
            ram(2, 16, "DDR4", 3600),
            gpu("g1", "NVIDIA GeForce RTX 4060", false),
            disk(0, Bus::Nvme, "XPG GAMMIX S70 BLADE", "C"),
            disk(1, Bus::Nvme, "XPG GAMMIX S70 BLADE", "D"),
        ],
        "gpus" => vec![
            cpu("AMD Ryzen 9 7950X", 32),
            ram(4, 16, "DDR5", 6000),
            gpu("g1", "NVIDIA GeForce RTX 4090", false),
            gpu("g2", "NVIDIA GeForce RTX 3060", false),
            disk(0, Bus::Nvme, "Samsung SSD 990 PRO", "C"),
        ],
        "disks" => vec![
            cpu("Intel Core i7-13700K", 24),
            ram(4, 8, "DDR4", 3200),
            gpu("g1", "AMD Radeon RX 7800 XT", false),
            disk(0, Bus::Nvme, "WD_BLACK SN850X", "C"),
            disk(1, Bus::Nvme, "Kingston KC3000", "D"),
            disk(2, Bus::Ssd, "Crucial MX500", "E"),
            disk(3, Bus::Hdd, "Seagate BarraCuda", "FG"),
            disk(4, Bus::Hdd, "WD Red", "H"),
        ],
        "igpu" => vec![
            cpu("AMD Ryzen 5 8600G", 12),
            ram(1, 16, "DDR5", 5200),
            gpu("g1", "AMD Radeon 760M", true),
            disk(0, Bus::Ssd, "Kingston A400", "C"),
        ],
        "note" => vec![
            cpu("Intel Core Ultra 7 155H", 22),
            ram(2, 16, "DDR5", 5600),
            gpu("g1", "NVIDIA GeForce RTX 4060 Laptop GPU", false),
            gpu("g2", "Intel Arc Graphics", true),
            disk(0, Bus::Nvme, "SK hynix PC801", "C"),
            device("battery", Kind::Battery),
        ],
        "note2" => vec![
            cpu("AMD Ryzen 7 8845HS", 16),
            ram(1, 16, "DDR5", 5600),
            gpu("g1", "AMD Radeon 780M", true),
            disk(0, Bus::Nvme, "Samsung SSD 990 PRO", "C"),
            disk(1, Bus::Nvme, "WD_BLACK SN850X", "D"),
            device("battery", Kind::Battery),
        ],
        _ => return None,
    };
    Some((devices, kit.starts_with("note")))
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn pc(kit: &str) -> (Vec<Device>, bool) {
        sample(kit).expect("a known PC")
    }
}
