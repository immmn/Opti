// «Ігри й сцени»: ручка й п'ять споріднених приладів. Якір: #1…#6, далі через дефіс game|work|movie|night2, night (темний вигляд), play, still.
const $ = (q, r = document) => r.querySelector(q), $$ = (q, r = document) => [...r.querySelectorAll(q)];
const ic = (n, s = 20) => `<svg class="ic" width="${s}" height="${s}" viewBox="0 0 24 24" aria-hidden="true">${IC[n]}</svg>`;
const clamp = (x, a, b) => Math.max(a, Math.min(b, x)), mix = (a, b, t) => a + (b - a) * t;
const SOUNDS = ['Не змінювати', 'Збалансований', 'Кроки', 'Кіно', 'Нічний режим', 'Музика'];
const POWER = { keep: 'Не змінювати', saver: 'Економія', balanced: 'Збалансована', high: 'Висока' };
const LEVEL = { keep: 0, saver: .34, balanced: .64, high: .95 };   // рівень рідини в блискавці показує схему живлення
const APPS = ['', 'Blender', 'VLC', 'Spotify'];
const SC = {
  game: { n: 'Гра', i: 'gamepad', s: 'Кроки', p: 'high', k: 'Ctrl Alt 1', a: '', c: '#2b86f5' },
  work: { n: 'Робота', i: 'briefcase', s: 'Збалансований', p: 'balanced', k: 'Ctrl Alt 2', a: 'Blender', c: '#12a88f' },
  movie: { n: 'Фільм', i: 'film', s: 'Кіно', p: 'balanced', k: '', a: 'VLC', c: '#f5822e' },
  night: { n: 'Ніч', i: 'moon', s: 'Нічний режим', p: 'saver', k: '', a: '', c: '#8663f0' },
};
const USUAL = { s: 'Музика', p: 'balanced' }, ORDER = ['', 'game', 'work', 'movie', 'night'], IDS = ORDER.slice(1);
const name = k => k ? SC[k].n : 'Вимкнено', icon = k => k ? SC[k].i : 'power';
const VARS = [
  ['1. Ручка', 'Виправлена ручка: рідина в кільці йде за нею, а сцена вмикається, коли ви зупинилися. Тягніть, крутіть колесом або стрілками.'],
  ['2. Важіль', 'Штовхайте важіль угору. Рідина йде трубами низом і підіймається в іконки.'],
  ['3. Вентиль', 'У кожної сцени свій бак. Поверніть вентиль, і вміст потрібного бака перетече в іконки.'],
  ['4. Приймач', 'Шкала, як у радіо: крутіть коліщатко або тягніть стрілку. Скляна трубка заповнюється до вибраної сцени.'],
  ['5. Капсули', 'Перетягніть капсулу в гніздо або натисніть її. Рідина витече в іконки, а коли виймете, повернеться.'],
  ['6. Барабан', 'Важкий барабан із назвами сцен. Тягніть, крутіть колесом або натисніть потрібну назву.'],
];
const st = { v: 0, scene: '', pos: 0, tgt: 0, vel: 0, drag: false, dark: false, now: false, mode: true, auto: true, pin: false, menu: -1 };
const still = () => document.documentElement.classList.contains('still') || matchMedia('(prefers-reduced-motion:reduce)').matches;

// ——— колір: змішування в OKLab, щоб перехід між сценами не сірів ———
const lab = h => { const [r, g, b] = [1, 3, 5].map(i => { const v = parseInt(h.slice(i, i + 2), 16) / 255; return v <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4; }), l = Math.cbrt(.4122 * r + .5363 * g + .0515 * b), m = Math.cbrt(.2119 * r + .6807 * g + .1074 * b), s = Math.cbrt(.0883 * r + .2817 * g + .63 * b); return [.2105 * l + .7936 * m - .0041 * s, 1.978 * l - 2.4286 * m + .4506 * s, .026 * l + .7828 * m - .8088 * s]; };
const LAB = Object.fromEntries(IDS.map(k => [k, lab(SC[k].c)]));
function colorAt(pos) {
  const i = clamp(Math.floor(pos), 0, 3), t = clamp(pos - i, 0, 1); if (!i) return SC.game.c;
  const [L, a, b] = LAB[ORDER[i]].map((v, k) => mix(v, LAB[ORDER[i + 1]][k], t)); return `oklab(${L.toFixed(4)} ${a.toFixed(4)} ${b.toFixed(4)})`;
}

// ——— скляні форми іконок: суцільний контур у сітці 24×24, межі рідини, входи збоку, знизу, згори ———
const SHAPE = {
  note: { d: 'M8 5.4L20.6 2.6V16.4A3.7 3.1 0 1 1 17.8 13.5V8.1L10.8 9.7V18.8A3.7 3.1 0 1 1 8 15.9Z', y: [2.6, 22], l: [3.9, 18.8], b: [7.1, 21.6], t: [14.3, 4.2] },
  bolt: { d: 'M13.2 2L4.6 13.4h6L9.6 22l9.8-12.4h-6.1z', y: [2, 22], l: [5.4, 12.8], b: [9.9, 21], t: [12.8, 2.8] },
  cube: { d: 'M12 2l8.6 4.8v10.4L12 22l-8.6-4.8V6.8z', y: [2, 22], l: [3.6, 12], b: [12, 21.6], t: [12, 2.4], more: 'M3.6 6.9L12 11.7l8.4-4.8M12 11.7v10' },
};
const OUT = ['note', 'bolt', 'cube'];

