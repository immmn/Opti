//! The six designs from docs/design/eye-variants/eyes.js.
//! Opti and unknown ids return None so the caller can use the original Slint eye.

mod sign;
#[cfg(test)]
mod tests;
pub mod waves;

pub use sign::{icon, sign};
use std::sync::{Mutex, OnceLock};
use tiny_skia::{
    Color, FillRule, GradientStop, LinearGradient, Paint, Path, PathBuilder, PathSegment, Pixmap, PixmapPaint, Point,
    RadialGradient, Rect, Shader, SpreadMode, Stroke, Transform,
};

// The text files hold the gradients and seeded vector paths exported from eyes.js.
// Each shape lists its layer, local transform, paint, opacity, stroke width and path.
const ART: [&str; 6] = [
    include_str!("flower.txt"),
    include_str!("tide.txt"),
    include_str!("dawn.txt"),
    include_str!("eclipse.txt"),
    include_str!("wings.txt"),
    include_str!("shutter.txt"),
];

fn index(id: &str) -> Option<usize> {
    opti_core::settings::EYES[1..].iter().position(|&name| name == id)
}

/// Opening progress (0..1), seconds since the start and gaze on each axis (-1..1).
#[derive(Clone, Copy)]
pub struct State {
    pub open: f32,
    pub time: f32,
    pub gaze: (f32, f32),
}

impl Default for State {
    fn default() -> Self {
        Self { open: 1., time: 0., gaze: (0., 0.) }
    }
}

/// The eye in the middle of a picture `w` by `h` physical pixels, large enough to cover it whole.
/// The result is premultiplied RGBA.
pub fn frame(id: &str, dark: bool, w: u32, h: u32, state: State) -> Option<Pixmap> {
    let eye = Eye::new(id, dark)?;
    if w == 0 || h == 0 {
        return None;
    }
    Some(strips(w, h, |pm, top| eye.draw(pm, (top, h), state)))
}

/// The next picture of an eye that lives at one small size, on the caller's thread alone. What lies over
/// the iris of an open eye shifts by hundredths of a pixel there, so it is drawn once and kept.
pub fn frame_again(id: &str, dark: bool, w: u32, h: u32, state: State) -> Option<Pixmap> {
    type Kept = (usize, bool, Pixmap);
    static KEPT: Mutex<Option<Kept>> = Mutex::new(None);
    let eye = Eye::new(id, dark)?;
    let mut whole = Pixmap::new(w, h)?;
    eye.draw_under((&mut whole, 0., h), state);
    if opening(eye.i, state) != 1. || state.gaze != (0., 0.) {
        eye.draw_over((&mut whole, 0., h), state);
        return Some(whole);
    }
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    let same = |(i, d, p): &Kept| (*i, *d, p.width(), p.height()) == (eye.i, dark, w, h);
    if !kept.as_ref().is_some_and(same) {
        let mut over = Pixmap::new(w, h)?;
        eye.draw_over((&mut over, 0., h), state);
        *kept = Some((eye.i, dark, over));
    }
    let (.., over) = kept.as_ref()?;
    whole.draw_pixmap(0, 0, over.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
    Some(whole)
}

/// Rows of a picture that one thread draws.
fn band(w: u32, h: u32) -> u32 {
    h.div_ceil(if w < 200 { 1 } else { std::thread::available_parallelism().map_or(1, |n| n.get().min(8) as u32) })
}

/// A picture drawn in strips, one a thread: a large one takes longer than a screen refresh on one.
/// `draw` gets a strip and the row of the picture that it starts from.
fn strips(w: u32, h: u32, draw: impl Fn(&mut Pixmap, f32) + Sync) -> Pixmap {
    let mut whole = Pixmap::new(w, h).expect("not empty");
    let rows = band(w, h);
    std::thread::scope(|scope| {
        for (n, out) in (0u32..).zip(whole.data_mut().chunks_mut((w * rows * 4) as usize)) {
            let draw = &draw;
            scope.spawn(move || {
                // Lines cut by the border of a pixmap look different there, so a strip is drawn with
                // spare rows around it.
                const SPARE: u32 = 4;
                let line = w * 4;
                let mut strip = Pixmap::new(w, out.len() as u32 / line + 2 * SPARE).expect("not empty");
                draw(&mut strip, n as f32 * rows as f32 - SPARE as f32);
                let start = (SPARE * line) as usize;
                out.copy_from_slice(&strip.data()[start..start + out.len()]);
            });
        }
    });
    whole
}

fn ease(x: f32) -> f32 {
    let x = x.clamp(0., 1.);
    x * x * (3. - 2. * x)
}

pub(crate) fn opening(i: usize, state: State) -> f32 {
    // How long a lid goes down and up, and when the second of two blinks starts, seconds.
    const DOWN: f32 = 0.2;
    const UP: f32 = 0.36;
    const AGAIN: f32 = 0.64;
    let (lift, first, period) = [
        (0.39, 9.1, 10.7),
        (0.32, 7.4, 12.),
        (0.28, 6.5, 13.3),
        (0.42, 10.8, 14.6),
        (0.35, 5.9, 15.9),
        (0.46, 8.2, 17.2),
    ][i];
    let p = state.open;
    if p < 0.82 {
        return lift * ease(p / 0.35) + (1.014 - lift) * ease((p - 0.32) / 0.4) - 0.014 * ease((p - 0.72) / 0.1);
    }
    let t = state.time - first;
    if p != 1. || t < 0. {
        return 1.;
    }
    let cycle = (t / period).floor();
    let mut local = t - cycle * period;
    if local >= AGAIN && (cycle as usize + i) % 4 == 2 {
        local -= AGAIN;
    }
    if local < DOWN {
        1. - ease(local / DOWN)
    } else {
        ease((local - DOWN) / UP)
    }
}

fn color(s: &str) -> Color {
    let rgb = u32::from_str_radix(s.trim_start_matches('#'), 16).expect("eye colour");
    Color::from_rgba8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, 255)
}

