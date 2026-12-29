//! Проба: скільки коштує рух на Головній у програмному рендерері Slint.
//! `pc-probe [--mode empty|static|fan|signals|both|split|tight] [--load idle|work|game] [--fps 30] [--secs 10] [--shot файл.ppm]`

mod scene;
mod signals;

use scene::{Canvas, Scene, View};
use signals::{Area, Signals};
use slint::{ComponentHandle, Image, Rgb8Pixel, SharedPixelBuffer, Timer, TimerMode};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

slint::slint! {
    export component Probe inherits Window {
        in property <image> sky; in property <image> scene; in property <image> fan;
        in property <length> fx; in property <length> fy; in property <length> fw; in property <length> fh;
        in property <bool> split;
        // Економний варіант: рухомий прямокутник (фізичні пікселі вікна) і тло лише довкола нього
        in property <bool> tight; in property <int> x0; in property <int> y0; in property <int> x1; in property <int> y1;
        in property <int> ww; in property <int> wh; in property <int> ox; in property <int> oy;
        title: "Opti: проба"; width: 1120px; height: 752px;
        if !tight: Image { width: 100%; height: 100%; source: sky; }
        if !tight: Image { x: 84px; y: 62px; width: 732px; height: 564px; source: scene; }
        if tight: Image { x: 0; y: 0; width: ww * 1phx; height: y0 * 1phx; source: sky; source-clip-width: ww; source-clip-height: y0; }
        if tight: Image { x: 0; y: y1 * 1phx; width: ww * 1phx; height: (wh - y1) * 1phx; source: sky; source-clip-y: y1; source-clip-width: ww; source-clip-height: wh - y1; }
        if tight: Image { x: 0; y: y0 * 1phx; width: x0 * 1phx; height: (y1 - y0) * 1phx; source: sky; source-clip-y: y0; source-clip-width: x0; source-clip-height: y1 - y0; }
        if tight: Image { x: x1 * 1phx; y: y0 * 1phx; width: (ww - x1) * 1phx; height: (y1 - y0) * 1phx; source: sky; source-clip-x: x1; source-clip-y: y0; source-clip-width: ww - x1; source-clip-height: y1 - y0; }
        if tight: Image { x: x0 * 1phx; y: y0 * 1phx; width: (x1 - x0) * 1phx; height: (y1 - y0) * 1phx; source: scene; source-clip-x: x0 - ox; source-clip-y: y0 - oy; source-clip-width: x1 - x0; source-clip-height: y1 - y0; }
        if split: Image { x: 84px + fx; y: 62px + fy; width: fw; height: fh; source: fan; }
    }
}

/// Кадр і що в ньому намальовано поверх нерухомої картинки. Їх два: один показує Slint, другий
/// готуємо, тож копіювати всю картинку щокадру не треба.
struct Frame {
    buf: SharedPixelBuffer<Rgb8Pixel>,
    touched: Vec<Area>,
}

impl Frame {
    fn new(c: &Canvas) -> Frame {
        Frame { buf: SharedPixelBuffer::clone_from_slice(c.px.as_flattened(), c.w as u32, c.h as u32), touched: Vec::new() }
    }
    fn view(&mut self) -> View<'_> {
        let (w, h) = (self.buf.width() as usize, self.buf.height() as usize);
        View { w, h, px: self.buf.make_mut_bytes().as_chunks_mut().0 }
    }
}

fn buffer(c: &Canvas, a: Area) -> Image {
    let (w, h) = (a[2] - a[0], a[3] - a[1]);
    let mut b = SharedPixelBuffer::<Rgb8Pixel>::new(w as u32, h as u32);
    let out = b.make_mut_bytes();
    for y in 0..h {
        out[y * w * 3..][..w * 3].copy_from_slice(c.px[(y + a[1]) * c.w + a[0]..][..w].as_flattened());
    }
    Image::from_rgb8(b)
}

fn restore(c: &mut View, base: &Canvas, areas: &mut Vec<Area>) {
    for a in areas.drain(..) {
        for y in a[1]..a[3] {
            let r = y * c.w + a[0]..y * c.w + a[2];
            c.px[r.clone()].copy_from_slice(&base.px[r]);
        }
    }
}

#[repr(C)]
#[derive(Default)]
struct Memory { cb: u32, faults: u32, peak: usize, set: usize, a: usize, b: usize, c: usize, d: usize, page: usize, peak_page: usize, private: usize }
#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentProcess() -> isize;
    fn GetCurrentThread() -> isize;
    fn QueryProcessCycleTime(p: isize, cycles: *mut u64) -> i32;
    fn QueryThreadCycleTime(t: isize, cycles: *mut u64) -> i32;
    fn K32GetProcessMemoryInfo(p: isize, m: *mut Memory, cb: u32) -> i32;
}