// ——— рідина ———
const chan = () => ({ segs: [], layers: [], lvl: 0, want: 0, wait: 0, slosh: 0, ph: Math.random() * 9, speed: 0, run: 0, done: true, txt: null });
let CH = [chan(), chan(), chan()], TANK = IDS.map(() => ({ f: 0, lvl: .92, slosh: 0, ph: Math.random() * 9 })), CAP = IDS.map(() => ({ d: 0, v: 0, x: 0, y: 0, hold: false, lvl: 1, slosh: 0, ph: Math.random() * 9 }));
const wants = id => { const s = SC[id]; return s ? [s.s === 'Не змінювати' ? 0 : .93, LEVEL[s.p], s.a ? .93 : 0] : [0, 0, 0]; };
function commit(id, soft) {
  if (id === st.scene && !soft) return; const was = st.scene; st.scene = id;
  const w = wants(id), lead = id && !soft ? [0, 0, .5, 0, .55, 0][st.v] : 0;
  CH.forEach((c, i) => {
    const had = c.want; c.want = w[i];
    if (w[i] && (!soft || !had)) { c.segs.push({ c: SC[id].c, a: 0, b: 0 }); c.wait = lead; c.done = false; if (c.segs.length > 4) c.segs.shift(); }
    else { if (w[i] !== had) c.slosh = 1; text(i); }
  });
  if (!was !== !id || id) head(); marks(); wake();
}
function flow(c, i, dt) {
  c.ph += dt * (2.2 + c.slosh * 5); c.slosh *= Math.exp(-dt * 1.7);
  if (c.want) {
    if (c.wait > 0) { c.wait -= dt; return; }
    const n = c.segs.at(-1);
    if (n && n.b < 1) { c.speed = Math.min(2.1, c.speed + dt * 6); const s = c.speed * dt; for (const g of c.segs) { g.b = Math.min(1, g.b + s); if (g !== n) g.a += s; } c.segs = c.segs.filter(g => g.a < 1); c.run += s; }
    else if (n && !c.done) { c.done = true; c.speed = 0; c.segs = [n]; if (c.layers.at(-1)?.c !== n.c) c.layers.push({ c: n.c, h: c.layers.length ? 0 : c.lvl }); c.slosh = 1; text(i); }
    if (c.done && c.layers.length) {
      c.lvl += (c.want - c.lvl) * (1 - Math.exp(-dt * 4.2)); const t = c.layers.at(-1); t.h = Math.min(c.lvl, t.h + dt * 1.25); if (c.layers.length > 1 && t.h >= c.lvl - .004) c.layers = [t]; if (c.layers.length === 1) t.h = c.lvl;
    }
  } else {
    c.done = true; c.speed = 0;
    if (c.lvl > .004) { c.lvl = Math.max(0, c.lvl - dt * (.5 + c.lvl * 2.2)); for (const l of c.layers) l.h = Math.min(l.h, c.lvl); c.run -= dt * 1.4; }
    else { c.lvl = 0; c.layers = []; for (const g of c.segs) g.b -= dt * 2.6; c.segs = c.segs.filter(g => g.b > g.a); if (c.segs.length) c.run -= dt * 2.6; }
  }
}
const calm = c => c.done && (!c.want ? !c.segs.length && !c.lvl : Math.abs(c.want - c.lvl) < .003 && c.layers.length < 2);
// Поверхня: дві хвилі, що гойдаються сильніше, коли рідину зрушили
function wave(top, bot, x0, x1, ph, amp) {
  let d = `M${x0} ${bot}`; const n = 14; for (let i = 0; i <= n; i++) { const x = mix(x0, x1, i / n), u = i / n * 6.283; d += `L${x.toFixed(2)} ${(top + Math.sin(u + ph) * amp + Math.sin(u * 1.7 - ph * 1.3) * amp * .45).toFixed(2)}`; } return d + `L${x1} ${bot}Z`;
}

// ——— шматки SVG ———
const tube = (d, w = 18, cls = '') => `<g class="tube ${cls}" fill="none" stroke-linecap="round"><path class="tb0" d="${d}" stroke-width="${w + 2.5}"/><path class="tb1" d="${d}" stroke-width="${w}"/><g stroke-linecap="butt">${[0, 1, 2, 3].map(() => `<path class="tl" d="${d}" stroke-width="${w - 5}"/>`).join('')}</g><path class="tb2" d="${d}" stroke-width="${w * .16}" transform="translate(${w * .16} ${w * .22})"/><path class="tb3" d="${d}" stroke-width="${w * .14}" transform="translate(${-w * .15} ${-w * .2})"/>${[2.3, 1.6, 2, 1.3].map(r => `<circle class="bub" r="${r * w / 18}"/>`).join('')}</g>`;
const vessel = (i, x, y, s) => { const h = SHAPE[OUT[i]], id = 'vs' + i; return `<g class="vessel" transform="translate(${x} ${y}) scale(${s / 24})"><clipPath id="${id}"><path d="${h.d}"/></clipPath><path class="v0" d="${h.d}"/><g clip-path="url(#${id})">${[0, 1, 2].map(() => '<path class="vl"/>').join('')}<path class="vs"/>${h.more ? `<path class="ve" d="${h.more}"/>` : ''}<path class="vh" d="${h.d}" transform="translate(.75 .75)"/></g><path class="v1" d="${h.d}"/></g>`; };
const collar = (x, y, a, s = 40) => `<image href="img/collar.webp" x="${-s / 2}" y="${-s / 2}" width="${s}" height="${s}" transform="translate(${x} ${y}) rotate(${a})"/>`;
const ent = (i, x, y, s, side) => { const e = SHAPE[OUT[i]][side]; return [x + e[0] * s / 24, y + e[1] * s / 24]; };
const S = (x0, y0, x1, y1) => { const k = (x1 - x0) * .55; return `M${x0} ${y0}C${x0 + k} ${y0} ${x1 - k} ${y1} ${x1} ${y1}`; };
// Ламана з округленими кутами
const bent = (p, r = 20) => { let d = `M${p[0]}`; for (let i = 1; i < p.length - 1; i++) { const [x, y] = p[i], to = q => { const dx = q[0] - x, dy = q[1] - y, l = Math.hypot(dx, dy), k = Math.min(r, l / 2) / l; return [x + dx * k, y + dy * k]; }; d += `L${to(p[i - 1])}Q${x} ${y} ${to(p[i + 1])}`; } return d + `L${p.at(-1)}`; };

