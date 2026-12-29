// Сигнали на доріжках плати. LANES — ті самі доріжки, що надруковані в текстурі (3d/lanes.py),
// v — рядок «1/0» через кожні STEP одиниць: чи видно тут саму плату, а не роз'єм або мікросхему на ній.
const STEP = .1, FADE = .9; // за FADE одиниць до перешкоди сигнал уже згас
class Signals {
  constructor(kit) {
    this.live = []; this.rest = 0;
    this.lanes = LANES[kit].map(l => {
      const at = [0]; for (let i = 1; i < l.p.length; i++) at.push(at[i - 1] + Math.hypot(l.p[i][0] - l.p[i - 1][0], l.p[i][1] - l.p[i - 1][1]));
      const pts = [], n = l.v.length; let k = 1; for (let i = 0; i < n; i++) { const d = Math.min(i * STEP, at.at(-1)); while (k < at.length - 1 && d > at[k]) k++; const t = (d - at[k - 1]) / (at[k] - at[k - 1] || 1); pts.push(ISO(l.p[k - 1][0] + (l.p[k][0] - l.p[k - 1][0]) * t, l.p[k - 1][1] + (l.p[k][1] - l.p[k - 1][1]) * t, l.z || 0)); }
      return { g: l.g, c: l.c, pts, base: [...l.v].map(Number), now: new Float32Array(n), goal: new Float32Array(n), open: 0 };
    });
  }
  // hidden(x, y) — чи лежить у цій точці екрана якась деталь. Викликати, поки деталі рухаються.
  aim(hidden) {
    for (const l of this.lanes) {
      const n = l.pts.length, d = new Float32Array(n), F = FADE / STEP; let run = 0; l.open = 0;
      for (let i = 0; i < n; i++) d[i] = run = l.base[i] && !hidden(...l.pts[i]) ? run + 1 : 0;
      run = 0; for (let i = n - 1; i >= 0; i--) { run = d[i] ? run + 1 : 0; const t = Math.min(1, Math.min(d[i], run) / F); l.goal[i] = t * t * (3 - 2 * t); if (t > .6) l.open++; }
    }
  }
  // rate[g] — скільки сигналів на секунду дає одна доріжка групи
  step(dt, rate) {
    const k = Math.min(1, dt * 7);
    for (const l of this.lanes) {
      for (let i = 0; i < l.now.length; i++) l.now[i] = l.goal[i] < l.now[i] ? l.goal[i] : l.now[i] + (l.goal[i] - l.now[i]) * k; // гасне одразу, вертається плавно
      if (l.open > 3 && Math.random() < (rate[l.g] || 0) * dt) this.live.push({ l, s: 0, v: (5 + Math.random() * 4) / STEP, n: (1.3 + Math.random() * 1.7) / STEP, back: Math.random() < .35 });
    }
    this.live = this.live.filter(p => (p.s += p.v * dt) < p.l.pts.length + p.n);
  }
  // Риска завширшки з доріжку: хвіст тане, біля голови — ледь помітне сяйво
  draw(c, ox, oy, u) {
    if (!this.live.length) return; const day = isDay(), col = day ? ['#0077b8', '#e2570b'] : ['#7eeaff', '#ffc27a'], S = 2;
    c.save(); c.lineCap = 'butt'; const w = Math.max(.9, u * .045); if (!day) c.globalCompositeOperation = 'lighter';
    for (const { l, s, n, back } of this.live) {
      const N = l.pts.length, at = i => l.pts[back ? N - 1 - i : i], vis = i => l.now[back ? N - 1 - i : i]; c.strokeStyle = col[l.c];
      for (let i = Math.max(0, Math.ceil((s - n) / S) * S); i < Math.min(N - 1, s); i += S) { const j = Math.min(N - 1, i + S, Math.floor(s)), a = Math.max(0, 1 - (s - i) / n) ** 1.5 * Math.min(vis(i), vis(i + 1), vis(j)); if (a < .03 || j <= i) continue; const p = at(i), q = at(j); c.beginPath(); c.moveTo(ox + p[0] * u, oy + p[1] * u); c.lineTo(ox + q[0] * u, oy + q[1] * u); if (s - i < 7) { c.globalAlpha = a * .2; c.lineWidth = w * 3.2; c.stroke(); } c.globalAlpha = a; c.lineWidth = w; c.stroke(); }
    }
    c.restore();
  }
}