fn number(s: &str) -> f32 {
    s.parse().expect("eye coordinate")
}

// Only absolute commands occur in the exported paths.
fn path(d: &str) -> Path {
    let mut builder = PathBuilder::new();
    let mut words = d.split_ascii_whitespace();
    while let Some(cmd) = words.next() {
        let mut n = || number(words.next().expect("coordinate"));
        match cmd {
            "M" => builder.move_to(n(), n()),
            "L" => builder.line_to(n(), n()),
            "Q" => builder.quad_to(n(), n(), n(), n()),
            "C" => builder.cubic_to(n(), n(), n(), n(), n(), n()),
            "Z" => builder.close(),
            _ => unreachable!("eye command {cmd}"),
        }
    }
    builder.finish().expect("eye path")
}

fn gradient(name: &str, stops: &str, shutter: bool, lift: Option<Color>) -> Paint<'static> {
    let stops = stops
        .split_ascii_whitespace()
        .map(|stop| {
            let mut fields = stop.split(':');
            let at = number(fields.next().expect("stop"));
            let mut c = color(fields.next().expect("colour"));
            if let Some(to) = lift.filter(|_| name == "ink") {
                c = lifted(c, to);
            }
            if let Some(alpha) = fields.next() {
                c.set_alpha(number(alpha));
            }
            GradientStop::new(at / 100., c)
        })
        .collect();
    let axis = match name {
        "white" => Some([0., -100., 12., 110.]),
        "ink" => Some([-220., -70., 175., 105.]),
        "vein" if shutter => Some([19., 16., 77., -23.]),
        "silk" => Some([-301., 105., 308., -82.]),
        "edge" => Some([-32., -85., 35., 103.]),
        _ => None,
    };
    let shader = if let Some([x, y, u, v]) = axis {
        LinearGradient::new(Point::from_xy(x, y), Point::from_xy(u, v), stops, SpreadMode::Pad, Transform::identity())
    } else {
        let r = match name {
            "bg" | "darkBg" => 340.,
            "halo" => 72.,
            _ => 100.,
        };
        RadialGradient::new(Point::zero(), 0., Point::zero(), r, stops, SpreadMode::Pad, Transform::identity())
    };
    Paint { shader: shader.expect("eye gradient"), ..Paint::default() }
}

/// Dark ink on a dark backdrop: the darker the colour, the closer it moves to `to`.
fn lifted(c: Color, to: Color) -> Color {
    let bright = 0.3 * c.red() + 0.59 * c.green() + 0.11 * c.blue();
    let part = (0.5 - bright).max(0.) * 1.2;
    let mix = |a: f32, b: f32| (a + (b - a) * part).clamp(0., 1.);
    Color::from_rgba(mix(c.red(), to.red()), mix(c.green(), to.green()), mix(c.blue(), to.blue()), 1.).expect("colour")
}

/// What to draw of the iris: all of it, all but the star, or the star with its halo.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    All,
    Iris,
    Star,
}