// ——— де що стоїть: картки наслідків трьома рядками праворуч, рядком унизу або трьома стовпцями ———
const SIDE = [0, 1, 2].map(i => ({ x: 646, y: 104 + i * 160, w: 462, h: 150, vx: 676, vy: 104 + i * 160 + 26, vs: 98, tx: 156, ty: 0, e: 'l' }));
const ROW = [0, 1, 2].map(i => ({ x: 92 + i * 343, y: 438, w: 330, h: 144, vx: 92 + i * 343 + 18, vy: 438 + 27, vs: 92, tx: 130, ty: 0, e: 't' }));
const COL = [0, 1, 2].map(i => ({ x: 508 + i * 202, y: 104, w: 196, h: 366, vx: 508 + i * 202 + 25, vy: 296, vs: 146, tx: 20, ty: 22, col: 1, e: 'b' }));
const SIDE5 = SIDE.map(c => ({ ...c, x: 690, w: 418, vx: 716, tx: 146 }));
const inlet = (L, i) => ent(i, L[i].vx, L[i].vy, L[i].vs, L[i].e);
const slider = (cls, style, label, inner) => `<div class="dev ${cls}" style="${style}" role="slider" tabindex="0" aria-label="${label}" aria-valuemin="0" aria-valuemax="4" aria-valuenow="${st.tgt}" aria-valuetext="${name(st.scene)}">${inner}</div>`;
const pick = (k, x, y, cls = '') => `<button class="pos ${cls}" data-set="${k}" style="left:${x}px;top:${y}px">${ic(icon(k), 21)}<span>${name(k)}</span></button>`;

const KX = 350, KY = 366, KR = 172, KA = p => -135 + 45 * p, polar = (a, r, x = KX, y = KY) => [x + r * Math.sin(a * Math.PI / 180), y - r * Math.cos(a * Math.PI / 180)];
const LU = 478 / 25.6, LX = 96, LY = 100, LCY = LY + 239, lever = p => (p - 2) * 16;   // важіль: одиниця моделі в пікселях, кут
const VX = 600, VY = 262, TX = [170, 348, 852, 1030];
const RX = k => 168 + k * 216, RY = 216;
const DKX = 545, DKY = 339, CU = 336 / 21.8, CW = 5.29 * CU, CHH = 14 * CU, SLOT = k => [138 + k * 86, 328];
const DX = 96, DY = 124, DU = 430 / 24, DCY = DY + 215, DCX = DX + 412 / 2;
const PAGES = [
  { L: SIDE, dev: () => slider('knob', `left:${KX - 143}px;top:${KY - 143}px;width:286px;height:286px`, 'Сцена', '<img src="img/knob.webp" alt="" draggable="false"><i class="needle"></i>') + ORDER.map((k, i) => { const a = KA(i), s = Math.abs(Math.sin(a * Math.PI / 180)), [x, y] = polar(a, KR + 48 + 16 * s); return pick(k, x, y); }).join(''),
    back: () => { const a = polar(KA(0), KR), b = polar(KA(4), KR); return tube(`M${a}A${KR} ${KR} 0 0 1 ${b}`, 20, 'ring') + ORDER.map((k, i) => { const [x, y] = polar(KA(i), KR); return `<circle class="notch" cx="${x}" cy="${y}" r="4.5"/>`; }).join(''); },
    tubes: L => [74, 98, 122].map((a, i) => { const [x, y] = polar(a, 138); return S(x, y, ...inlet(L, i)); }), under: 1, cols: () => [74, 98, 122].map(a => collar(...polar(a, 150), a - 90)).join(''),
    move(p, c) { $('.needle').style.transform = `rotate(${KA(p)}deg)`; dash($('.ring'), [{ c, a: 0, b: clamp(p / 4, 0, 1) }]); },
    grab: (x, y) => { let a = Math.atan2(x - KX, KY - y) * 180 / Math.PI; if (a > 135) a -= 360; return (a + 135) / 45; } },
  { L: COL, dev: () => slider('lever', `left:${LX}px;top:${LY}px;width:${14 * LU}px;height:478px`, 'Важіль сцен', `<img src="img/plate.webp" alt="" draggable="false"><i class="shd"></i><canvas width="522" height="956"></canvas>`) + ORDER.map((k, i) => pick(k, LX + 14 * LU + 12, LCY - 16.6 * LU * Math.sin(lever(i) * Math.PI / 180), 'row')).join(''),
    tubes: L => [530, 546, 562].map((y, i) => bent([[LX + 11.4 * LU, y], [inlet(L, i)[0], y], inlet(L, i)], 24)), w: 13, cols: L => [530, 546, 562].map(y => collar(LX + 14 * LU + 2, y, 0, 21)).join(''),
    move(p) { const a = lever(clamp(p, -.05, 4.05)), f = clamp(Math.round((32 - a) / 2), 0, 32), rest = (32 - f * 2) - a; frame($('.lever canvas'), 'lever', f, 0, rest * Math.PI / 180 * 16.6 * LU * Math.cos(a * Math.PI / 180) * 2); $('.shd').style.transform = `translateY(${-13.6 * LU * Math.sin(a * Math.PI / 180)}px)`; },
    grab: (x, y) => Math.asin(clamp((LCY - y) / (16.6 * LU), -.58, .58)) * 180 / Math.PI / 16 + 2 },
  { L: ROW, dev: () => IDS.map((k, i) => `<button class="tank" data-set="${k}" style="left:${TX[i] - 74}px;top:104px"><svg viewBox="0 0 148 116" aria-hidden="true"><rect class="gls" x="11" y="25" width="126" height="67" rx="3"/><path class="tkl" fill="${SC[k].c}"/><path class="shine" d="M22 28v60M29 28v60"/></svg><img src="img/tank.webp" alt="" draggable="false"><span class="${i < 2 ? 'lf' : 'rt'}">${ic(icon(k), 18)}${name(k)}</span></button>`).join('') + slider('valve', `left:${VX - 118}px;top:${VY - 118}px;width:236px;height:236px`, 'Вентиль сцен', `<img src="img/flange.webp" alt="" draggable="false"><canvas width="472" height="472"></canvas>`) + pick('', VX, 122, 'row mid'),
    back: () => [[TX[0], 292], [TX[1], 250], [TX[2], 250], [TX[3], 292]].map(([x, y], i) => tube(bent([[x, 214], [x, y], [VX + (i < 2 ? -70 : 70), y]], 22), 16, 'in')).join(''),
    tubes: L => { const x = [566, 600, 634], y = [396, 414, 396]; return x.map((x0, i) => bent([[x0, 330], [x0, y[i]], [inlet(L, i)[0], y[i]], inlet(L, i)], 18)); }, w: 16, under: 1,
    move(p) { const a = p * 72, f = ((Math.round(a / 3) % 24) + 24) % 24; frame($('.valve canvas'), 'valve', f, (a - Math.round(a / 3) * 3) * Math.PI / 180); }, turn: 72 },
  { L: ROW, dev: () => slider('scale', `left:${RX(0) - 24}px;top:176px;width:${864 + 48}px;height:80px`, 'Шкала сцен', '<i class="hand"></i>') + `<div class="dev wheel" style="left:462px;top:264px;width:276px;height:101px" aria-hidden="true"><canvas width="552" height="202"></canvas></div>` + ORDER.map((k, i) => pick(k, RX(i), 146, 'row mid')).join(''),
    back: () => tube(`M${RX(0) - 14} ${RY}H${RX(4) + 14}`, 28, 'ring') + `<path class="ticks" d="${Array.from({ length: 41 }, (_, i) => `M${RX(i / 10)} ${i % 10 ? 238 : 236}v${i % 10 ? i % 5 ? 6 : 10 : 15}`).join('')}"/>`,
    tubes: L => { const x = [500, 600, 700], y = [398, 416, 398]; return x.map((x0, i) => bent([[x0, 380], [x0, y[i]], [inlet(L, i)[0], y[i]], inlet(L, i)], 18)); }, w: 16, cols: () => [500, 600, 700].map(x => collar(x, 378, 90, 30)).join(''),
    move(p, c) { $('.hand').style.transform = `translateX(${24 + clamp(p, -.06, 4.06) * 216}px)`; dash($('.ring'), [{ c, a: 0, b: clamp((p * 216 + 14) / 892, 0, 1) * clamp(p * 8, 0, 1) }]); const a = p * 60; frame($('.wheel canvas'), 'wheel', ((Math.round(a / .75) % 8) + 8) % 8); },
    grab: x => (x - RX(0)) / 216, turnX: 160 },
  { L: SIDE5, dev: () => `<div class="gl rack" style="left:92px;top:198px;width:350px;height:282px">${IDS.map((k, i) => `<i style="left:${SLOT(i)[0] - 92 - 32}px"></i>`).join('')}</div><img class="dock" src="img/dock.webp" alt="" style="left:${DKX - 88}px;top:${DKY - 168}px" draggable="false"><button class="b s eject" data-set="" style="left:${DKX}px;top:524px">Вийняти</button>` + IDS.map((k, i) => `<button class="cap" data-cap="${i}" aria-label="Капсула «${name(k)}»" style="width:${CW}px;height:${CHH}px"><svg viewBox="0 0 70 186" aria-hidden="true"><rect class="gls" x="5" y="32" width="60" height="122"/><path class="tkl" fill="${SC[k].c}"/><path class="shine" d="M14 36v114M20 36v114"/></svg><img src="img/capsule.webp" alt="" draggable="false"><span class="medal">${ic(icon(k), 20)}</span></button><span class="capn" style="left:${SLOT(i)[0]}px">${name(k)}</span>`).join(''),
    tubes: L => [300, 339, 378].map((y, i) => S(DKX + 72, y, ...inlet(L, i))), under: 1, cols: () => [300, 339, 378].map(y => collar(DKX + 90, y, 0, 34)).join(''), move() { } },
  { L: SIDE, dev: () => slider('drum', `left:${DX}px;top:${DY}px;width:412px;height:430px`, 'Барабан сцен', `<canvas width="824" height="860"></canvas><div class="band">${ORDER.map(k => `<button tabindex="-1" data-set="${k}">${ic(icon(k), 28)}${name(k)}</button>`).join('')}</div><i class="lens"></i>`),
    tubes: L => [296, 339, 382].map((y, i) => S(DX + 398, y, ...inlet(L, i))), under: 1, cols: () => [296, 339, 382].map(y => collar(DX + 418, y, 0, 36)).join(''),
    move(p) { const a = p * 28; frame($('.drum canvas'), 'drum', ((Math.round(a / .75) % 8) + 8) % 8); $$('.band button').forEach((b, i) => { const q = (i - p) * 28 * Math.PI / 180, vis = Math.abs(q) < 1.2; b.style.transform = `translateY(${11 * DU * Math.sin(q)}px) scaleY(${Math.max(.01, Math.cos(q))})`; b.style.opacity = vis ? clamp(1.25 - Math.abs(q) * 1.15, 0, 1) : 0; b.style.visibility = vis ? '' : 'hidden'; }); }, turnY: 94 },
];

