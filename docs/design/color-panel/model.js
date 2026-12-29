// Модель ПК із перефарбуванням. Кожен шар — корпус без світла (b) і сірі карти (a):
// s — сила світла, t — місце в переливі двох кольорів, e — затінення для нової фарби.
const K = 52, UNIT = .70710678;
const iso = (x, y, z = 0) => [(x - y) * UNIT * K, ((x + y) * .40824829 - z * .81649658) * K];
const calm = matchMedia('(prefers-reduced-motion: reduce)');

// ——— Кольори ———
const TO_LIN = Float32Array.from({ length: 256 }, (_, i) => (i /= 255) <= .04045 ? i / 12.92 : ((i + .055) / 1.055) ** 2.4);
const TO_S = Uint8ClampedArray.from({ length: 4097 }, (_, i) => 255 * ((i /= 4096) <= .0031308 ? i * 12.92 : 1.055 * i ** (1 / 2.4) - .055));
const rgb = h => [1, 3, 5].map(i => parseInt(h.slice(i, i + 2), 16));
const hexOf = c => '#' + c.map(v => Math.round(Math.min(255, Math.max(0, v))).toString(16).padStart(2, '0')).join('');
const linear = h => rgb(h).map(v => TO_LIN[v]);
const hsl = (h, s, l) => { const a = s * Math.min(l, 1 - l), f = n => { const k = (n + h / 30) % 12; return 255 * (l - a * Math.max(-1, Math.min(k - 3, 9 - k, 1))); }; return hexOf([f(0), f(8), f(4)]); };
const toHsl = hex => { const [r, g, b] = rgb(hex).map(v => v / 255), M = Math.max(r, g, b), m = Math.min(r, g, b), d = M - m, l = (M + m) / 2; return [d ? (60 * (M === r ? (g - b) / d : M === g ? 2 + (b - r) / d : 4 + (r - g) / d) + 360) % 360 : 0, d ? d / (1 - Math.abs(2 * l - 1)) : 0, l]; };
const toLch = c => { const [r, g, b] = c, l = Math.cbrt(.4122 * r + .5363 * g + .0515 * b), m = Math.cbrt(.2119 * r + .6807 * g + .1074 * b), s = Math.cbrt(.0883 * r + .2817 * g + .63 * b), A = 1.978 * l - 2.4286 * m + .4506 * s, B = .0259 * l + .7828 * m - .8087 * s; return [.2105 * l + .7936 * m - .0041 * s, Math.hypot(A, B), Math.atan2(B, A)]; };
const fromLch = ([L, C, h]) => { const A = C * Math.cos(h), B = C * Math.sin(h), l = (L + .3963 * A + .2158 * B) ** 3, m = (L - .1056 * A - .0639 * B) ** 3, s = (L - .0895 * A - 1.2915 * B) ** 3; return [4.0767 * l - 3.3077 * m + .231 * s, -1.2684 * l + 2.6098 * m - .3413 * s, -.0042 * l - .7034 * m + 1.7076 * s].map(v => Math.min(1, Math.max(0, v))); };
// Перелив від першого кольору до другого найкоротшим шляхом по колу відтінків: проміжні тони лишаються чистими
function blend(a, b, t) {
  const p = toLch(linear(a)), q = toLch(linear(b)); if (p[1] < .03) p[2] = q[2]; if (q[1] < .03) q[2] = p[2];
  let d = q[2] - p[2]; d -= Math.round(d / (2 * Math.PI)) * 2 * Math.PI; return fromLch([p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t, p[2] + d * t]);
}
const cssBlend = ([a, b = a]) => a === b ? a : `linear-gradient(120deg,${[0, .25, .5, .75, 1].map(t => hexOf(blend(a, b, t).map(v => TO_S[v * 4096 | 0]))).join()})`;
const AURORA = ['#38e6ff', '#ff3cc0'], AUR = ['#38e6ff', '#3f8bff', '#8a45ff', '#ff3cc0'].map(linear).map(c => c.map(v => v / Math.max(...c)));
// 128 кольорів переливу підряд, лінійні
function ramp(l, bar) {
  const out = new Float32Array(384), off = bar ? [.42, .46, .52] : [.06, .068, .08], [a, b = a] = l.c;
  for (let i = 0; i < 128; i++) {
    let t = i / 127, c; if (!l.on) c = off; else if (a === AURORA[0] && b === AURORA[1]) { const x = t * 3, n = Math.min(2, x | 0); c = AUR[n].map((v, k) => v + (AUR[n + 1][k] - v) * (x - n)); } else if (a === b) c = linear(a).map(v => v * (1 - .42 * t)); /* один колір: форму лопатей тримає світлотінь */ else c = blend(a, b, t); out.set(c, i * 3);
  }
  return out;
}

