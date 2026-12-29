// Жива сцена: шари з 3d/, рух за показниками, будь-який набір деталей.
const KK = 52, IMGS = {}, ISO = (x, y, z = 0) => [(x - y) * .70710678, (x + y) * .40824829 - z * .81649658];
const load3d = () => Promise.all(Object.keys(SPR).map(n => new Promise(r => { const i = IMGS[n] = new Image(); i.onload = i.onerror = r; i.src = SPRD[n]; })));
const RM = matchMedia('(prefers-reduced-motion: reduce)');

// ——— Склад ПК. Кожен пристрій — окремий запис; макет і картки будуються зі списку. ———
const cpu = (m, n) => ({ id: 'cpu', kind: 'cpu', n: 'Процесор', m, cores: n });
const ram = (sticks, gb, t = 'DDR4, 3600 МГц') => ({ id: 'ram', kind: 'ram', n: "Пам'ять", m: `${sticks * gb} ГБ ${t}`, sticks, gb, total: sticks * gb });
const gpu = (id, m, s, x = {}) => ({ id, kind: 'gpu', n: 'Відеокарта', m, s, heat: 1, ...x });
const disk = (id, bus, v, m, free, size, x = {}) => ({ id, kind: 'disk', bus, n: `Диск ${v}`, v, m, free, size, act: 1, ...x });
const PCS = {
  my: ['Ваш ПК', [cpu('Intel Core i5-12400F', 6), ram(2, 16), gpu('g1', 'NVIDIA GeForce RTX 4060', 'RTX 4060'), disk('d1', 'nvme', 'C:', 'XPG GAMMIX S70 BLADE', 330, 476), disk('d2', 'nvme', 'D:', 'XPG GAMMIX S70 BLADE', 830, 954, { act: .4 })]],
  gpus: ['Дві відеокарти', [cpu('AMD Ryzen 9 7950X', 16), ram(4, 16, 'DDR5, 6000 МГц'), gpu('g1', 'NVIDIA GeForce RTX 4090', 'RTX 4090'), gpu('g2', 'NVIDIA GeForce RTX 3060', 'RTX 3060', { heat: .35 }), disk('d1', 'nvme', 'C:', 'Samsung SSD 990 PRO', 610, 1863)]],
  disks: ['Багато дисків', [cpu('Intel Core i7-13700K', 16), ram(4, 8), gpu('g1', 'AMD Radeon RX 7800 XT', 'RX 7800 XT'), disk('d1', 'nvme', 'C:', 'WD_BLACK SN850X', 210, 931), disk('d2', 'nvme', 'D:', 'Kingston KC3000', 720, 1863, { act: .3 }), disk('d3', 'ssd', 'E:', 'Crucial MX500', 95, 465, { act: .2 }), disk('d4', 'hdd', 'F: і G:', 'Seagate BarraCuda', 1240, 3726, { act: .5 }), disk('d5', 'hdd', 'H:', 'WD Red', 3100, 7452, { act: .1 })]],
  igpu: ['Лише вбудована', [cpu('AMD Ryzen 5 8600G', 6), ram(1, 16, 'DDR5, 5200 МГц'), { ...gpu('g1', 'AMD Radeon 760M', 'Вбудована'), igpu: 1 }, disk('d1', 'ssd', 'C:', 'Kingston A400', 41, 223)]],
  note: ['Ноутбук', [cpu('Intel Core Ultra 7 155H', 16), ram(2, 16, 'DDR5, 5600 МГц'), gpu('g1', 'NVIDIA GeForce RTX 4060 Laptop', 'RTX 4060'), { ...gpu('g2', 'Intel Arc Graphics', 'Вбудована', { heat: .2 }), igpu: 1 }, disk('d1', 'nvme', 'C:', 'SK hynix PC801', 512, 953), { id: 'bat', kind: 'bat', n: 'Батарея', m: 'Літій-іонна', health: 91 }], 'lap'],
};
const KINDS = { cpu: 'Процесор', ram: "Пам'ять", gpu: 'Відеокарти', disk: 'Диски', bat: 'Батарея' };

