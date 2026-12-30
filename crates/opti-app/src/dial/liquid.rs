//! What moves on the dial: the knob on its spring and the liquid. A scene fills the capsule from below,
//! and each of the three tubes starts once the liquid has come up to its mouth. Nothing here draws.

pub type Rgb = [u8; 3];

/// A stretch of one colour in a tube; the ends are parts of its length.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seg {
    pub color: Rgb,
    pub from: f32,
    pub to: f32,
}

/// A colour in a vessel up to this height; a later one lies over the earlier ones.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layer {
    pub color: Rgb,
    pub height: f32,
}

/// A tube and the vessel at its end.
#[derive(Clone, Default)]
pub struct Channel {
    pub segs: Vec<Seg>,
    pub layers: Vec<Layer>,
    /// How full the vessel is, 0–1.
    pub level: f32,
    want: f32,
    /// Closed until the liquid in the capsule reaches the mouth of the tube.
    gate: bool,
    pub slosh: f32,
    pub phase: f32,
    speed: f32,
    /// How far the liquid has run: the bubbles go with it.
    pub run: f32,
    /// The liquid of the scene has come to the vessel, or none is on its way.
    pub done: bool,
}

/// The tube from the knob and the capsule itself.
pub const CAPSULE: usize = 3;
const FULL_CAPSULE: f32 = 0.92;
/// Each tube takes this much out of the capsule.
const SHARE: f32 = 0.045;
/// The heights of the tubes' mouths in the capsule, from the top card down.
const MOUTHS: [f32; 3] = [0.74, 0.5, 0.26];

impl Channel {
    fn calm(&self) -> bool {
        if self.want == 0.0 {
            self.segs.is_empty() && self.level == 0.0
        } else {
            self.done && (self.want - self.level).abs() < 0.003 && self.layers.len() < 2
        }
    }

    fn pour(&mut self, color: Rgb) {
        self.segs.push(Seg { color, from: 0.0, to: 0.0 });
        self.done = false;
        if self.segs.len() > 4 {
            self.segs.remove(0);
        }
    }

    fn step(&mut self, dt: f32, capsule: bool) {
        self.phase += dt * (2.2 + self.slosh * 5.0);
        self.slosh *= (-dt * 1.7).exp();
        if self.want == 0.0 {
            return self.drain(dt);
        }
        if let Some(new) = self.segs.last().copied() {
            if new.to < 1.0 {
                let (most, more) = if capsule { (4.2, 20.0) } else { (2.1, 6.0) };
                self.speed = (self.speed + dt * more).min(most);
                let by = self.speed * dt;
                let last = self.segs.len() - 1;
                for (i, seg) in self.segs.iter_mut().enumerate() {
                    seg.to = (seg.to + by).min(1.0);
                    if i < last {
                        seg.from += by;
                    }
                }
                self.segs.retain(|s| s.from < 1.0);
                self.run += by;
            } else if !self.done {
                (self.done, self.speed, self.slosh) = (true, 0.0, 1.0);
                self.segs = vec![new];
                if self.layers.last().map(|l| l.color) != Some(new.color) {
                    let height = if self.layers.is_empty() { self.level } else { 0.0 };
                    self.layers.push(Layer { color: new.color, height });
                }
            }
        }
        let Some(top) = self.layers.last_mut().filter(|_| self.done) else { return };
        let (settles, rises) = if capsule { (7.0, 2.5) } else { (4.2, 1.25) };
        self.level += (self.want - self.level) * (1.0 - (-dt * settles).exp());
        top.height = (top.height + dt * rises).min(self.level);
        let top = *top;
        if self.layers.len() > 1 && top.height >= self.level - 0.004 {
            self.layers = vec![top];
        }
        if let [only] = self.layers.as_mut_slice() {
            only.height = self.level;
        }
    }

    /// First the vessel, then the tube.
    fn drain(&mut self, dt: f32) {
        (self.done, self.speed) = (true, 0.0);
        if self.level > 0.004 {
            self.level = (self.level - dt * (0.5 + self.level * 2.2)).max(0.0);
            for layer in &mut self.layers {
                layer.height = layer.height.min(self.level);
            }
            self.run -= dt * 1.4;
        } else {
            self.level = 0.0;
            self.layers.clear();
            if !self.segs.is_empty() {
                self.run -= dt * 2.6;
            }
            for seg in &mut self.segs {
                seg.to -= dt * 2.6;
            }
            self.segs.retain(|s| s.to > s.from);
        }
    }
}