/// Cuts the opening between the lids out of a path.
fn cut(mut path: PathBuilder, top: &Path, bottom: &Path) -> Path {
    path.push_path(top);
    path.close();
    path.push_path(bottom);
    path.close();
    path.finish().expect("eye opening")
}

/// Size of the glow around the star.
const HALO: f32 = 0.59;

struct Shape {
    layer: &'static str,
    transform: Transform,
    paint: Paint<'static>,
    width: f32,
    path: Path,
    closed: Vec<Point>,
}

impl Shape {
    fn draw(&self, pm: &mut Pixmap, transform: Transform) {
        draw_path(pm, &self.path, &self.paint, self.width, transform.pre_concat(self.transform));
    }
}

fn draw_path(pm: &mut Pixmap, path: &Path, paint: &Paint, width: f32, ts: Transform) {
    if width > 0. {
        pm.stroke_path(path, paint, &Stroke { width, ..Default::default() }, ts, None);
    } else {
        pm.fill_path(path, paint, FillRule::Winding, ts, None);
    }
}

fn rest(i: usize, x: f32) -> f32 {
    match i {
        0 => 26. - 0.20 * x - 0.00082 * x * x,
        1 => 32. + 0.05 * x - 0.0012 * x * x,
        2 => 42. - 0.0009 * x * x,
        3 => 14. - 0.24 * x - 0.00036 * x * x,
        4 => 46. - 0.00164 * x * x,
        _ => 0.23 * x - 15. * (x / 65.).sin(),
    }
}

fn closed(i: usize, path: &Path) -> Vec<Point> {
    path.points().iter().map(|p| Point::from_xy(p.x, rest(i, p.x) + 0.105 * p.y)).collect()
}

fn contour(path: &Path, start: &[Point], amount: f32) -> Path {
    let mut b = PathBuilder::with_capacity(path.verbs().len(), start.len());
    let mut points = start.iter().zip(path.points()).map(|(&a, &z)| a + (z - a) * Point::from_xy(amount, amount));
    let mut next = || points.next().expect("lid point");
    for seg in path.segments() {
        match seg {
            PathSegment::MoveTo(_) => {
                let p = next();
                b.move_to(p.x, p.y);
            }
            PathSegment::LineTo(_) => {
                let p = next();
                b.line_to(p.x, p.y);
            }
            PathSegment::QuadTo(..) => {
                let (a, p) = (next(), next());
                b.quad_to(a.x, a.y, p.x, p.y);
            }
            PathSegment::CubicTo(..) => {
                let (a, c, p) = (next(), next(), next());
                b.cubic_to(a.x, a.y, c.x, c.y, p.x, p.y);
            }
            PathSegment::Close => b.close(),
        }
    }
    b.finish().expect("lid")
}

pub struct Eye {
    i: usize,
    bg: Paint<'static>,
    white: Paint<'static>,
    ink: Paint<'static>,
    iris: Vec<Shape>,
    ribbons: Vec<Shape>,
    lids: Vec<Shape>,
    front: Vec<Shape>,
    shadow: Shape,
    top: Path,
    bottom: Path,
    seam: Vec<Point>,
}