// ——— Який шар від чого залежить ———
const LIGHT = { gpu: 'gpu', gpu_bar: 'gpu', rad: 'cooler', cpu: 'cooler', tube0: 'cooler', tube1: 'cooler', ram: 'ram', ram_bar: 'ram', board: 'board', nvme: 'board' };
const BODY = { gpu: 'gpu', rad: 'cooler', cpu: 'cooler', tube0: 'cooler', tube1: 'cooler', ram: 'ram', board: 'board' };
for (let i = 0; i < 8; i++) LIGHT['fan_rad_b' + i] = 'cooler';
const SRC = {};
const canvas = (w, h) => Object.assign(document.createElement('canvas'), { width: w, height: h });
async function loadLayers() {
  const open = u => new Promise((r, x) => { const i = new Image(); i.onload = () => r(i); i.onerror = x; i.src = u; });
  const px = (i, w, h) => { const c = canvas(w, h).getContext('2d', { willReadFrequently: true }); c.drawImage(i, 0, 0); return c.getImageData(0, 0, w, h).data; };
  await Promise.all(Object.entries(LAYERS).map(async ([n, m]) => {
    const s = SRC[n] = { ...m, img: await open(m.b) }; if (!m.k) return;
    s.px = px(s.img, m.w, m.h); const a = px(await open(m.a), m.w, m.h * m.k.length);
    [...m.k].forEach((k, i) => { const o = s[k] = new Uint8Array(m.w * m.h), at = i * o.length * 4; for (let j = 0; j < o.length; j++) o[j] = a[at + j * 4]; });
  }));
}
// Фарбує один шар. look = { light: { деталь: { on, c } }, body: { деталь: колір | null } }
const SIL = '#b9c0c9';
function tint(n, look) {
  const s = SRC[n]; if (!s.k) return s.img;
  const part = LIGHT[n], bar = n.endsWith('_bar'), body = s.e && look.body[BODY[n]], cv = canvas(s.w, s.h), c = cv.getContext('2d'), out = c.createImageData(s.w, s.h), o = out.data, { px, t } = s, S = s.s, E = s.e;
  // У плати дві половини переливу: своя підсвітка й відблиск вентиляторів
  const R = new Float32Array(768); { const own = ramp(look.light[part], bar); if (n === 'board') { const f = ramp(look.light.cooler); for (let i = 0; i < 128; i++) for (let k = 0; k < 3; k++) { R[i * 3 + k] = own[Math.min(127, i / .92 | 0) * 3 + k]; R[(i + 128) * 3 + k] = f[Math.max(0, (i - 10) / .92 | 0) * 3 + k]; } } else for (let i = 0; i < 256; i++) R.set(own.subarray((i >> 1) * 3, (i >> 1) * 3 + 3), i * 3); }
  let T, spec = 0; if (body) {
    const L = linear(body), metal = body === SIL, y = .2 * L[0] + .7 * L[1] + .1 * L[2]; spec = (1 - Math.min(1, y * 1.15)) * (metal ? 1.1 : .75); T = [0, 1, 2].map(k => Float32Array.from({ length: 256 }, (_, i) => { let e = i / 255; if (metal) e = Math.min(1.05, Math.max(0, (e - .5) * 1.5 + .47)); return L[k] * e ** (2.2 * [1.05, 1, .93][k]); }));
  }
  for (let i = 0, j = 0; i < s.w * s.h; i++, j += 4) {
    if (!px[j + 3]) continue; const f = S ? (S[i] / 255) ** 2 : 0; let r = TO_LIN[px[j]], g = TO_LIN[px[j + 1]], b = TO_LIN[px[j + 2]];
    if (T && E[i] > 4) { const e = E[i], m = Math.min(1, e / 40) * (1 - f), q = 1 - m; r = r * (q + m * spec) + T[0][e] * m; g = g * (q + m * spec) + T[1][e] * m; b = b * (q + m * spec) + T[2][e] * m; }
    if (f > .0004) { const q = t[i] * 3; r += f * R[q]; g += f * R[q + 1]; b += f * R[q + 2]; }
    o[j] = TO_S[Math.min(4096, r * 4096 | 0)]; o[j + 1] = TO_S[Math.min(4096, g * 4096 | 0)]; o[j + 2] = TO_S[Math.min(4096, b * 4096 | 0)]; o[j + 3] = px[j + 3];
  }
  c.putImageData(out, 0, 0); return cv;
}
const keyOf = (n, l) => { const p = LIGHT[n]; return p ? JSON.stringify([l.light[p], n === 'board' && l.light.cooler, SRC[n].e && l.body[BODY[n]]]) : ''; };