#[derive(Clone)]
pub struct Liquid {
    pub channels: [Channel; 4],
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
        let mut channels: [Channel; 4] = Default::default();
        for (i, c) in channels.iter_mut().enumerate() {
            c.phase = i as f32 * 2.1;
            c.done = true;
        }
        Liquid { channels, at: 0.0, speed: 0.0, goal: 0, held: false, due: 0.0, scene: None, clock: 0.0 }
    }
}

impl Liquid {
    /// The scene that is on now and how full its three vessels have to be.
    pub fn set(&mut self, scene: Option<(usize, Rgb)>, wants: [f32; 3]) {
        let same = scene.map(|s| s.0) == self.scene;
        self.scene = scene.map(|s| s.0);
        if !same {
            let capsule = &mut self.channels[CAPSULE];
            if let Some((_, color)) = scene {
                capsule.pour(color);
            }
            capsule.want = if scene.is_some() { FULL_CAPSULE } else { 0.0 };
        }
        for (c, want) in self.channels.iter_mut().zip(wants) {
            let had = std::mem::replace(&mut c.want, want);
            match scene {
                Some((_, color)) if want > 0.0 && (!same || had == 0.0) => {
                    c.pour(color);
                    c.gate = !same;
                }
                _ if want != had => c.slosh = 1.0,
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
        self.flow(dt);
        fired
    }

    fn flow(&mut self, dt: f32) {
        let (outs, capsule) = self.channels.split_at_mut(CAPSULE);
        let capsule = &mut capsule[0];
        if self.scene.is_some() && capsule.done {
            let taken = outs.iter().filter(|c| c.want > 0.0 && c.done).count();
            let want = FULL_CAPSULE - SHARE * taken as f32;
            if want < capsule.want {
                capsule.slosh = capsule.slosh.max(0.5);
            }
            capsule.want = want;
        }
        // Without a scene everything first comes back to the capsule, then to the knob.
        if capsule.want > 0.0 || outs.iter().all(|c| c.segs.is_empty()) {
            capsule.step(dt, true);
        } else {
            capsule.phase += dt * 2.2;
        }
        for (c, mouth) in outs.iter_mut().zip(MOUTHS) {
            let new = c.segs.last().map(|s| s.color);
            let up = capsule.layers.last().is_some_and(|l| Some(l.color) == new && l.height >= mouth);
            c.gate &= c.want > 0.0 && !(capsule.done && up);
            if !c.gate {
                c.step(dt, false);
            } else if let [.., old, _] = c.segs.as_mut_slice() {
                // What was already on its way goes on.
                old.to = (old.to + dt * 1.8).min(1.0);
            }
        }
    }

    pub fn moving(&self) -> bool {
        self.busy() || self.at != self.goal as f32 || !self.channels.iter().all(Channel::calm)
    }

    /// Bubbles rise and the surface stirs while there is any liquid.
    pub fn wet(&self) -> bool {
        self.channels.iter().any(|c| !c.segs.is_empty() || !c.layers.is_empty())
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
        for (c, want) in l.channels.iter().zip(wants) {
            assert!((c.level - want).abs() < 0.01, "{} instead of {want}", c.level);
            let color = scene.filter(|_| want > 0.0).map(|i| COLORS[i]);
            assert_eq!(c.layers.last().map(|l| l.color), color);
            assert_eq!(c.segs.iter().map(|s| s.color).collect::<Vec<_>>(), Vec::from_iter(color));
        }
        assert_eq!(l.channels[CAPSULE].layers.is_empty(), scene.is_none());
    }

    #[test]
    fn a_scene_fills_the_capsule_and_then_the_vessels() {
        let mut l = Liquid::default();
        on(&mut l, Some(1));
        run(&mut l, 0.3);
        assert!(l.channels[..3].iter().all(|c| c.level == 0.0 && !c.done), "nothing has come to the cards yet");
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
        assert!(l.channels[0].done && l.channels[1].done && !l.channels[2].done);
        run(&mut l, 4.0);
        assert!((l.channels[1].level - 0.34).abs() < 0.01 && (l.channels[2].level - 0.93).abs() < 0.01);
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