// ——— наслідки сцени: слова міняються, коли до іконки дотекла рідина ———
const words = i => {
  const s = SC[st.scene]; if (!s) return [[USUAL.s, 'Ваш звичайний звук'], [POWER[USUAL.p], 'Ваше звичайне живлення'], ['Сцену не вибрано', 'Програма може вмикати її сама']][i];
  if (i === 0) return s.s === 'Не змінювати' || s.s === USUAL.s ? [USUAL.s, 'Звук лишається вашим'] : [s.s, `Звук замість «${USUAL.s}»`];
  if (i === 1) return s.p === 'keep' || s.p === USUAL.p ? [POWER[USUAL.p], 'Живлення лишається вашим'] : [POWER[s.p], `Живлення замість «${POWER[USUAL.p]}»`];
  return s.a ? [`Разом із ${s.a}`, 'Сцена вмикається сама'] : ['Лише вручну', s.k ? `Або клавішами ${s.k}` : 'Програму не вибрано'];
};
const ASK = ['Змінити звук', 'Змінити живлення', 'Вибрати програму'], ask = i => i === 2 && SC[st.scene]?.a ? 'Змінити програму' : ASK[i];
const body = i => { const [a, b] = words(i); return `<b>${a}</b><small>${b}</small>${st.scene ? `<button class="b s" data-ask="${i}" aria-haspopup="listbox" aria-expanded="${st.menu === i}">${ask(i)}</button>` : ''}`; };
function text(i) {
  const box = $(`.out[data-i="${i}"] .tx`); if (!box) return; const old = box.lastElementChild, html = body(i); if (old?.dataset.h === html) return;
  const focus = old?.contains(document.activeElement), n = document.createElement('div'); n.innerHTML = html; n.dataset.h = html; box.append(n); if (focus) $('button', n)?.focus({ preventScroll: true });
  if (!old) return; if (still()) return old.remove();
  old.inert = true; old.animate([{ opacity: 1 }, { opacity: 0, transform: 'translateY(-6px)' }], { duration: 200, easing: 'ease-out', fill: 'forwards' }).onfinish = () => old.remove();
  n.animate([{ opacity: 0, transform: 'translateY(8px)' }, { opacity: 1, transform: 'none' }], { duration: 380, delay: 30, easing: 'cubic-bezier(.16,1,.3,1)', fill: 'backwards' });
}
function menu(i) {
  $('.menu')?.remove(); const open = st.menu !== i && i >= 0; st.menu = open ? i : -1; $$('[data-ask]').forEach(b => b.setAttribute('aria-expanded', open && +b.dataset.ask === i)); if (!open) return;
  const s = SC[st.scene], [list, now] = [[SOUNDS.map(x => [x, x]), s.s], [Object.entries(POWER), s.p], [APPS.map(x => [x, x || 'Лише вручну']), s.a]][i], b = $(`.tx>div:last-child [data-ask="${i}"]`), w = $('#win').getBoundingClientRect(), k = w.width / 1120, r = b.getBoundingClientRect(), h = list.length * 38 + 16;
  const y = (r.bottom - w.y) / k + 6, m = document.createElement('div'); m.className = 'menu'; m.role = 'listbox'; m.setAttribute('aria-label', ask(i)); m.style.left = clamp((r.x - w.x) / k, 92, 1120 - 232) + 'px'; m.style.top = (y + h > 740 ? (r.y - w.y) / k - h - 6 : y) + 'px';
  m.innerHTML = list.map(([v, t]) => `<button role="option" data-val="${v}" aria-selected="${v === now}">${t}${v === now ? ic('check', 17) : ''}</button>`).join(''); $('#win').append(m); $('[aria-selected=true]', m).focus({ preventScroll: true });
}