// ——— Де стоїть пристрій: [шар, dx, dy, висота підйому]. Понад це в макеті не малюємо, лишається картка. ———
function place(devs, kit) {
  if (kit === 'lap') { // процесор і відеокарта — під спільним охолодженням, тож піднімаються разом
    const f = k => devs.find(d => d.kind === k), g = devs.find(d => d.kind === 'gpu' && !d.igpu), out = [{ d: f('cpu'), gpu: g, also: devs.filter(d => d.kind === 'gpu').map(d => d.id), s: 'lcool', dx: 0, dy: 0, up: 3 }];
    devs.filter(d => d.bus === 'nvme').slice(0, 1).forEach(d => out.push({ d, s: 'lnvme', dx: 0, dy: 0, up: 2.4 })); for (let i = 0; i < Math.min(2, f('ram').sticks); i++) out.push({ d: f('ram'), s: 'lram', dx: 0, dy: -.5 * i, z0: .4 * i, k: i, up: 2.4 + i * .5 }); out.push({ d: f('bat'), s: 'lbat', dx: 0, dy: 0, up: 2 }); return out;
  }
  const out = []; let g = 0, n = 0; const side = [];
  for (const d of devs) {
    if (d.kind === 'cpu') out.push({ d, s: 'cpu', dx: 0, dy: 0, up: 4 });
    if (d.kind === 'ram') ({ 1: [1], 2: [1, 3], 3: [0, 1, 2] }[d.sticks] || [0, 1, 2, 3]).forEach(i => out.push({ d, s: 'ram', dx: i, dy: 0, up: 3.4 }));
    if (d.kind === 'gpu' && !d.igpu && g < 2) out.push({ d, s: 'gpu', dx: 0, dy: g ? 7.6 : 0, up: g++ ? 3 : 4, two: g > 1 });
    if (d.kind === 'disk' && d.bus === 'nvme' && n < 2) out.push({ d, s: 'nvme', dx: 2 * n++, dy: 0, up: 2.6 });
    if (d.kind === 'disk' && d.bus !== 'nvme') side.push(d);
  }
  side.slice(0, 2).forEach((d, i) => out.push({ d, s: d.bus, dx: 0, dy: i ? (side[0].bus === 'hdd' ? 9.6 : 7.8) : 0, up: 2.6 }));
  const ord = { cpu: 0, ram: 1, gpu: 2, nvme: 3, ssd: 4, hdd: 4 };
  return out.sort((a, b) => (a.two ? 9 : ord[a.s]) - (b.two ? 9 : ord[b.s]) || a.dx - b.dx || a.dy - b.dy);
}

// ——— Показники. У макеті вигадані; у програмі ті самі поля прийдуть від Windows раз на секунду. ———
const MODES = { idle: { cpu: 7, gpu: 2, ram: 27, disk: .3 }, work: { cpu: 32, gpu: 14, ram: 38, disk: 24 }, game: { cpu: 61, gpu: 95, ram: 62, disk: 90 } };
class Sim {
  constructor(devs, kit = 'desk') { this.devs = devs; this.kit = kit; this.mode = 'work'; this.v = {}; this.h = {}; for (const d of devs) { this.h[d.id] = []; } for (let i = 0; i < 60; i++) this.tick(i % 23 > 17 ? 1.6 : 1); }
  tick(k = 1) {
    const m = MODES[this.mode], r = (a, b) => a + Math.random() * (b - a), to = (o, key, t, s) => o[key] = (o[key] ?? t) + (t - (o[key] ?? t)) * s;
    for (const d of this.devs) {
      const o = this.v[d.id] ||= {};
      if (d.kind === 'cpu') to(o, 'lv', Math.min(99, m.cpu * r(.7, 1.3) * k), .7);
      if (d.kind === 'ram') to(o, 'lv', m.ram + r(-.6, .6), .35);
      if (d.kind === 'gpu') { to(o, 'lv', Math.min(99, m.gpu * d.heat * r(.85, 1.08) * k), .7); to(o, 't', 30 + o.lv * .41, .08); o.rpm = o.t < 40 ? 0 : Math.round((900 + (o.t - 40) * 55) / 10) * 10; }
      if (d.kind === 'disk') { o.mb = Math.max(0, m.disk * d.act * (Math.random() < .3 ? r(1.6, 3) : r(0, .7))); o.lv = Math.min(100, o.mb / (d.bus === 'hdd' ? 1.8 : 4)); }
      if (d.kind === 'bat') o.lv = 74;
      const h = this.h[d.id]; h.push(o.lv); if (h.length > 60) h.shift();
    }
  }
}