// ——— Сцена ———
const BOX = [-636, -268, 860, 822], SCREW = [9.38, 3.4, .39], RAM_AT = [1, 3], NVME_AT = [0, 2];
const LEVEL = { gpu: [5, 16.03, 2, 11.2, 16.09, 2.3, .36], ram: [12.54, 4.45, 2.64, 12.78, 8.7, 3.15, .62] };
const bolt = (x, y, z) => ['bolt0', x - SCREW[0], y - SCREW[1], z - SCREW[2]];
// Від дальніх до ближніх: [шар, dx, dy, dz, частка рівня]
const BACK = [['sh_board'], ['rad']];
const FRONT = [['board'], ['digits'], ['sh_parts'], ['tube0'], ['tube1'], ['rail1'], bolt(4.42, 3.4, .39), bolt(4.42, 7.6, .39), ['cpu'], ['eye'], ['rail0'], bolt(9.38, 3.4, .39), bolt(9.38, 7.6, .39),
  ...[0, 1, 2, 3].flatMap(x => [['latch0_0_0', x], ...(RAM_AT.includes(x) ? [['ram', x], ['ram_bar', x, 0, 0, 'ram']] : []), ['latch0_1_0', x]]), ['gpu_latch_0'], ['gpu_post'], ['gpu'], ['gpu_bar', 0, 0, 0, 'gpu'], bolt(-.38, 11.5, 3.04), bolt(-.38, 15.1, 3.04), ...NVME_AT.flatMap(x => [['nvme', x], bolt(16.825 + x, 15.55, .38)])];