// ——— вікно ———
const RAIL = ['home', 'sliders', 'gamepad', 'trash', 'cpu', 'power', 'heart', 'package'];
const sky = c => { const stop = (o, h) => `<stop offset="${o}" stop-color="#${h}"/>`; return `<svg class="sky" viewBox="0 0 1120 752" preserveAspectRatio="none" aria-hidden="true"><defs><linearGradient id="k1" x1="0" y1="0" x2="1" y2="1">${stop(0, c[0]) + stop(.55, c[1]) + stop(1, c[2])}</linearGradient><linearGradient id="k2">${stop(0, c[3]) + stop(1, c[4])}</linearGradient><linearGradient id="k3" x1="0" y1="1" x2="1" y2="0">${stop(0, c[5]) + stop(1, c[6])}</linearGradient></defs><rect width="1120" height="752" fill="url(#k1)"/><path d="M0 60C200 0 260 230 470 190S760 0 1120 40V0H0Z" fill="url(#k2)"/><path d="M0 640C220 560 420 740 700 620S1000 360 1120 330V752H0Z" fill="url(#k3)"/></svg>`; };
const tog = (id, n) => `<button class="top" role="switch" data-tog="${id}" aria-checked="${st[id]}"><h3>${n}</h3><span class="sw" aria-hidden="true"></span></button>`;
const strip = () => { const [c, t] = !st.mode ? ['', 'Вимкнено'] : st.now ? ['on', 'Зараз грає: Cyberpunk 2077'] : ['wait', 'Чекає на гру']; return `<div class="strip"><div class="gl">${tog('mode', 'Ігровий режим')}<div class="stat"><span class="dot ${c}"></span>${t}</div><div class="ft"><button class="b s">Що він робить</button></div></div><div class="gl"><div class="top"><h3>Ігри</h3><span class="mu">7</span></div><p class="mu sm">Остання: Cyberpunk 2077</p><div class="ft"><button class="b s">Список</button><button class="b s">Додати</button></div></div><div class="gl">${tog('auto', 'Звук за програмами')}<p class="mu sm">Valorant, Discord, Spotify</p><div class="ft"><button class="b s">Налаштувати</button></div></div><div class="gl">${tog('pin', 'Вікно поверх усіх')}<p class="mu sm">Закріплює активне вікно</p><div class="ft"><span class="kb"><i>Ctrl</i><i>Alt</i><i>T</i></span></div></div></div>`; };
const head = () => { const p = $('.hd p'); p.textContent = st.scene ? `«${name(st.scene)}» увімкнено. Вимкніть, і все стане як було` : 'Сцена разом перемикає звук і живлення'; };
function paint() {
  const s = EYE[st.dark ? 'dark' : 'light'], p = s.p, w = $('#win'), P = PAGES[st.v], L = P.L;
  const vars = { ink: p.text, mu: p['text-2'], raised: p.raised, hover: p.hover, inv: p.invert, 'inv-t': p['invert-text'], on: '#' + s.accent, off: `color-mix(in srgb,${p['text-3']} ${st.dark ? 45 : 55}%,transparent)`, 'off-l': p['text-3'], bgt: p['bg-text'], bgm: p['bg-text-2'], ok: p.ok, knob: st.dark ? '#10202c' : '#fff', dim: st.dark ? .62 : 1,
    g0: st.dark ? '#ffffff5c' : '#2a4a6845', g1: st.dark ? '#0d2136' : '#f2f8fc', g2: st.dark ? '#00000038' : '#12304c24', g3: st.dark ? '#ffffff70' : '#ffffffd9', solid: st.dark ? '#17293d' : '#fbfdff',
    gl: st.dark ? 'linear-gradient(150deg,#ffffff33,#ffffff12 45%,#ffffff21)' : 'linear-gradient(150deg,#ffffffd1,#ffffff8f 50%,#ffffffb8)', sh: st.dark ? 'inset 1.5px 1.5px 1px #ffffff78,inset -1px -1px 1px #ffffff3d,0 14px 34px #020c2459' : 'inset 1.5px 1.5px 1px #fff,inset -1px -1px 1px #ffffffb3,0 0 0 1px #1b45681a,0 12px 30px #1b456829' };
  for (const [k, v] of Object.entries(vars)) w.style.setProperty('--' + k, v);
  w.className = `win v${st.v + 1}${st.dark ? ' dk' : ''}`; st.menu = -1; const X = d => `<svg viewBox="0 0 12 12"><path d="${d}"/></svg>`, svg = (c, h) => `<svg class="pipes ${c}" viewBox="0 0 1120 752" aria-hidden="true">${h}</svg>`;
  const pipes = P.tubes(L).map(d => tube(d, P.w || 18, 'to')).join('') + (P.cols?.(L) || '');
  w.innerHTML = `${sky(s.sky)}<div class="gl rail" aria-hidden="true">${RAIL.map(n => `<span${n === 'gamepad' ? ' class="on"' : ''}>${ic(n)}</span>`).join('')}<span class="gap">${ic('settings')}</span><span>${ic(st.dark ? 'sun' : 'moon')}</span></div><div class="hd"><h1>Ігри й сцени</h1><p class="mu" aria-live="polite"></p></div>
  ${st.v === 3 ? '<div class="gl radio"></div>' : ''}${L.map((c, i) => `<div class="gl out${c.col ? ' col' : ''}" data-i="${i}" style="left:${c.x}px;top:${c.y}px;width:${c.w}px;height:${c.h}px;--tx:${c.tx}px;--ty:${c.ty}px"><div class="tx"></div></div>`).join('')}
  ${svg('lo', (P.back?.() || '') + pipes + L.map((c, i) => { const [x, y] = inlet(L, i); return vessel(i, c.vx, c.vy, c.vs) + collar(...{ l: [x - 7, y, 0], b: [x, y + 6, -90], t: [x, y - 6, 90] }[c.e], 24); }).join(''))}
  ${P.dev()}${strip()}<div class="gl caps" aria-hidden="true">${X('M1 6h10') + X('M1.5 1.5h9v9h-9z') + X('M1.5 1.5l9 9M10.5 1.5l-9 9')}</div>`;
  for (const g of $$('.tube', w)) { g.L = $('.tb1', g).getTotalLength(); g.P = $('.tb1', g); }
  $$('#vars button').forEach((b, i) => b.setAttribute('aria-pressed', i === st.v)); $$('#mode button').forEach(b => b.setAttribute('aria-pressed', !!b.dataset.dark === st.dark)); $$('#play button').forEach(b => b.setAttribute('aria-pressed', !!b.dataset.now === st.now)); $('#about').textContent = VARS[st.v][1];
  head(); [0, 1, 2].forEach(text); marks(); draw(0); wake();
}
const marks = () => { $$('#win [data-set]').forEach(b => { const on = b.dataset.set === ORDER[st.tgt]; b.setAttribute('aria-pressed', on); }); const d = $('[role=slider]'); if (d) { d.setAttribute('aria-valuenow', st.tgt); d.setAttribute('aria-valuetext', name(ORDER[st.tgt])); } const e = $('.eject'); if (e) e.disabled = !st.scene; $$('.cap').forEach((b, i) => b.setAttribute('aria-pressed', IDS[i] === st.scene)); };