impl Eye {
    /// Only Shutter has two backgrounds. Parsed art is shared by all drawing threads.
    pub fn new(id: &str, dark: bool) -> Option<&'static Self> {
        static CACHE: [OnceLock<Eye>; 7] = [const { OnceLock::new() }; 7];
        let i = index(id)?;
        Some(CACHE[i + usize::from(i == 5 && dark)].get_or_init(|| Self::parse(i, dark, None)))
    }

    /// `lift` lightens the dark ink for a dark backdrop.
    fn parse(i: usize, dark: bool, lift: Option<Color>) -> Self {
        let (art, shadow) = ART[i].split_once("shadow ").expect("shadow");
        let mut lines = art.lines();
        let mut paints = Vec::new();
        for _ in 0..if i == 5 { 9 } else { 8 } {
            let (name, stops) = lines.next().expect("gradient").split_once(' ').expect("stops");
            paints.push((name, gradient(name, stops, i == 5, lift)));
        }
        let paint = |name: &str| {
            if name.starts_with('#') {
                Paint { shader: Shader::SolidColor(color(name)), ..Paint::default() }
            } else {
                paints.iter().find(|p| p.0 == name).expect("gradient").1.clone()
            }
        };
        let mut iris = vec![];
        let mut ribbons = vec![];
        let mut lids = vec![];
        let mut front = vec![];
        for line in lines {
            let mut fields = line.splitn(6, ' ');
            let mut field = || fields.next().expect("shape");
            let layer = field();
            let transform = match field() {
                "mirror" => Transform::from_scale(-1., 1.),
                "halo" => Transform::from_scale(HALO, HALO),
                angle => Transform::from_rotate(number(angle)),
            };
            let mut paint = paint(field());
            paint.shader.apply_opacity(number(field()));
            let width = number(field());
            let path = path(field());
            let closed = if layer == "lid" { closed(i, &path) } else { vec![] };
            let group = match layer {
                "lid" => &mut lids,
                "ribbons" => &mut ribbons,
                "front" => &mut front,
                _ => &mut iris,
            };
            group.push(Shape { layer, transform, paint, width, path, closed });
        }
        let mut lines = shadow.lines();
        let (deep, d) = lines.next().expect("shadow").split_once(' ').expect("shadow path");
        let shadow = path(d);
        let shadow = Shape {
            layer: "shadow",
            transform: Transform::identity(),
            width: 0.,
            paint: paint(deep),
            closed: closed(i, &shadow),
            path: shadow,
        };
        let top = path(lines.next().expect("upper lid"));
        let bottom = path(lines.next().expect("lower lid"));
        // Both edges meet on the same curve, including their horizontal control points.
        let seam = top.points().iter().map(|p| Point::from_xy(p.x, rest(i, p.x))).collect();
        Self {
            i,
            bg: paint(if i == 5 && dark { "darkBg" } else { "bg" }),
            white: paint("white"),
            ink: paint("ink"),
            iris,
            ribbons,
            lids,
            front,
            shadow,
            top,
            bottom,
            seam,
        }
    }

    /// Draws the part of a picture `whole.1` pixels high that starts at row `whole.0`.
    fn draw(&self, pm: &mut Pixmap, whole: (f32, u32), state: State) {
        self.draw_under((pm, whole.0, whole.1), state);
        self.draw_over((pm, whole.0, whole.1), state);
    }

    /// From the art's coordinates to the picture's, and how far the eye looks aside.
    fn place(&self, w: u32, (top, h): (f32, u32), state: State) -> (Transform, f32, f32) {
        let phase = self.phase(state);
        let x = state.gaze.0.clamp(-1., 1.) * 10. + 0.52 * (phase * 0.83).sin();
        let y = state.gaze.1.clamp(-1., 1.) * 6. + 0.33 * (phase * 1.19).sin();
        let (w, h) = (w as f32, h as f32);
        let scale = (w / 600.).max(h / 350.);
        (Transform::from_translate(w / 2., h / 2. - top).pre_scale(scale, scale), x, y)
    }

    /// The white and the iris.
    fn draw_under(&self, (pm, top, h): (&mut Pixmap, f32, u32), state: State) {
        let amount = opening(self.i, state);
        let phase = self.phase(state);
        let (base, x, y) = self.place(pm.width(), (top, h), state);
        // The white only shows through the opening.
        let white = Rect::from_xywh(-230., -120., 460., 240.).expect("white");
        pm.fill_rect(white, &self.white, base, None);
        let breath = 1. + 0.024 * phase.sin();
        let iris = base.pre_translate(x, y).pre_scale(breath, breath);
        if amount > 0. {
            group(pm, (amount * 10.).min(1.), |pm| self.draw_iris(pm, iris, state, phase, amount, Part::All));
        }
    }

    /// The shadow on the iris, the backdrop, the lids and their ornament.
    fn draw_over(&self, (pm, from, h): (&mut Pixmap, f32, u32), state: State) {
        let i = self.i;
        let amount = opening(i, state);
        let (base, x, y) = self.place(pm.width(), (from, h), state);
        let lids = base.pre_translate(x * 0.1, y * 0.34);
        let rect = Rect::from_xywh(-304., -179., 608., 358.).expect("frame");
        if amount > 0. {
            let shadow = &self.shadow;
            let mut paint = shadow.paint.clone();
            paint.shader.apply_opacity(0.21 * amount.min(1.));
            let path = contour(&shadow.path, &shadow.closed, amount);
            pm.fill_path(&path, &paint, FillRule::Winding, lids, None);
        }

        // Cut the same opening out of the backdrop and the outer lid.
        let [top, bottom] = self.edges(amount);
        let mut cover = PathBuilder::new();
        cover.push_rect(rect);
        pm.fill_path(&cut(cover, &top, &bottom), &self.bg, FillRule::EvenOdd, lids, None);
        for s in &self.ribbons {
            s.draw(pm, lids.pre_scale(1., 0.76 + 0.24 * amount));
        }
        self.draw_lids(pm, lids, amount, &top, &bottom);
        let mut ink = self.ink.clone();
        if i == 5 {
            ink.shader.apply_opacity((amount * 4.).min(1.));
        }
        draw_path(pm, &top, &ink, 3.5, lids);
        draw_path(pm, &bottom, &ink, 2.2, lids);
        for s in &self.front {
            s.draw(pm, base);
        }
    }

    fn phase(&self, state: State) -> f32 {
        state.time * (1.34 + self.i as f32 * 0.16)
    }

    /// Edges of the opening: upper and lower.
    fn edges(&self, amount: f32) -> [Path; 2] {
        [&self.top, &self.bottom].map(|path| contour(path, &self.seam, amount))
    }

    fn draw_lids(&self, pm: &mut Pixmap, ts: Transform, amount: f32, top: &Path, bottom: &Path) {
        for (j, s) in self.lids.iter().enumerate() {
            let p = contour(&s.path, &s.closed, amount);
            if j == 0 {
                let mut b = PathBuilder::new();
                b.push_path(&p);
                pm.fill_path(&cut(b, top, bottom), &s.paint, FillRule::EvenOdd, ts, None);
            } else {
                draw_path(pm, &p, &s.paint, s.width, ts.pre_concat(s.transform));
            }
        }
    }

    fn draw_iris(&self, pm: &mut Pixmap, iris: Transform, state: State, phase: f32, amount: f32, part: Part) {
        let State { time: t, open, .. } = state;
        let (twist, turn, tall) = match self.i {
            0 => (3. * (phase * 0.65).sin(), -4. * phase.sin(), 0.),
            1 => (t * 5., -t * 3., 0.),
            2 => (1.4 * phase.sin(), 0., -0.09),
            3 => (-t * 3., t * 4., 0.),
            4 => (5. * (phase * 0.7).sin(), 0., 0.18),
            _ => (0., 0., 0.),
        };
        let rays = iris.pre_rotate(twist);
        let flare = ease((open - 0.82) / 0.04) * (1. - ease((open - 0.86) / 0.14));
        let size = 0.52 + 0.48 * ease((open - 0.6) / 0.22) + 0.59 * flare + 0.04 * (phase * 2.).sin();
        let star = iris.pre_rotate(turn).pre_scale(size, size * (1. + tall * phase.sin()));
        let hinge = 11. * (1. - amount) + 3. * (t * 1.5).sin();
        let mut shapes = self.iris.iter().peekable();
        while let Some(s) = shapes.next() {
            let bright = s.layer == "star" || s.transform.sx == HALO;
            if part != Part::All && (part == Part::Star) != bright {
                continue;
            }
            match s.layer {
                "iris" => s.draw(pm, iris),
                "star" => s.draw(pm, star),
                "rays" => s.draw(pm, rays),
                "shimmer" => group(pm, 0.71 + 0.28 * (phase * 1.35).sin(), |pm| {
                    s.draw(pm, rays);
                    while let Some(next) = shapes.next_if(|s| s.layer == "shimmer") {
                        next.draw(pm, rays);
                    }
                }),
                blade => {
                    let offset = f32::from(blade.as_bytes()[5] - b'0') * std::f32::consts::FRAC_PI_4;
                    let alpha = if blade.starts_with("glint") {
                        0.08 + 0.72 * (0.5 + 0.5 * (t * 1.1 - offset).cos()).powi(6)
                    } else {
                        1.
                    };
                    let ts = iris.pre_concat(s.transform).pre_rotate_at(hinge, 78., 0.);
                    let mut paint = s.paint.clone();
                    paint.shader.apply_opacity(alpha);
                    draw_path(pm, &s.path, &paint, s.width, ts);
                }
            }
        }
    }
}

// SVG group opacity applies once where strokes overlap.
fn group(pm: &mut Pixmap, opacity: f32, draw: impl FnOnce(&mut Pixmap)) {
    if opacity == 1. {
        return draw(pm);
    }
    let mut layer = Pixmap::new(pm.width(), pm.height()).expect("same dimensions");
    draw(&mut layer);
    pm.draw_pixmap(0, 0, layer.as_ref(), &PixmapPaint { opacity, ..Default::default() }, Transform::identity(), None);
}
