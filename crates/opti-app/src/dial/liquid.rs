//! What moves on the dial: the knob on its spring and the liquid. A scene fills the icons of the cards
//! with its colour, one a moment after another. Nothing here draws.

pub type Rgb = [u8; 3];

/// A colour in a vessel up to this height; a later one lies over the earlier ones.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layer {
    pub color: Rgb,
    pub height: f32,
}

/// The icon of a card, a glass vessel.
#[derive(Clone, Default)]
pub struct Vessel {
    pub layers: Vec<Layer>,
    /// How full it is, 0–1.
    pub level: f32,
    want: f32,
    /// The colour of a new scene and the seconds until it starts to rise.
    next: Option<(Rgb, f32)>,
    pub slosh: f32,
    pub phase: f32,
}

/// A vessel starts to fill this much after the one above it, seconds.
const AFTER: f32 = 0.09;

impl Vessel {
    /// What the scene does here is already on its way or there is nothing to wait for.
    pub fn done(&self) -> bool {
        self.next.is_none()
    }

    fn calm(&self) -> bool {
        if self.want == 0.0 {
            self.level == 0.0
        } else {
            self.done() && (self.want - self.level).abs() < 0.003 && self.layers.len() < 2
        }
    }

    fn step(&mut self, dt: f32) {
        self.phase += dt * (2.2 + self.slosh * 5.0);
        self.slosh *= (-dt * 1.7).exp();
        if self.want == 0.0 {
            self.next = None;
            return self.drain(dt);
        }
        if let Some((color, wait)) = self.next {
            if wait > dt {
                self.next = Some((color, wait - dt));
                return;
            }
            (self.next, self.slosh) = (None, 1.0);
            if self.layers.last().map(|l| l.color) != Some(color) {
                let height = if self.layers.is_empty() { self.level } else { 0.0 };
                self.layers.push(Layer { color, height });
            }
        }
        let Some(top) = self.layers.last_mut() else { return };
        self.level += (self.want - self.level) * (1.0 - (-dt * 4.2).exp());
        top.height = (top.height + dt * 1.25).min(self.level);
        let top = *top;
        if self.layers.len() > 1 && top.height >= self.level - 0.004 {
            self.layers = vec![top];
        }
        if let [only] = self.layers.as_mut_slice() {
            only.height = self.level;
        }
    }

    fn drain(&mut self, dt: f32) {
        if self.level > 0.004 {
            self.level = (self.level - dt * (0.5 + self.level * 2.2)).max(0.0);
            for layer in &mut self.layers {
                layer.height = layer.height.min(self.level);
            }
        } else {
            self.level = 0.0;
            self.layers.clear();
        }
    }
}

#[derive(Clone)]
pub struct Liquid {
    pub vessels: [Vessel; 3],
    /// Where the knob points: 0 — off, 1 — the first scene.
    pub at: f32,
    speed: f32,
    pub goal: usize,
    pub held: bool,
    /// The goal is not turned on yet: the hand may go on. Seconds.
    due: f32,
    scene: Option<usize>,
    pub clock: f32,
}

impl Default for Liquid {
    fn default() -> Self {
        let mut vessels: [Vessel; 3] = Default::default();
        for (i, v) in vessels.iter_mut().enumerate() {
            v.phase = i as f32 * 2.1;
        }
        Liquid { vessels, at: 0.0, speed: 0.0, goal: 0, held: false, due: 0.0, scene: None, clock: 0.0 }
    }
}

impl Liquid {
    /// The scene that is on now and how full its three vessels have to be.
    pub fn set(&mut self, scene: Option<(usize, Rgb)>, wants: [f32; 3]) {
        let same = scene.map(|s| s.0) == self.scene;
        self.scene = scene.map(|s| s.0);
        for (n, (v, want)) in self.vessels.iter_mut().zip(wants).enumerate() {
            let had = std::mem::replace(&mut v.want, want);
            match scene {
                Some((_, color)) if want > 0.0 && (!same || had == 0.0) => {
                    v.next = Some((color, if same { 0.0 } else { AFTER * n as f32 }));
                }
                _ if want != had => v.slosh = 1.0,
                _ => {}
            }
        }
        if !self.busy() {
            self.goal = self.scene.map_or(0, |i| i + 1);
        }
    }

    /// The hand holds the knob or has just let it go: it does not turn by itself.
    pub fn busy(&self) -> bool {
        self.held || self.due > 0.0
    }

    /// Turns the knob to a scene; `wait` — how long the hand may still go on.
    pub fn aim(&mut self, goal: usize, wait: f32) {
        (self.goal, self.due) = (goal, wait.max(f32::MIN_POSITIVE));
    }

    /// The goal that was still waiting for the hand to go on.
    pub fn hurry(&mut self) -> Option<usize> {
        (std::mem::take(&mut self.due) > 0.0).then_some(self.goal)
    }

    /// Follows the hand; past the last marks the knob gets stiff.
    pub fn drag(&mut self, to: f32, last: usize) {
        let last = last as f32;
        let stiff = |over: f32| 0.12 * (1.0 - (-over * 2.0).exp());
        self.held = true;
        self.speed = 0.0;
        self.due = 0.0;
        self.at = if to < 0.0 {
            -stiff(-to)
        } else if to > last {
            last + stiff(to - last)
        } else {
            to
        };
        self.goal = self.at.round().clamp(0.0, last) as usize;
    }