// ——— кадри приладів з аркушів ———
const SHEET = {}; for (const [n, q] of Object.entries(FRAMES)) { const m = new Image(); m.src = `img/${n}.webp`; m.decode().then(() => { SHEET[n] = { m, ...q }; const c = $('canvas'); if (c) c.f = null; draw(0); }); }
function frame(c, n, f, turn = 0, dy = 0) {
  const s = SHEET[n], key = `${f}|${turn.toFixed(4)}|${dy.toFixed(1)}`; if (!s || !c || c.f === key) return; c.f = key; const g = c.getContext('2d'), w = c.width, h = c.height; g.clearRect(0, 0, w, h); g.save(); g.translate(w / 2, h / 2 + dy); g.rotate(turn);
  g.drawImage(s.m, f % s.cols * s.w, Math.floor(f / s.cols) * s.h, s.w, s.h, -w / 2, -h / 2, w, h); g.restore();
}
// Рідина в трубці: відрізки кольорів уздовж шляху
function dash(g, segs, run = 0) {
  if (!g) return; const L = g.L; $$('.tl', g).forEach((e, i) => { const s = segs[i]; if (!s || s.b - s.a < .001) { if (e.vis !== 0) { e.style.display = 'none'; e.vis = 0; } return; } if (e.vis !== 1) { e.style.display = ''; e.vis = 1; } e.setAttribute('stroke-dasharray', `0 ${(s.a * L).toFixed(1)} ${((s.b - s.a) * L).toFixed(1)} ${2 * L}`); if (e.c !== s.c) e.style.stroke = e.c = s.c; });
  const end = segs.length ? Math.max(...segs.map(s => s.b)) : 0; $$('.bub', g).forEach((b, i) => { const t = (((i * .27 + .1 + run) % 1) + 1) % 1, on = t < end - .02; b.style.opacity = on ? .75 * Math.min(1, t * 8, (end - t) * 8) : 0; if (on) { const p = g.P.getPointAtLength(t * L), o = (i % 2 ? 1 : -1) * 2; b.setAttribute('cx', p.x + o); b.setAttribute('cy', p.y + o); } });
}
let clock = 0;
function draw(dt) {
  clock += dt; const P = PAGES[st.v], c = colorAt(st.pos); if (!$('.hd')) return; $('#win').style.setProperty('--lamp', c); $('#win').style.setProperty('--lit', clamp(st.pos, 0, 1).toFixed(3)); P.move(st.pos, c);
  const near = ORDER[clamp(Math.round(st.pos), 0, 4)]; $$('#win .pos').forEach(b => b.classList.toggle('hot', b.dataset.set === near));
  $$('.tube.to').forEach((g, i) => dash(g, CH[i].segs, CH[i].run + clock * .035));
  $$('.vessel').forEach((g, i) => {
    const h = CH[i], s = SHAPE[OUT[i]], Y = l => mix(s.y[1], s.y[0], l), amp = h.lvl > .01 ? .16 + h.slosh * 1.1 : 0; $$('.vl', g).forEach((e, k) => { const l = h.layers[k]; if (!l) { if (e.vis !== 0) { e.setAttribute('d', ''); e.vis = 0; } return; } e.vis = 1; e.setAttribute('d', wave(Y(k ? l.h : h.lvl), 25, -1, 25, h.ph + k * 2, amp)); if (e.c !== l.c) e.style.fill = e.c = l.c; });
    $('.vs', g).setAttribute('d', h.lvl > .01 ? wave(Y(h.lvl), Y(h.lvl) + .9, -1, 25, h.ph, amp) : '');
  });
  if (st.v === 2) { $$('.tube.in').forEach((g, i) => dash(g, [{ c: SC[IDS[i]].c, a: 0, b: TANK[i].f }], clock * .05)); $$('.tank').forEach((b, i) => { const t = TANK[i]; $('.tkl', b).setAttribute('d', wave(mix(91, 26, t.lvl), 91, 12, 136, t.ph, 1 + t.slosh * 5)); }); }
  if (st.v === 4) $$('.cap').forEach((b, i) => { const t = CAP[i], [x, y] = capAt(i); b.style.transform = `translate(${x - CW / 2}px,${y - CHH / 2}px) rotate(${(t.tilt || 0).toFixed(2)}deg)`; b.style.zIndex = t.hold || t.d > .02 && t.d < .98 ? 3 : 2; $('.tkl', b).setAttribute('d', wave(mix(153, 34, t.lvl), 154, 6, 64, t.ph, .8 + t.slosh * 4)); });
}
const capAt = i => { const t = CAP[i], [x, y] = SLOT(i); if (t.hold) return [t.x, t.y]; const fx = t.from ? t.from[0] : x, fy = t.from ? t.from[1] : y; return [mix(fx, DKX, t.d), mix(fy, DKY, t.d) - Math.sin(t.d * Math.PI) * 46]; };