/// Процесорний час програми, мс. За тактами, а не за `GetProcessTimes`: той рахує кроками по 15,6 мс
/// і збігається з тактом анімації, тож помиляється вдвічі.
fn cpu_ms() -> f64 {
    static PER_MS: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
    let per_ms = PER_MS.get_or_init(|| {
        let cycles = || {
            let mut c = 0;
            // SAFETY: вказівник на локальну змінну.
            unsafe { QueryThreadCycleTime(GetCurrentThread(), &mut c) };
            c
        };
        let (from, begun) = (cycles(), Instant::now());
        while begun.elapsed() < Duration::from_millis(60) {}
        (cycles() - from) as f64 / begun.elapsed().as_secs_f64() / 1000.0
    });
    let mut c = 0;
    // SAFETY: вказівник на локальну змінну.
    unsafe { QueryProcessCycleTime(GetCurrentProcess(), &mut c) };
    c as f64 / per_ms
}

fn private_mb() -> f64 {
    let mut m = Memory { cb: size_of::<Memory>() as u32, ..Default::default() };
    // SAFETY: структура за розміром і полями — PROCESS_MEMORY_COUNTERS_EX.
    unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut m, m.cb) };
    m.private as f64 / 1e6
}

fn main() -> Result<(), slint::PlatformError> {
    let args: Vec<String> = std::env::args().collect();
    let arg = |n: &str, d: &str| args.iter().position(|a| a == n).and_then(|i| args.get(i + 1)).cloned().unwrap_or(d.into());
    let (mode, load) = (arg("--mode", "both"), arg("--load", "game"));
    let fps: f32 = arg("--fps", "30").parse().unwrap_or(30.0);
    let secs: f64 = arg("--secs", "0").parse().unwrap_or(0.0);
    let shot = arg("--shot", "");

    // Проба не забирає фокус у того, хто працює за компʼютером
    slint::BackendSelector::new()
        .renderer_name("software".into())
        .with_winit_window_attributes_hook(|a| a.with_active(false))
        .select()?;
    let ui = Probe::new()?;
    let scale = arg("--scale", "0").parse::<f32>().ok().filter(|s| *s > 0.0).unwrap_or(ui.window().scale_factor());

    if mode == "empty" {
        // Точка відліку для памʼяті: те саме вікно без жодної картинки
        ui.show()?;
        Timer::single_shot(Duration::from_secs(3), || {
            println!("empty: память {:4.1} МБ", private_mb());
            let _ = slint::quit_event_loop();
        });
        return slint::run_event_loop();
    }
    cpu_ms();
    let begun = Instant::now();
    let json: serde_json::Value = serde_json::from_str(include_str!("../assets/scene.json")).expect("scene.json");
    let scene = Rc::new(Scene::new(&json["sprites"], scale));
    let mut sig = Signals::new(&json["lanes"], &scene);
    let prepared = begun.elapsed();

    let whole = |c: &Canvas| [0, 0, c.w, c.h];
    ui.set_sky(buffer(&scene.sky, whole(&scene.sky)));
    ui.set_scene(buffer(&scene.base, whole(&scene.base)));
    let f = &scene.fan[0];
    let hub: Area = [f.x as usize, f.y as usize, f.x as usize + f.w, f.y as usize + f.h];
    let tight = mode == "tight";
    let split = mode == "split" || mode == "fan" || tight;
    ui.set_split(split);
    if tight {
        // Нерухома сцена — вже в тлі
        let (ox, oy) = ((84.0 * scale).round() as usize, (62.0 * scale).round() as usize);
        let mut whole_sky = Canvas { w: scene.sky.w, h: scene.sky.h, px: scene.sky.px.clone() };
        for y in 0..scene.base.h {
            whole_sky.px[(y + oy) * scene.sky.w + ox..][..scene.base.w].copy_from_slice(&scene.base.px[y * scene.base.w..][..scene.base.w]);
        }
        let a = sig.area(scene.base.w, scene.base.h);
        eprintln!("рухома частина {}×{} із {}×{}", a[2] - a[0], a[3] - a[1], scene.base.w, scene.base.h);
        ui.set_sky(buffer(&whole_sky, whole(&whole_sky)));
        for (set, v) in [(Probe::set_x0 as fn(&Probe, i32), a[0] + ox), (Probe::set_y0, a[1] + oy), (Probe::set_x1, a[2] + ox), (Probe::set_y1, a[3] + oy), (Probe::set_ww, scene.sky.w), (Probe::set_wh, scene.sky.h), (Probe::set_ox, ox), (Probe::set_oy, oy)] {
            set(&ui, v as i32);
        }
        ui.set_tight(true);
    }
    ui.set_fx(hub[0] as f32 / scale);
    ui.set_fy(hub[1] as f32 / scale);
    ui.set_fw(f.w as f32 / scale);
    ui.set_fh(f.h as f32 / scale);
    if split {
        ui.set_fan(buffer(&scene.base, hub));
    }

    // Навантаження: процесор, відеокарта, диск
    let (cpu, gpu, disk): (f32, f32, f32) = match load.as_str() { "idle" => (0.07, 0.02, 0.01), "work" => (0.32, 0.14, 0.1), _ => (0.61, 0.95, 0.3) };
    let rates = [0.35 + cpu * 3.0, 0.25 + gpu * 3.0, 0.45 + disk * 3.5, 0.35, 0.45 + (cpu + gpu) * 1.5, 0.35 + (cpu + disk) * 1.1];
    let (with_fan, with_sig) = (mode != "static" && mode != "signals", mode != "static" && mode != "fan");
    let speed = 0.22 + cpu * 0.78;
    let blur = ((speed - 0.3) / 0.35).clamp(0.0, 1.0);

    let mut frames = [Frame::new(&scene.base), Frame::new(&scene.base)];
    let mut patch = Canvas { w: scene.base.w, h: scene.base.h, px: scene.base.px.clone() };
    let (mut angle, mut last) = (0.0f32, Instant::now());
    let stats = Rc::new(RefCell::new((0u32, Duration::ZERO, 0usize)));
    let timer = Timer::default();
    let (weak, st, sc) = (ui.as_weak(), stats.clone(), scene.clone());
    if mode != "static" {
        timer.start(TimerMode::Repeated, Duration::from_secs_f32(1.0 / fps), move || {
            let Some(ui) = weak.upgrade() else { return };
            let begun = Instant::now();
            let dt = (begun - last).as_secs_f32().min(0.1);
            last = begun;
            if with_fan {
                angle += (14.0 + speed * 52.0) * dt;
            }
            let i = angle as usize % 8;
            let fan = |v: &mut View| {
                v.over(&sc.fan[i], 1.0);
                v.over(&sc.fan[8 + i], blur);
            };
            if with_sig {
                frames.swap(0, 1);
                let mut touched = std::mem::take(&mut frames[0].touched);
                let mut v = frames[0].view();
                restore(&mut v, &sc.base, &mut touched);
                sig.step(dt, &rates);
                sig.draw(&mut v, &mut touched);
                if with_fan && !split {
                    fan(&mut v);
                    touched.push(hub);
                }
                frames[0].touched = touched;
                ui.set_scene(Image::from_rgb8(frames[0].buf.clone()));
            }
            if split {
                let mut v = patch.view();
                restore(&mut v, &sc.base, &mut vec![hub]);
                fan(&mut v);
                ui.set_fan(buffer(&patch, hub));
            }
            let mut s = st.borrow_mut();
            s.0 += 1;
            s.1 += begun.elapsed();
            s.2 = s.2.max(sig.live.len());
        });
    }

    ui.window().set_position(slint::PhysicalPosition::new(40, 40));
    ui.show()?;
    let (weak, st) = (ui.as_weak(), stats.clone());
    let start = Rc::new(RefCell::new((0.0, Instant::now(), 0u32, Duration::ZERO)));
    let s2 = start.clone();
    // Перші дві секунди — запуск, їх не рахуємо
    Timer::single_shot(Duration::from_secs(2), move || {
        let s = st.borrow();
        *s2.borrow_mut() = (cpu_ms(), Instant::now(), s.0, s.1);
    });
    if secs > 0.0 {
        Timer::single_shot(Duration::from_secs_f64(2.0 + secs), move || {
            let (s, b) = (stats.borrow(), start.borrow());
            let wall = b.1.elapsed().as_secs_f64();
            let (cpu, n) = (cpu_ms() - b.0, s.0 - b.2);
            println!("{mode:8} {load:5} x{scale} ціль {fps}: {:5.2} % ядра = {:4.2} % процесора; кадрів/с {:4.1}; на кадр {:4.2} мс, з них підготовка {:4.2}; сигналів до {}; память {:4.1} МБ; запуск {} мс",
                cpu / wall / 10.0, cpu / wall / 10.0 / std::thread::available_parallelism().map_or(1, |v| v.get()) as f64,
                n as f64 / wall, cpu / n.max(1) as f64, (s.1 - b.3).as_secs_f64() * 1000.0 / n.max(1) as f64, s.2, private_mb(), prepared.as_millis());
            if let (false, Some(ui)) = (shot.is_empty(), weak.upgrade()) {
                let p = ui.window().take_snapshot().expect("знімок");
                let mut out = format!("P6\n{} {}\n255\n", p.width(), p.height()).into_bytes();
                out.extend(p.as_slice().iter().flat_map(|q| [q.r, q.g, q.b]));
                std::fs::write(&shot, out).expect("файл знімка");
            }
            let _ = slint::quit_event_loop();
        });
    }
    slint::run_event_loop()
}