// ——— Малювання ———
// Світні смужки рівня: [увімкнений шар, чий рівень, брусок смужки в сцені, вісь: 1 — уздовж x, -1 — уздовж y від глядача]
const BARS = { ram: [['ram_on', '', [12.44, 2.1, 2.84, 12.78, 8.1, 3.18], -1]], gpu: [['gpu_on', '', [6.4, 15.83, 2.07, 9.8, 15.93, 2.49], 1]], lram: [['lram_on', '', [4.8, 8.7, .51, 11.2, 8.94, .63], 1]], lbat: [['lbat_on', '', [1.8, 13.68, .53, 20.2, 13.94, .63], 1]], lcool: [['lcool_on', '', [7.5, 4.55, .5, 10.3, 4.81, .63], 1], ['lcool_on', 'gpu', [11.7, 4.55, .5, 14.5, 4.81, .63], 1]] };
class Rig {
  constructor(cv, w, h, sim, o = {}) { Object.assign(this, { cv, w, h, sim, o, sel: [], hov: null, t: 0, ph: {}, z: {}, vz: {}, show: {}, led: {}, arm: 0 }); cv.width = w * 2; cv.height = h * 2; this.set(sim.devs, sim.kit); }
  set(devs, kit) {
    this.kit = kit; this.items = place(devs, kit); this.items.forEach(i => i.key = i.d.id + (i.k ?? i.dx)); this.born = this.t; this.sig = new Signals(kit); this.aimed = '';
    // Вписуємо сцену в кадр
    let a = [1e9, 1e9, -1e9, -1e9]; const eat = (n, dx, dy, z = 0) => { const [x, y, w, h] = SPR[n], [ox, oy] = ISO(dx, dy, z); a = [Math.min(a[0], x / KK + ox), Math.min(a[1], y / KK + oy), Math.max(a[2], (x + w) / KK + ox), Math.max(a[3], (y + h) / KK + oy)]; };
    for (const n of kit === 'lap' ? ['lap', 'lid'] : ['board']) eat(n, 0, 0); for (const i of this.items) { eat(i.s, i.dx, i.dy); if (this.o.room) eat(i.s, i.dx, i.dy, i.up); }
    this.u = Math.min(this.w / (a[2] - a[0]), this.h * (kit === 'lap' ? .97 : 1) / (a[3] - a[1]), this.o.max || 27); this.ox = (this.w - (a[0] + a[2]) * this.u) / 2; this.oy = (this.h - (a[1] + a[3]) * this.u) / 2 + (kit === 'lap' ? this.h * .012 : 0);
  }
  // Та сама сцена на новому полотні: рух не починається спочатку
  move(cv) { this.cv = cv; cv.width = this.w * 2; cv.height = this.h * 2; this.hov = null; }
  at(x, y, z) { const [a, b] = ISO(x, y, z); return [this.ox + a * this.u, this.oy + b * this.u]; }
  img(n, dx, dy, z, al = 1, clip) {
    const nn = !isDay() && IMGS['n_' + n] ? 'n_' + n : n, i = IMGS[nn], m = SPR[nn]; if (!i || !m || al <= .004) return; const c = this.c, f = this.u / KK, [ax, ay] = this.at(dx, dy, z);
    c.globalAlpha = al; if (clip) { c.save(); c.beginPath(); clip(c); c.clip(); } c.drawImage(i, ax + m[0] * f, ay + m[1] * f, m[2] * f, m[3] * f); if (clip) c.restore(); c.globalAlpha = 1;
  }
  // Чи закриває точку екрана (в одиницях сцени) якась деталь там, де вона зараз
  covered(x, y) {
    for (const i of this.items) { const m = SPR[i.s], a = alphaMap(i.s), [ox, oy] = ISO(i.dx, i.dy, (i.z0 || 0) + (this.z[i.key] ?? 7)), sx = (x - ox) * KK - m[0] >> 2, sy = (y - oy) * KK - m[1] >> 2; if (sx >= 0 && sy >= 0 && sx < a.w && sy < a.h && a.d[sy * a.w + sx] > 90) return true; }
    if (this.items.some(i => i.two)) { const m = SPR.riser, a = alphaMap('riser'), sx = x * KK - m[0] >> 2, sy = y * KK - m[1] >> 2; if (sx >= 0 && sy >= 0 && sx < a.w && sy < a.h && a.d[sy * a.w + sx] > 90) return true; }
    return false;
  }
  isUp(i) { return this.sel.includes(i.d.id) || !!i.also?.some(id => this.sel.includes(id)) || (i.s === 'cpu' && this.sim.devs.some(d => d.igpu && this.sel.includes(d.id))); }
  bar(i, z, n, [x0, y0, z0, x1, y1, z1], ax, lv) {
    if (ax > 0) x1 = x0 + (x1 - x0) * lv; else y0 = y1 - (y1 - y0) * lv; const e = .05, P = (x, y, h) => this.at(x + i.dx, y + i.dy, h + z);
    this.img(n, i.dx, i.dy, z, 1, c => { for (const p of [[x0 - e, y1 + e, z0 - e], [x1, y1 + e, z0 - e], [x1, y0 - e, z0 - e], [x1, y0 - e, z1 + e], [x0 - e, y0 - e, z1 + e], [x0 - e, y1 + e, z1 + e]]) c.lineTo(...P(...p)); c.closePath(); });
  }
  // Світлий обвід за силуетом деталі. Малюється під нею, тож сусідні деталі його перекривають.
  rim(i, z, al) {
    if (al < .02) return; const day = isDay(), key = i.s + day, m = SPR[i.s], P = 10; let r = Rig.rims[key];
    if (!r) { const w = m[2] + P * 2, h = m[3] + P * 2, b = Object.assign(document.createElement('canvas'), { width: w, height: h }), c = b.getContext('2d'); for (const [R, o] of [[8, .08], [5, .14], [2.4, 1]]) { c.globalAlpha = o; for (let k = 0; k < 20; k++) c.drawImage(IMGS[i.s], P + Math.cos(k * .31416) * R, P + Math.sin(k * .31416) * R); } c.globalAlpha = 1; c.globalCompositeOperation = 'source-in'; c.fillStyle = day ? '#0a7fd1' : '#d9f6ff'; c.fillRect(0, 0, w, h); r = Rig.rims[key] = b; }
    const c = this.c, f = this.u / KK, [ax, ay] = this.at(i.dx, i.dy, z); c.globalAlpha = al; c.drawImage(r, ax + (m[0] - P) * f, ay + (m[1] - P) * f, r.width * f, r.height * f); c.globalAlpha = 1;
  }
  step(dt) {
    const S = this.sim.v; this.t += dt;
    for (const i of this.items) {
      const id = i.key, q = S[i.d.id], sel = this.isUp(i);
      // Пружина підйому; при появі деталь спускається на місце
      const wait = this.t - this.born < (this.items.indexOf(i) * .07 + .05), goal = sel ? i.up : 0; let z = this.z[id] ?? (this.o.quiet || RM.matches ? goal : 7), v = this.vz[id] || 0;
      if (RM.matches) z = goal; else if (!wait) for (let k = 0; k < 4; k++) { const h = Math.min(dt, .05) / 4; v += ((goal - z) * 190 - v * 19) * h; z += v * h; }
      this.z[id] = z; this.vz[id] = v; this.show[id] = Math.min(1, (this.show[id] ?? (RM.matches ? 1 : 0)) + (wait ? 0 : dt * 5));
      // Оберти: набирають і втрачають плавно
      if (i.s === 'cpu' || i.s === 'gpu' || i.s === 'lcool') { const p = this.ph[id] ||= { a: 0, w: 0 }, want = i.s === 'gpu' ? q.rpm / 3000 : .22 + Math.max(q.lv, i.gpu ? S[i.gpu.id].lv : 0) / 100 * .78; p.w += (want - p.w) * Math.min(1, dt * 1.6); p.a += (p.w < .01 || RM.matches ? 0 : 14 + p.w * 52) * dt; }
      if (i.d.kind === 'disk' && !RM.matches) { this.led[id] = Math.max(0, (this.led[id] || 0) - dt * 9); if (Math.random() < dt * Math.min(16, .3 + q.mb * .35)) this.led[id] = 1; if (i.s === 'hdd' && q.mb > 1 && Math.random() < dt * 6) this.arm = Math.random() * 3 | 0; }
    }
    const at = this.items.map(i => this.z[i.key].toFixed(2)).join(); if (at !== this.aimed) { this.aimed = at; this.sig.aim((x, y) => this.covered(x, y)); }
    // Частота сигналів — за навантаженням пристроїв, до яких ведуть доріжки
    if (RM.matches) { this.sig.live = []; this.led = {}; this.vz = {}; return; } const D = this.sim.devs, of = f => Math.max(0, ...D.filter(f).map(d => S[d.id].lv)) / 100, c = of(d => d.kind === 'cpu'), g = of(d => d.kind === 'gpu'), nv = of(d => d.bus === 'nvme'), sd = of(d => d.bus && d.bus !== 'nvme');
    this.sig.step(dt, { ram: .35 + c * 3, gpu: .25 + g * 3, nvme: .45 + nv * 3.5, side: .35 + sd * 3.5, power: .45 + (c + g) * 1.5, sys: .35 + (c + nv) * 1.1 });
  }
  draw() {
    const c = this.c = this.cv.getContext('2d'); c.setTransform(2, 0, 0, 2, 0, 0); c.clearRect(0, 0, this.w, this.h); c.imageSmoothingQuality = 'high'; const S = this.sim.v, dim = isDay() ? 1 : 1.25;
    const lap = this.kit === 'lap'; this.img(lap ? 'sh_lap' : 'sh_board', 0, 0, 0, .75 * dim); if (lap) this.img('lid', 0, 0, 0); this.img(lap ? 'lap' : 'board', 0, 0, 0); this.sig.draw(c, this.ox, this.oy, this.u);
    if (this.items.some(i => i.two)) this.img('riser', 0, 0, 0, this.show[this.items.find(i => i.two).key]);
    for (const i of this.items) { const z = Math.max(0, this.z[i.key]) / 4, a = this.show[i.key] * dim * .85, n = 'sh_' + i.s; if (i.two) this.img('sh_gpu2', 0, 0, 0, a * (1 - z * .6)); else { this.img(n, i.dx, i.dy, 0, a * Math.max(0, 1 - z)); this.img(n + '_up', i.dx, i.dy, 0, a * Math.min(1, z)); } }
    for (const i of this.items) {
      const id = i.key, z = this.z[id] + (i.z0 || 0), q = S[i.d.id], a = this.show[id], P = (x, y, h) => this.at(x + i.dx, y + i.dy, h + z), lv = q.lv / 100;
      const hot = this.hov && (i.d.id === this.hov || i.also?.includes(this.hov) || (i.s === 'cpu' && this.sim.devs.some(d => d.igpu && d.id === this.hov)));
      this.rim(i, z, a * (hot ? 1 : this.isUp(i) ? .55 : 0)); this.img(i.s, i.dx, i.dy, z, a); if (a < 1) continue;
      if (i.s === 'cpu') { const [x, y] = P(7, 5.5, 4.35), u = this.u * 3.4, e = -Math.PI / 2 + lv * Math.PI * 2; this.img('cpu_on', 0, 0, z, 1, c => { c.moveTo(x, y); for (let k = 0; k <= 48; k++) { const t = -Math.PI / 2 + (e + Math.PI / 2) * k / 48; c.lineTo(x + Math.cos(t) * u, y + Math.sin(t) * u * .5774); } c.closePath(); }); }
      for (const [n, L, b, ax] of BARS[i.s] || []) this.bar(i, z, n, b, ax, L === 'gpu' ? (i.gpu ? S[i.gpu.id].lv / 100 : 0) : lv);
      if (this.ph[id]) { const p = this.ph[id], f = ((p.a | 0) % 8 + 8) % 8, b = Math.min(1, Math.max(0, (p.w - .3) / .35)); const n = i.s === 'lcool' ? 'lap' : i.s; for (const k of { cpu: [0], gpu: [-4.55, 0, 4.55], lap: [0, 15.6] }[n]) { this.img(`fan_${n}_s${f}`, i.dx + k, i.dy, z, 1); this.img(`fan_${n}_b${f}`, i.dx + k, i.dy, z, b); } }
      if (i.s === 'hdd') { this.img('hdd_arm' + this.arm, 0, i.dy, z); if (!RM.matches) { const [x, y] = P(25.3, 4.6, .95), r = this.u * 2.7; c.save(); c.beginPath(); c.ellipse(x, y, r, r * .577, 0, 0, 7); c.ellipse(x, y, r * .3, r * .3 * .577, 0, 0, 7, true); c.clip(); c.globalAlpha = .16; c.fillStyle = '#fff'; for (const k of [0, Math.PI]) { const t = this.t * 5 + k; c.beginPath(); c.moveTo(x, y); c.lineTo(x + Math.cos(t) * r, y + Math.sin(t) * r * .577); c.lineTo(x + Math.cos(t + .35) * r, y + Math.sin(t + .35) * r * .577); c.fill(); } c.restore(); } }
      if (i.d.kind === 'disk' && this.led[id] > .02) { const [x, y] = i.s === 'lnvme' ? P(19.63, 7.6, .57) : i.s === 'nvme' ? P(16.3, 15.2, .47) : i.s === 'ssd' ? P(22.7, 8.2, .56) : P(22.9, 10.25, .45), r = this.u * .5, g = c.createRadialGradient(x, y, 0, x, y, r); g.addColorStop(0, '#fff'); g.addColorStop(.18, '#7dffb4'); g.addColorStop(1, '#3ddc8400'); c.globalAlpha = this.led[id]; c.fillStyle = g; c.fillRect(x - r, y - r, r * 2, r * 2); c.globalAlpha = 1; }
    }
  }
  // Що під курсором: перша знизу вгору непрозора точка
  hit(x, y) {
    const t = Rig.t ||= Object.assign(document.createElement('canvas'), { width: 1, height: 1 }).getContext('2d', { willReadFrequently: true });
    for (const i of [...this.items].reverse()) { if ((this.show[i.key] || 0) < .5) continue; const m = SPR[i.s], f = this.u / KK, [ax, ay] = this.at(i.dx, i.dy, this.z[i.key] + (i.z0 || 0)), sx = (x - ax) / f - m[0], sy = (y - ay) / f - m[1]; if (sx < 0 || sy < 0 || sx >= m[2] || sy >= m[3]) continue; t.clearRect(0, 0, 1, 1); t.drawImage(IMGS[i.s], sx, sy, 1, 1, 0, 0, 1, 1); if (t.getImageData(0, 0, 1, 1).data[3] > 60) return i.gpu && x > this.at(11, 3.6, this.z[i.key] + .5)[0] ? i.gpu.id : i.d.id; }
    return null;
  }
}
Rig.rims = {};
// Прозорість шару, зменшена вчетверо: за нею видно, що деталь закриває
const alphaMap = n => (alphaMap.m ||= {})[n] ||= (() => { const [, , W, H] = SPR[n], w = Math.ceil(W / 4), h = Math.ceil(H / 4), c = Object.assign(document.createElement('canvas'), { width: w, height: h }).getContext('2d'); c.drawImage(IMGS[n], 0, 0, W / 4, H / 4); const p = c.getImageData(0, 0, w, h).data, d = new Uint8Array(w * h); for (let i = 0; i < d.length; i++) d[i] = p[i * 4 + 3]; return { w, h, d }; })();