// ——— кадр за кадром ———
let raf = 0, last = 0, due = 0;
function step(dt) {
  if (!st.drag) { const k = 170, z = 2 * Math.sqrt(k) * .92; st.vel += ((st.tgt - st.pos) * k - st.vel * z) * dt; st.pos += st.vel * dt; if (Math.abs(st.tgt - st.pos) < .0008 && Math.abs(st.vel) < .004) { st.pos = st.tgt; st.vel = 0; } }
  if (due > 0 && !st.drag && (due -= dt) <= 0) commit(ORDER[st.tgt]);
  CH.forEach((c, i) => flow(c, i, dt)); const k = 1 - Math.exp(-dt * 3.4);
  if (st.v === 2) TANK.forEach((t, i) => { const on = IDS[i] === st.scene; t.f = clamp(t.f + dt * (on ? 2.1 : -1.6), 0, 1); const to = on ? .34 : .92; if (Math.abs(to - t.lvl) > .02) t.slosh = Math.min(1, t.slosh + dt * 2); t.lvl += (to - t.lvl) * k * .6; t.slosh *= Math.exp(-dt * 1.8); t.ph += dt * (1.6 + t.slosh * 4); });
  if (st.v === 4) CAP.forEach((t, i) => { const on = IDS[i] === st.scene, to = on ? 1 : 0; if (!t.hold) { t.v += ((to - t.d) * 120 - t.v * 20) * dt; t.d += t.v * dt; t.tilt = clamp(t.v * 2.2, -9, 9); if (Math.abs(to - t.d) < .001 && Math.abs(t.v) < .01) { t.d = to; t.v = t.tilt = 0; if (!to) t.from = null; } if (t.from && !on) { const s = SLOT(i); t.from = [mix(t.from[0], s[0], 1 - Math.exp(-dt * 9)), mix(t.from[1], s[1], 1 - Math.exp(-dt * 9))]; if (Math.hypot(t.from[0] - s[0], t.from[1] - s[1]) < .5) t.from = null; } } const lv = on && t.d > .97 && !(CH[0].wait > 0) ? .16 : on ? t.lvl : 1; if (Math.abs(lv - t.lvl) > .02) t.slosh = Math.min(1, t.slosh + dt * 2.4); t.lvl += (lv - t.lvl) * (1 - Math.exp(-dt * 2.6)); t.slosh = Math.min(1, t.slosh + Math.abs(t.v) * dt * .8) * Math.exp(-dt * 1.7); t.ph += dt * (1.6 + t.slosh * 5); });
}
const quiet = () => !st.drag && st.pos === st.tgt && due <= 0 && CH.every(calm);
function tick(t) {
  const dt = Math.min(.034, (t - last) / 1000 || .016); last = t; step(dt); draw(dt);
  // коли все вляглося, лишається тихе погойдування; без сцени кадри зупиняються зовсім
  raf = !quiet() || st.scene || st.v === 2 || st.v === 4 ? requestAnimationFrame(tick) : 0;
}
function wake() { if (still()) { for (let i = 0; i < 420; i++) step(.016); if (!raf) { raf = 1; draw(.016); raf = 0; } return; } if (!raf) { last = performance.now(); raf = requestAnimationFrame(tick); } }
// Вибір одразу веде прилад, а сцену вмикає, лише коли рука зупинилася: проміжні сцени не смикають звук
function choose(i, delay = 0) { i = clamp(i, 0, 4); st.tgt = i; menu(-1); marks(); if (delay && !still()) due = delay; else { due = 0; commit(ORDER[i]); } wake(); }