class Scene {
  constructor(cv, look, live) { Object.assign(this, { cv, look, live, made: {}, keys: {}, turn: 0, spun: 0, dirty: true }); }
  size(w, h, ratio = 1) { this.f = Math.min(w / (BOX[2] - BOX[0]), h / (BOX[3] - BOX[1])); this.x = (w - (BOX[0] + BOX[2]) * this.f) / 2; this.y = (h - (BOX[1] + BOX[3]) * this.f) / 2; this.r = ratio; for (const c of this.live ? [this.cv, this.back = canvas(1, 1), this.front = canvas(1, 1)] : [this.cv]) { c.width = Math.round(w * ratio); c.height = Math.round(h * ratio); } this.dirty = true; }
  img(n) { const k = keyOf(n, this.look); if (!this.made[n] || this.keys[n] !== k) { this.made[n] = tint(n, this.look); this.keys[n] = k; } return this.made[n]; }
  at(x, y, z) { const [a, b] = iso(x, y, z); return [this.x + a * this.f, this.y + b * this.f]; }
  put(c, [n, dx = 0, dy = 0, dz = 0, lv]) {
    if (n === 'digits') return this.digits(c); if (n === 'eye') return this.eye(c);
    const s = SRC[n], [a, b] = this.at(dx, dy, dz), f = this.f, q = s.sc || 1; c.save();
    if (lv) { // світна смужка показує рівень довжиною
      const [x0, y0, z0, x1, y1, z1, v] = LEVEL[lv], e = .1, X = lv === 'gpu' ? x0 + (x1 - x0) * v : x1 + e, Y = lv === 'gpu' ? y0 - e : y1 - (y1 - y0) * v, P = (x, y, z) => this.at(x + dx, y + dy, z); c.beginPath();
      for (const p of [[x0 - e, y1 + e, z0 - e], [X, y1 + e, z0 - e], [X, Y, z0 - e], [X, Y, z1 + e], [x0 - e, Y, z1 + e], [x0 - e, y1 + e, z1 + e]]) c.lineTo(...P(...p)); c.closePath(); c.clip();
    }
    c.drawImage(this.img(n), a + s.x * f, b + s.y * f, s.w * f * q, s.h * f * q); c.restore();
  }
  // Стан системи на платі. Цей колір — попередження, його не перефарбовують
  digits(c) {
    const SEG = [[.075, 0, .265, .075], [.265, .045, .34, .2575], [.265, .3025, .34, .515], [.075, .485, .265, .56], [0, .3025, .075, .515], [0, .045, .075, .2575], [.075, .2425, .265, .3175]];
    [0, 0x6F, 0x5B].forEach((m, k) => SEG.forEach(([a, b, d, e], n) => { const x = 17.5 + k * .52, y = .2; c.beginPath(); for (const p of [[a, b], [d, b], [d, e], [a, e]]) c.lineTo(...this.at(x + p[0], y + p[1], .272)); c.fillStyle = m >> n & 1 ? '#3dffa0' : '#262d34'; c.fill(); }));
  }
  eye(c) { // екран помпи: око вибирають на «Вигляді», тут воно умовне
    const [o, a, b] = [[6.68, 7.875, 3.727], [6.68, 3.125, 3.727], [8.773, 7.875, 1.91]].map(p => this.at(...p)); c.save(); c.transform((a[0] - o[0]) / 640, (a[1] - o[1]) / 640, (b[0] - o[0]) / 374, (b[1] - o[1]) / 374, ...o);
    c.lineWidth = 17; c.strokeStyle = '#dbe9ff'; c.lineJoin = 'round'; c.beginPath(); c.moveTo(130, 190); c.bezierCurveTo(230, 60, 410, 60, 510, 190); c.bezierCurveTo(410, 320, 230, 320, 130, 190); c.closePath(); c.stroke(); c.fillStyle = '#dbe9ff'; c.beginPath(); c.arc(320, 184, 56, 0, 7); c.fill(); c.fillStyle = '#05070b'; c.beginPath(); c.arc(320, 184, 24, 0, 7); c.fill(); c.restore();
  }
  frame(cv) { const c = cv.getContext('2d'); c.setTransform(1, 0, 0, 1, 0, 0); c.clearRect(0, 0, cv.width, cv.height); c.scale(this.r, this.r); c.imageSmoothingQuality = 'high'; return c; }
  draw() {
    if (!this.live) { const c = this.frame(this.cv); [...BACK, ...FRONT].forEach(p => this.put(c, p)); return; }
    if (this.dirty) { let c = this.frame(this.back); BACK.forEach(p => this.put(c, p)); c = this.frame(this.front); FRONT.forEach(p => this.put(c, p)); this.dirty = false; }
    const c = this.frame(this.cv), i = (this.turn | 0) % 8, spin = this.spun ? [['fan_rad_b', 5.5], ['fan_gpu_b', 4.62]] : [], flat = b => { c.save(); c.setTransform(1, 0, 0, 1, 0, 0); c.drawImage(b, 0, 0); c.restore(); };
    flat(this.back); spin.slice(0, 1).forEach(([n, d]) => [-d, 0, d].forEach(x => this.put(c, [n + i, x]))); flat(this.front); spin.slice(1).forEach(([n, d]) => [-d, 0, d].forEach(x => this.put(c, [n + i, x])));
  }
  // Що під курсором: деталь і чи це світло
  hit(x, y) {
    const X = (x - this.x) / this.f, Y = (y - this.y) / this.f; for (const [n, dx = 0, dy = 0, dz = 0] of [...BACK, ...FRONT].reverse()) {
      const s = SRC[n], part = BODY[n] || LIGHT[n]; if (!s?.px || !part) continue; const [a, b] = iso(dx, dy, dz), i = X - a - s.x | 0, j = Y - b - s.y | 0; if (i < 0 || j < 0 || i >= s.w || j >= s.h || s.px[(j * s.w + i) * 4 + 3] < 90) continue;
      let lit = false; if (s.s) for (let v = -9; v <= 9 && !lit; v += 3) for (let u = -9; u <= 9; u += 3) if ((s.s[(j + v) * s.w + i + u] || 0) > 60) { lit = true; break; } return { part, kind: lit ? 'light' : 'body' };
    }
    return null;
  }
  // Обвід деталі
  outline(cv, part) {
    const c = this.frame(cv); if (!part) return; const own = [...BACK, ...FRONT].filter(([n]) => BODY[n] === part), F = Object.create(this); const mask = canvas(cv.width, cv.height), m = F.frame(mask); own.forEach(p => F.put(m, p));
    c.setTransform(1, 0, 0, 1, 0, 0); for (let i = 0; i < 16; i++) c.drawImage(mask, Math.cos(i * .3927) * 2.6 * this.r, Math.sin(i * .3927) * 2.6 * this.r); c.globalCompositeOperation = 'source-in'; c.fillStyle = '#0a6fc0'; c.fillRect(0, 0, cv.width, cv.height); c.globalCompositeOperation = 'destination-out'; c.drawImage(mask, 0, 0); c.globalCompositeOperation = 'source-over';
  }
}