    /// Moves everything on. `true` — the hand has stopped: the goal is to be turned on.
    pub fn step(&mut self, dt: f32) -> bool {
        self.clock += dt;
        let goal = self.goal as f32;
        if !self.held {
            const STIFF: f32 = 170.0;
            let damp = 2.0 * STIFF.sqrt() * 0.92;
            self.speed += ((goal - self.at) * STIFF - self.speed * damp) * dt;
            self.at += self.speed * dt;
            if (goal - self.at).abs() < 0.0008 && self.speed.abs() < 0.004 {
                (self.at, self.speed) = (goal, 0.0);
            }
        }
        let fired = self.due > 0.0 && !self.held && self.due <= dt;
        self.due = if self.held { self.due } else { (self.due - dt).max(0.0) };
        self.vessels.iter_mut().for_each(|v| v.step(dt));
        fired
    }

    pub fn moving(&self) -> bool {
        self.busy() || self.at != self.goal as f32 || !self.vessels.iter().all(Vessel::calm)
    }

    /// The surface stirs while there is any liquid.
    pub fn wet(&self) -> bool {
        self.vessels.iter().any(|v| !v.layers.is_empty())
    }

    /// At once as it would be in the end.
    pub fn settle(&mut self) {
        self.held = false;
        self.due = 0.0;
        for _ in 0..600 {
            self.step(0.016);
        }
        self.at = self.goal as f32;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const COLORS: [Rgb; 4] = [[1, 0, 0], [0, 1, 0], [0, 0, 1], [1, 1, 0]];
    const WANTS: [[f32; 3]; 4] = [[0.93, 0.95, 0.0], [0.93, 0.64, 0.93], [0.93, 0.0, 0.93], [0.0, 0.34, 0.0]];

    fn on(l: &mut Liquid, scene: Option<usize>) {
        l.set(scene.map(|i| (i, COLORS[i])), scene.map_or([0.0; 3], |i| WANTS[i]));
    }

    fn run(l: &mut Liquid, seconds: f32) {
        for _ in 0..(seconds / 0.016) as usize {
            l.step(0.016);
        }
    }

    fn check(l: &Liquid, scene: Option<usize>) {
        assert!(!l.moving(), "still");
        let wants = scene.map_or([0.0; 3], |i| WANTS[i]);
        for (v, want) in l.vessels.iter().zip(wants) {
            assert!((v.level - want).abs() < 0.01, "{} instead of {want}", v.level);
            let color = scene.filter(|_| want > 0.0).map(|i| COLORS[i]);
            assert_eq!(v.layers.iter().map(|l| l.color).collect::<Vec<_>>(), Vec::from_iter(color));
        }
    }

    #[test]
    fn a_scene_fills_the_vessels_one_after_another() {
        let mut l = Liquid::default();
        on(&mut l, Some(1));
        run(&mut l, 0.05);
        let [a, b, c] = [0, 1, 2].map(|n| l.vessels[n].level);
        assert!(a > 0.0 && b == 0.0 && c == 0.0 && !l.vessels[2].done(), "{a} {b} {c}");
        run(&mut l, 3.0);
        check(&l, Some(1));
        on(&mut l, None);
        run(&mut l, 3.0);
        check(&l, None);
        assert!(!l.wet());
    }

    #[test]
    fn quick_changes_never_get_stuck() {
        for pause in [0.02, 0.1, 0.25, 0.5, 0.8] {
            let mut l = Liquid::default();
            for scene in [Some(0), Some(1), None, Some(2), Some(0), Some(3), Some(3), None, Some(1), Some(2)] {
                on(&mut l, scene);
                run(&mut l, pause);
            }
            run(&mut l, 4.0);
            check(&l, Some(2));
            on(&mut l, Some(0));
            on(&mut l, None);
            run(&mut l, 4.0);
            check(&l, None);
        }
    }

    #[test]
    fn a_change_inside_the_scene_moves_only_its_vessel() {
        let mut l = Liquid::default();
        on(&mut l, Some(0));
        run(&mut l, 4.0);
        l.set(Some((0, COLORS[0])), [0.93, 0.34, 0.93]);
        assert!(l.vessels[0].done() && l.vessels[1].done() && !l.vessels[2].done());
        run(&mut l, 4.0);
        assert!((l.vessels[1].level - 0.34).abs() < 0.01 && (l.vessels[2].level - 0.93).abs() < 0.01);
    }

    #[test]
    fn only_the_scene_the_hand_stopped_at_is_turned_on() {
        let mut l = Liquid::default();
        let mut fired = 0;
        for goal in 1..=3 {
            l.aim(goal, 0.3);
            (0..6).for_each(|_| fired += usize::from(l.step(0.016)));
        }
        assert_eq!(fired, 0);
        (0..60).for_each(|_| fired += usize::from(l.step(0.016)));
        assert_eq!((fired, l.goal), (1, 3));
        assert_eq!(l.hurry(), None);
        l.aim(2, 0.3);
        assert_eq!((l.hurry(), l.hurry()), (Some(2), None), "the page is left before the hand has stopped");
        l.drag(9.0, 4);
        assert!(l.at > 4.0 && l.at < 4.2 && l.goal == 4, "past the end it is stiff");
    }

    #[test]
    fn another_scene_from_outside_turns_the_knob_unless_it_is_held() {
        let mut l = Liquid::default();
        on(&mut l, Some(2));
        assert_eq!(l.goal, 3);
        l.drag(1.0, 4);
        on(&mut l, Some(3));
        assert_eq!(l.goal, 1);
    }
}