$('#win').addEventListener('click', e => {
  const b = e.target.closest('button'); if (!b) { if (st.menu >= 0) menu(-1); return; } const d = b.dataset;
  if (moved > 5) return; if ('set' in d) return choose(ORDER.indexOf(d.set));
  if (d.cap) { const k = IDS[d.cap]; return choose(k === st.scene ? 0 : +d.cap + 1); }
  if (d.ask) return menu(+d.ask);
  if ('val' in d) { const s = SC[st.scene], i = st.menu; s[['s', 'p', 'a'][i]] = d.val; menu(-1); commit(st.scene, true); text(i); $(`.tx>div:last-child [data-ask="${i}"]`)?.focus({ preventScroll: true }); return; }
  if (d.tog) { st[d.tog] = !st[d.tog]; b.setAttribute('aria-checked', st[d.tog]); if (d.tog === 'mode') { const q = $('.stat'); q.outerHTML = strip().match(/<div class="stat">.*?<\/div>/)[0]; } }
});
$('#win').addEventListener('keydown', e => {
  if (e.key === 'Escape' && st.menu >= 0) { const i = st.menu; menu(-1); return $(`.tx>div:last-child [data-ask="${i}"]`)?.focus(); }
  const o = e.target.closest('.menu button'); if (o && /^Arrow(Up|Down)$/.test(e.key)) { e.preventDefault(); return (e.key === 'ArrowDown' ? o.nextElementSibling || o.parentNode.firstChild : o.previousElementSibling || o.parentNode.lastChild).focus(); }
  if (e.target.matches('[role=slider]')) { const n = { ArrowRight: 1, ArrowUp: 1, ArrowLeft: -1, ArrowDown: -1 }[e.key] * (st.v === 5 && /Up|Down/.test(e.key) ? -1 : 1); if (n) choose(st.tgt + n, .28); else if (e.key === 'Home') choose(0); else if (e.key === 'End') choose(4); else return; e.preventDefault(); }
});
let rolled = 0, acc = 0; $('#win').addEventListener('wheel', e => { if (!e.target.closest('.dev,.pos')) return; e.preventDefault(); if (e.timeStamp - rolled > 260) acc = 0; acc += e.deltaY; if (Math.abs(acc) >= 40 && e.timeStamp - rolled > 90) { rolled = e.timeStamp; choose(st.tgt + Math.sign(acc), .32); acc = 0; } }, { passive: false });
let moved = 0;
$('#win').addEventListener('pointerdown', e => {
  moved = 0; const cap = e.target.closest('.cap'), dev = e.target.closest('.dev'), el = cap || dev; if (!el || e.button) return; const w = $('#win').getBoundingClientRect(), k = w.width / 1120, at = q => [(q.clientX - w.x) / k, (q.clientY - w.y) / k], P = PAGES[st.v], [x0, y0] = at(e), from = st.pos; let held = false, off, prev;
  const ang = (x, y) => Math.atan2(x - VX, VY - y) * 180 / Math.PI; if (P.turn) prev = ang(x0, y0);
  const direct = P.grab && !el.matches('.wheel'); off = direct ? st.pos - P.grab(x0, y0) : 0; if (direct && Math.abs(off) > .45) off = 0; let raw = from;
  const go = q => {
    const [x, y] = at(q); moved = Math.max(moved, Math.hypot(x - x0, y - y0)); if (moved < 5) return; if (!held) { held = true; el.setPointerCapture(e.pointerId); el.classList.add('held'); menu(-1); }
    if (cap) { const t = CAP[cap.dataset.cap], c = t.grip ??= (([a, b]) => [a - x0, b - y0])(capAt(+cap.dataset.cap)); t.hold = true; t.slosh = Math.min(1, t.slosh + Math.hypot(q.movementX, q.movementY) * .012); t.tilt = clamp(mix(t.tilt || 0, q.movementX * 1.4, .3), -14, 14); t.x = x + c[0]; t.y = y + c[1]; $('.dock').classList.toggle('near', Math.hypot(t.x - DKX, t.y - DKY) < 130); return wake(); }
    st.drag = true; if (P.turn) { let d = ang(x, y) - prev; d = (d + 540) % 360 - 180; prev += d; raw += d / P.turn; } else raw = direct ? P.grab(x, y) + off : P.turnX ? from + (x - x0) / P.turnX : from - (y - y0) / P.turnY;
    // за крайньою позначкою прилад тугішає
    st.pos = raw < 0 ? -.12 * (1 - Math.exp(raw * 2)) : raw > 4 ? 4 + .12 * (1 - Math.exp((4 - raw) * 2)) : raw; st.vel = 0; const n = clamp(Math.round(st.pos), 0, 4); if (n !== st.tgt) { st.tgt = n; marks(); } wake();
  };
  const end = () => {
    el.removeEventListener('pointermove', go); el.removeEventListener('pointerup', end); el.removeEventListener('pointercancel', end); removeEventListener('pointerup', end); el.classList.remove('held');
    if (cap && held) { const i = +cap.dataset.cap, t = CAP[i], hit = Math.hypot(t.x - DKX, t.y - DKY) < 130; t.hold = false; t.grip = null; t.from = [t.x, t.y]; t.d = 0; t.v = 0; $('.dock').classList.remove('near'); if (hit) { if (IDS[i] === st.scene) st.scene = '~'; choose(i + 1); } else if (IDS[i] === st.scene) choose(0); wake(); }
    else if (held) { st.drag = false; choose(clamp(Math.round(st.pos), 0, 4)); }
    else if (!cap && direct && !e.target.closest('[data-set]')) { const n = clamp(Math.round(P.grab(x0, y0)), 0, 4); if (Math.abs(P.grab(x0, y0)) < 6 && st.v !== 1) choose(n); }
    setTimeout(() => { moved = 0; });
  };
  el.addEventListener('pointermove', go); addEventListener('pointerup', end); el.addEventListener('pointercancel', end);
});
$('#vars').innerHTML = VARS.map(([n], i) => `<button data-v="${i}">${n}</button>`).join('');
$('.mock').addEventListener('click', e => { const d = e.target.closest('button')?.dataset; if (!d) return; if (d.v) { st.v = +d.v; CAP.forEach((t, i) => { t.d = +(IDS[i] === st.scene); t.v = t.tilt = 0; t.from = null; t.lvl = t.d ? .16 : 1; }); TANK.forEach((t, i) => { t.f = +(IDS[i] === st.scene); t.lvl = t.f ? .34 : .92; }); } if ('dark' in d) st.dark = !!d.dark; if ('now' in d) st.now = !!d.now; paint(); });
const fit = () => { const f = $('#fit'), k = Math.min((f.clientWidth - 24) / 1120, (f.clientHeight - 24) / 752, 1.25); $('#win').style.transform = `scale(${k})`; };
let first = ''; for (const w of location.hash.slice(1).split('-')) { if (/^[1-6]$/.test(w)) st.v = w - 1; if (w === 'night') st.dark = true; if (w === 'play') st.now = true; if (w === 'still') document.documentElement.classList.add('still'); if (w === 'night2') first = 'night'; else if (SC[w] && w !== 'night') first = w; }
new ResizeObserver(fit).observe($('#fit')); paint(); if (first) choose(ORDER.indexOf(first));
document.addEventListener('visibilitychange', () => { if (document.hidden) { cancelAnimationFrame(raf); raf = 0; } else wake(); });
