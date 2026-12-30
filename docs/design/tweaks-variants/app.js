// Сторінка «Оптимізація». Вибрано (30.12.2026): «Просто на ПК», плата окремо, Windows вікном над ПК, повзунок-лінія.
// Відхилені варіанти лишилися за адресою: #1, #3, #4, #5, #2b, #2c, #bar2…#bar4. Справжній перелік оптимізацій і кольори очей — у data.js.
const calm = matchMedia('(prefers-reduced-motion:reduce)');
const $ = (q, r = document) => r.querySelector(q), $$ = (q, r = document) => [...r.querySelectorAll(q)];
const PATHS = { home: 'M3 9l9-7 9 7v11a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2zM9 22V12h6v10', sl: 'M4 21v-7M4 10V3M12 21v-9M12 8V3M20 21v-5M20 12V3M1 14h6M9 8h6M17 16h6', snd: 'M11 5L6 9H2v6h4l5 4zM15.5 8.5a5 5 0 0 1 0 7M19 5a10 10 0 0 1 0 14', pad: 'M6 11h4M8 9v4M15 12h.01M18 10h.01M17.3 5H6.7a4 4 0 0 0-4 3.6l-.9 8a2.5 2.5 0 0 0 4.6 1.6L8 16h8l1.6 2.2a2.5 2.5 0 0 0 4.6-1.6l-.9-8a4 4 0 0 0-4-3.6z', bin: 'M3 6h18M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6M10 11v6M14 11v6M9 6V3h6v3', pow: 'M18.4 6.6a9 9 0 1 1-12.8 0M12 2v10', cpu: 'M6 4h12a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2zM9 9h6v6H9zM9 1v3M15 1v3M9 20v3M15 20v3M20 9h3M20 14h3M1 9h3M1 14h3', box: 'M21 16V8l-9-5-9 5v8l9 5zM3.3 7L12 12l8.7-5M12 22V12', gear: 'M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6zM12 2v3M12 19v3M4.9 4.9l2.1 2.1M17 17l2.1 2.1M2 12h3M19 12h3M4.9 19.1l2.1-2.1M17 7l2.1-2.1', left: 'M15 18l-6-6 6-6', lock: 'M6 11h12v10H6zM8.5 11V7a3.5 3.5 0 0 1 7 0v4' };
const ic = (n, s = 20) => `<svg class="ic" width="${s}" height="${s}" viewBox="0 0 24 24" aria-hidden="true"><path d="${PATHS[n]}"/></svg>`;

const PARTS = { cpu: ['Процесор', 'Швидкість і відгук'], ram: ["Пам'ять", 'Служби у фоні'], gpu: ['Відеокарта', 'Ігри й ефекти вікон'], nvme: ['Диск C:', 'Запуск і місце'], board: ['Плата', 'Звук, миша, клавіші'], win: ['Windows', 'Реклама, оновлення, вигляд'] };
const MODEL = { cpu: 0, ram: 1, gpu: 2, nvme: 3 };
// Де на моделі яка деталь; плата — усе, що лишилося під ними
const HOT = { board: '60,270 360,170 875,490 480,720 60,470', nvme: '425,590 525,555 615,590 490,665 415,625', ram: '500,400 670,335 750,365 750,430 560,545 500,500', cpu: '325,285 455,205 500,240 545,320 420,405 330,365', gpu: '40,300 140,250 495,470 495,560 360,615 40,430' };
const VARIANTS = [
  ['Список деталей', 'Деталі ліворуч, їхні оптимізації посередині, праворуч ПК із піднятою деталлю.'],
  ['Просто на ПК', 'Великий ПК, як на Головній. Натискаєте деталь на ньому чи внизу, праворуч її оптимізації.'],
  ['Усе підряд', 'Усі оптимізації одним списком. Деталі ліворуч лише прокручують до свого місця.'],
  ['Світло в деталях', 'Що більше ввімкнено, то яскравіше світить деталь. Натисніть її, щоб побачити перелік.'],
  ['Що ще ввімкнути', 'Два списки: що можна ввімкнути й що вже працює. Після застосування рядок переходить праворуч.'],
];
// Другий варіант у чотирьох виглядах: як показати на ПК, що ввімкнено, а також плату й Windows, які не піднімеш
const SUBS = [
  ['2. Як був', VARIANTS[1][1]],
  ['2а. Зі світлом', 'Деталь на ПК світить тим яскравіше, що більше в ній увімкнено. Позначте щось і натисніть «Застосувати».'],
  ['2б. Плата окремо', 'Плата: решта ПК стає прозорою, на платі світяться доріжки. Windows: показано на екрані помпи.'],
  ['2г. Вибране', 'Увімкніть щось у деталі й натисніть «Застосувати» — вона засвітиться. Пунктир у вікні над ПК: позначено, але ще не застосовано.'],
  ['2в. Плата знизу', 'Плата: усі деталі піднімаються над нею. Windows: вікно висить над ПК, його перемикачі повторюють список.'],
];
// Повзунок прокрутки: його можна тягнути, а натискання на доріжку прокручує до того місця
const BARS = [
  ['А. Лінія', 'Повзунок А: тонка лінія, як зараз. Натиснули — плавно товщає, і її можна тягнути; відпустили — плавно тоншає.'],
  ['Б. Капсула', 'Повзунок Б: помітна капсула в жолобі, завжди однакова.'],
  ['В. Крапля', 'Повзунок В: крапля води. Тягнеться за рухом і знову збирається.'],
  ['Г. Мітки', 'Повзунок Г: риска на кожну оптимізацію. Яскраві діють, довгі білі позначені; рамка показує, що зараз видно.'],
];
// Чого на цьому вигаданому ПК увімкнути не можна й чому
const BLOCK = { copilot: 'Тут Copilot — окрема програма: її можна видалити в «Програмах»', svc_bluetooth: 'Є Bluetooth — служби потрібні' };
const byId = Object.fromEntries(TW.map(t => [t.id, t]));
let SOME;
var st = {
  v: 1, sub: 3, glow: 'on', bar: 0, note: '', part: 'gpu', eye: 'tide', dark: false, open: false, only: '', point: true, busy: false, few: false, done: 0, profile: '',
  on: new Set(SOME = 'power_plan menu_delay game_mode ads ad_id show_ext web_search windowed_opt dark_mode'.split(' ')), pend: new Set(['game_dvr']),
};
const want = id => st.on.has(id) !== st.pend.has(id);
const of = p => TW.filter(t => t.part === p).sort((a, b) => !!BLOCK[a.id] - !!BLOCK[b.id] || b.rec - a.rec), recs = l => l.filter(t => t.rec && !BLOCK[t.id]);
// Лічильники й світло показують те, що вже діє; позначене діє лише після «Застосувати»
const share = p => { const r = recs(of(p)); return r.filter(t => st.on.has(t.id)).length / r.length; };
// Світло деталі: перша застосована оптимізація вже помітна, усі рекомендовані — на повну
const level = p => of(p).some(t => st.on.has(t.id)) ? .6 + .4 * share(p) : 0;
const count = p => { const r = recs(of(p)), n = r.filter(t => st.on.has(t.id)).length; return n === r.length ? 'Усе ввімкнено' : `${n} з ${r.length}`; };
const total = () => { const r = recs(TW); return [r.filter(t => st.on.has(t.id)).length, r.length]; };
const many = (n, a, b, c) => `${n} ${n % 10 === 1 && n % 100 !== 11 ? a : n % 10 > 1 && n % 10 < 5 && (n % 100 < 12 || n % 100 > 14) ? b : c}`;

// ——— Спільні шматки ———
const WIN = lit => `<svg class="${lit ? 'lit' : ''}" viewBox="0 0 120 100" aria-hidden="true"><g transform="matrix(.88 .3 0 .9 12 2)"><rect x="7" y="7" width="96" height="66" rx="8" fill="#05080d" opacity=".28"/><rect x="0" y="0" width="96" height="66" rx="8" fill="#232a33"/><path d="M0 8a8 8 0 0 1 8-8h80a8 8 0 0 1 8 8v6H0z" fill="#3b4552"/><rect x="8" y="22" width="24" height="36" rx="4" fill="${lit ? 'var(--glow)' : '#39424e'}"/><rect x="38" y="22" width="50" height="16" rx="4" fill="${lit ? 'var(--glow)' : '#39424e'}" opacity=".75"/><rect x="38" y="43" width="50" height="15" rx="4" fill="${lit ? 'var(--glow)' : '#39424e'}" opacity=".45"/></g></svg>`;
const url = p => window.IMG?.[p] || `img/${p}.webp`, src = (p, on, small) => url(`${small ? 's' : 'p'}-${p}-${st.eye}-${on ? 'on' : 'off'}`);
const pic = (p, w, h) => `<span class="pic" data-pic="${p}"${w ? ` style="width:${w}px;height:${h}px"` : ''}>${p === 'win' ? WIN(0) + WIN(1) : `<img src="${src(p, 0, w < 90)}" alt=""><img class="lit" src="${src(p, 1, w < 90)}" alt="">`}</span>`;
const row = (t, image) => `<button class="row" role="switch" data-tw="${t.id}" aria-labelledby="n-${t.id}" aria-describedby="d-${t.id}"${BLOCK[t.id] ? ' aria-disabled="true"' : ''}>${image ? pic(t.part, 52, 46) : ''}<span class="n"><span id="n-${t.id}">${t.n}</span>${t.rec && !BLOCK[t.id] ? '<span class="tag">рекомендовано</span>' : ''}<span class="st"></span></span><span class="d" id="d-${t.id}">${t.d}</span>${BLOCK[t.id] ? `<span class="m">${BLOCK[t.id]}</span>` : t.note || t.admin ? `<span class="m">${t.admin ? ic('lock', 14) : ''}${[t.admin && 'Потрібні права адміністратора', t.note && NOTES[t.note]].filter(Boolean).join('. ')}</span>` : ''}<span class="sw"></span></button>`;
const rows = p => of(p).map(t => row(t)).join('');
const parts = (w, h, small) => Object.keys(PARTS).map(p => `<button class="pt${small === 'gl' ? ' gl' : ''}" data-part="${p}">${pic(p, w, h)}<span><b>${PARTS[p][0]}</b>${small && small !== 'gl' ? '<small data-count></small>' : ''}</span></button>`).join('');
const profiles = () => `<div class="pf" role="group" aria-label="Профілі">${PROF.map(p => `<button data-prof="${p.id}" title="${p.d}">${p.n}</button>`).join('')}</div>`;
const model = () => `<div class="model" id="model" role="img" aria-label="Модель вашого ПК"></div>`;
// ПК без світла, а поверх — світло кожної деталі окремо
const LIGHTS = { 1: 'cpu', 2: 'gpu', 3: 'ram', 4: 'board', 5: 'nvme' };
const lay = (s, c = '') => `<div class="lay ${c}"><img src="${url(`a-${s}-${st.eye}`)}" alt="">${st.v === 1 && st.sub ? (s === 'o' ? [4] : 'hx'.includes(s) ? [] : Object.keys(LIGHTS)).map(k => `<img class="shade" data-shade="${LIGHTS[k]}" src="${url(`k-${s}-${k}`)}" alt="">`).join('') : ''}${(s === 'o' ? [4] : Object.keys(LIGHTS)).map(k => `<img class="add" data-light="${LIGHTS[k]}" src="${url(`l-${s === 'h' ? 9 : s}-${k}-${st.eye}`)}" alt="">`).join('')}</div>`;
// Сигнали на платі, як у livepc/signals.rs: вогник із хвостом біжить усією доріжкою, перед перешкодою згасає, за нею з'являється
const TRACKS = LANES.map(({ p, l, v, e }) => {
  let k = 0, done = 0; const pts = [...v].map((_, i) => { const d = i * .1; while (k + 2 < p.length && d > done + l[k]) done += l[k++]; const t = Math.min(1, (d - done) / l[k]); return [0, 1].map(j => p[k][j] + (p[k + 1][j] - p[k][j]) * t); });
  const see = [...v].map(c => c === '1' ? 1 : 0); let run = 4; const a = see.map(x => run = x ? run + 1 : 0); run = 4; for (let i = a.length; i--;) { run = a[i] ? run + 1 : 0; const n = Math.min(1, Math.min(a[i], run) / 4); see[i] = n * n * (3 - 2 * n); }
  return { pts, see, end: e && pts.at(-1), open: see.filter(x => x > .65).length > 3 };
});
function signals(cv) {
  const c = cv.getContext('2d'), css = getComputedStyle($('#win')), glow = css.getPropertyValue('--glow').trim(), bright = `color-mix(in srgb,${glow} 55%,#fff)`, pulses = [], still = calm.matches || document.documentElement.classList.contains('still'); let was = 0;
  const line = (a, b, w, al, col) => { c.globalAlpha = al; c.lineWidth = w; c.strokeStyle = col; c.beginPath(); c.moveTo(...a); c.lineTo(...b); c.stroke(); };
  const step = dt => { TRACKS.forEach((t, n) => { if (t.open && Math.random() < .3 * dt) pulses.push({ t, at: 0, v: 50 + Math.random() * 40, tail: 13 + Math.random() * 17, back: Math.random() < .35 }); }); for (let i = pulses.length; i--;) { const p = pulses[i]; p.at += p.v * dt; if (p.at >= p.t.pts.length + p.tail) pulses.splice(i, 1); } };
  const draw = () => {
    const w = Math.round(cv.getBoundingClientRect().width * devicePixelRatio), h = Math.round(w * .76); if (cv.width !== w || cv.height !== h) { cv.width = w; cv.height = h; }
    c.setTransform(1, 0, 0, 1, 0, 0); c.clearRect(0, 0, w, h); c.scale(w / 1000, w / 1000); c.lineJoin = 'round'; c.globalCompositeOperation = 'lighter';
    c.globalAlpha = .42; c.lineWidth = 1.8; c.strokeStyle = glow; c.beginPath(); for (const { pts, see } of TRACKS) pts.forEach((p, i) => { if (see[i] > .5) see[i - 1] > .5 ? c.lineTo(...p) : c.moveTo(...p); }); c.stroke();
    for (const { end } of TRACKS) if (end) { c.globalAlpha = .55; c.fillStyle = glow; c.beginPath(); c.arc(...end, 2.2, 0, 7); c.fill(); }
    for (const { t, at, tail, back } of pulses) { const last = t.pts.length - 1, ix = i => back ? last - i : i; for (let i = Math.max(0, Math.ceil(at - tail)), end = Math.min(last, at | 0); i < end; i++) { const al = Math.max(0, 1 - (at - i) / tail) ** 1.5 * Math.min(t.see[ix(i)], t.see[ix(i + 1)]); if (al < .03) continue; const a = t.pts[ix(i)], b = t.pts[ix(i + 1)]; if (at - i < 7) line(a, b, 7, al * .2, glow); line(a, b, 3, al, bright); } }
  };
  for (let i = 0; i < 90; i++) step(.03); // заходимо, коли сигнали вже біжать
  const go = now => { if (!cv.isConnected) return; step(Math.min(.05, (now - was) / 1000)); was = now; draw(); requestAnimationFrame(go); };
  if (still) draw(); else { was = performance.now(); requestAnimationFrame(go); }
}
// Вікно Windows: десять перемикачів — десять її оптимізацій; світяться ті, що діють
const desk = back => `${back ? '<rect width="640" height="374" fill="var(--deep)"/><rect x="205" y="334" width="230" height="28" rx="9" fill="var(--glow)" opacity=".28"/>' + [0, 1, 2, 3, 4].map(i => `<rect x="${224 + i * 41}" y="340" width="26" height="16" rx="4" fill="var(--glow)" opacity="${i ? .5 : 1}"/>`).join('') : ''}<g${back ? ' transform="translate(70 22) scale(.78 .8)"' : ''}><rect class="pane" x="3" y="3" width="634" height="368" rx="22"/><path d="M3 62H637" class="edge"/><circle cx="34" cy="33" r="9" fill="var(--glow)"/><rect x="56" y="26" width="150" height="14" rx="7" fill="var(--glow)" opacity=".6"/><path d="M536 33h20M577 24h18v18h-18zM612 24l16 16M628 24l-16 16" class="edge"/>${of('win').map((t, i) => { const x = 30 + (i % 2) * 305, y = 84 + (i >> 1) * 56; return `<g data-lamp="${t.id}"><rect class="bar1" x="${x}" y="${y + 12}" width="${150 + (i * 53) % 50}" height="13" rx="6.5"/><rect class="pill" x="${x + 212}" y="${y}" width="66" height="37" rx="18.5"/><circle class="dot" cx="${x + 230.5}" cy="${y + 18.5}" r="12"/></g>`; }).join('')}</g>`;
const PUMP = 'matrix(.17629 -.10178 .13293 .20995 370.615 301.381)', HOLO = 'matrix(.453 -.2615 0 .52 312 158)';
function scene(p) {
  const sub = st.v === 1 ? st.sub : 0;
  if ((sub === 2 || sub === 3) && p === 'board') return lay('o') + '<canvas class="tr" data-light="board"></canvas>' + `<div class="lay ghost"><img src="${url(`a-9-${st.eye}`)}" alt=""></div>`;
  if (sub === 4 && p === 'board') return lay('x');
  if (sub === 2 && p === 'win') return lay('h', 'dim') + `<div class="lay cut" style="--m:url(${url('mask-pump')})"><img src="${url(`a-h-${st.eye}`)}" alt=""></div><svg class="art" viewBox="0 0 1000 760"><g transform="${PUMP}">${desk(1)}</g></svg>`;
  if (sub >= 3 && p === 'win') return lay('9', 'dim') + `<svg class="art holo" viewBox="0 0 1000 760"><path class="beam" d="M371 301L483 236L602 324L602 -9L312 158L312 352L420 380Z"/><g transform="${HOLO}">${desk(0)}</g></svg>`;
  return lay(MODEL[p] ?? 9);
}
const head = () => `<header id="head"></header>`;
const headText = p => `<h2>${PARTS[p][0]}</h2><p class="mu">${PARTS[p][1]}</p>`;
const totals = () => '<p class="mu" data-total></p>';
const bar = () => '<div class="gl bar"><div class="ap" data-ap="bar"></div></div>';

const PAGES = [
  () => `<div class="gl left"><h1>Оптимізація</h1>${totals()}<div class="list">${parts(56, 50, 1)}</div><div class="foot"><h2>Профілі</h2>${profiles()}</div></div>
    <div class="gl mid">${head()}<div class="scr" id="rows"></div></div>${model()}<div class="gl right"><div class="ap" data-ap="card"></div></div>`,
  () => `<div class="hd onsky"><h1>Оптимізація</h1>${totals()}${profiles()}</div>${model()}<svg class="hots" viewBox="0 0 1000 760" aria-hidden="true">${Object.entries(HOT).map(([p, d]) => `<polygon data-hot="${p}" points="${d}"/>`).join('')}</svg><div class="parts">${parts(54, 44, 'gl')}</div><div class="gl side">${head()}<div class="scr" id="rows"></div></div>${bar()}`,
  () => `<div class="gl left"><h1>Оптимізація</h1><div class="list">${parts(40, 36)}</div>${profiles()}</div><div class="gl all"><div class="seg2" role="group" aria-label="Які оптимізації показувати"><button data-few="">Усі</button><button data-few="1">Рекомендовані</button></div><div class="scr" id="scroll">${Object.keys(PARTS).map(p => `<section id="s-${p}"><aside>${pic(p, 132, 104)}<h2>${PARTS[p][0]}</h2><p class="mu" data-count="${p}"></p></aside><div>${of(p).filter(t => !st.few || (t.rec && !BLOCK[t.id])).map(t => row(t)).join('')}</div></section>`).join('')}</div></div>${bar()}`,
  () => `<div class="hd onsky"><div><h1>Оптимізація</h1>${totals()}</div>${profiles()}</div>${st.open
    ? `<div class="gl big"><button class="back" data-back>${ic('left')}Усі деталі</button>${pic(st.part)}<h2>${PARTS[st.part][0]}</h2><p class="mu" data-count="${st.part}"></p></div><div class="gl lst"><div class="scr">${rows(st.part)}</div></div>`
    : `<div class="grid">${Object.keys(PARTS).map(p => `<div class="gl tile"><button class="open" data-open="${p}" aria-label="${PARTS[p][0]}: показати оптимізації"></button>${pic(p)}<div class="ft"><div><h2>${PARTS[p][0]}</h2><p class="mu" data-count="${p}"></p></div><button class="b" data-rec="${p}">Увімкнути решту</button></div></div>`).join('')}</div>`}${bar()}`,
  () => `<div class="hd onsky" style="right:130px;display:flex;justify-content:space-between"><div><h1>Оптимізація</h1>${totals()}</div>${profiles()}</div><div class="gl parts"><button class="pt all" data-only=""><b>Усе</b></button>${Object.keys(PARTS).map(p => `<button class="pt" data-only="${p}">${pic(p, 44, 40)}<b>${PARTS[p][0]}</b></button>`).join('')}</div>
    <div class="gl col c1"><header><h2>Можна ввімкнути</h2><span class="mu num" id="n1"></span></header><div class="scr" id="can"></div></div><div class="gl col c2"><header><h2>Уже працює</h2><span class="mu num" id="n2"></span></header><div class="scr" id="has"></div></div>${bar()}`,
];

// ——— Вікно ———
const RAIL = ['home', 'sl', 'snd', 'pad', 'bin', 'pow', 'cpu', 'box', 'gear'];
function sky(c) {
  const stop = (o, h) => `<stop offset="${o}" stop-color="#${h}"/>`;
  return `<svg class="sky" viewBox="0 0 1120 752" preserveAspectRatio="none" aria-hidden="true"><defs><linearGradient id="k1" x1="0" y1="0" x2="1" y2="1">${stop(0, c[0]) + stop(.55, c[1]) + stop(1, c[2])}</linearGradient><linearGradient id="k2">${stop(0, c[3]) + stop(1, c[4])}</linearGradient><linearGradient id="k3" x1="0" y1="1" x2="1" y2="0">${stop(0, c[5]) + stop(1, c[6])}</linearGradient></defs><rect width="1120" height="752" fill="url(#k1)"/><path d="M0 60C200 0 260 230 470 190S760 0 1120 40V0H0Z" fill="url(#k2)"/><path d="M0 640C220 560 420 740 700 620S1000 360 1120 330V752H0Z" fill="url(#k3)"/></svg>`;
}
function paint() {
  const e = EYES.find(x => x.id === st.eye), s = e[st.dark ? 'dark' : 'light'], p = s.p, w = $('#win');
  const vars = { ink: p.text, mu: p['text-2'], ln: p.outline, raised: p.raised, hover: p.hover, track: p['ring-lit'], inv: p.invert, 'inv-t': p['invert-text'], on: '#' + s.accent, off: `color-mix(in srgb,${p['text-3']} ${st.dark ? 45 : 80}%,transparent)`, 'off-l': p['text-3'], dis: p['disabled-fill'], disk: p['disabled-knob'], bgt: p['bg-text'], bgm: p['bg-text-2'], ok: `color-mix(in srgb,${p.ok} 55%,${p.text})`, tag: `color-mix(in srgb,#${s.accent} ${st.dark ? 40 : 72}%,${p.text})`, glow: '#' + e.dark.accent, deep: e.dark.p['bg-2'], groove: `color-mix(in srgb,${p['text-3']} 20%,transparent)`, knob: st.dark ? '#10202c' : '#fff', dim: st.dark ? .62 : 1,
    pend: st.dark ? `color-mix(in srgb,${p.raised} 75%,transparent)` : `color-mix(in srgb,#${s.accent} 9%,transparent)`, gl: st.dark ? 'linear-gradient(150deg,#ffffff33,#ffffff12 45%,#ffffff21)' : 'linear-gradient(150deg,#ffffffd1,#ffffff8f 50%,#ffffffb8)', sh: st.dark ? 'inset 1.5px 1.5px 1px #ffffff78,inset -1px -1px 1px #ffffff3d,0 14px 34px #020c2459' : 'inset 1.5px 1.5px 1px #fff,inset -1px -1px 1px #ffffffb3,0 0 0 1px #1b45681a,0 12px 30px #1b456829' };
  for (const [k, v] of Object.entries(vars)) w.style.setProperty('--' + k, v);
  w.className = `win v${st.v + 1}`;
  w.innerHTML = `${sky(s.sky)}<div class="gl rail">${RAIL.map(n => `<span${n === 'sl' ? ' class="on"' : ''}>${ic(n)}</span>`).join('')}</div>${PAGES[st.v]()}<div class="wc" aria-hidden="true"><span><svg viewBox="0 0 12 12"><path d="M1 6h10"/></svg></span><span><svg viewBox="0 0 12 12"><path d="M1.5 1.5h9v9h-9z"/></svg></span><span><svg viewBox="0 0 12 12"><path d="M1.5 1.5l9 9M10.5 1.5l-9 9"/></svg></span></div>`;
  show(st.part); lists(); bars(); sync();
  const sc = $('#scroll'); if (sc) { sc.onscroll = spy; if (st.part !== 'cpu') sc.scrollTop = $('#s-' + st.part).offsetTop - 6; spy(); }
  $$('#mode button').forEach(b => b.setAttribute('aria-pressed', !!b.dataset.dark === st.dark)); $$('#eyes button').forEach(b => b.setAttribute('aria-pressed', b.dataset.eye === st.eye));
  $('#about').textContent = st.note || (st.v === 1 ? SUBS[st.sub][1] : VARIANTS[st.v][1]);
}
// Вибрана деталь: заголовок, рядки, модель
function show(p) {
  st.part = p; $$('[data-part]').forEach(b => b.setAttribute('aria-current', b.dataset.part === p));
  if ($('#head')) { $('#head').innerHTML = headText(p); $('#rows').innerHTML = `<div class="swap">${rows(p)}</div>`; $('#rows').scrollTop = 0; bars(); }
  const m = $('#model'); if (!m) return; [...m.children].forEach(i => { i.classList.add('out'); setTimeout(() => i.remove(), 460); });
  m.append(Object.assign(document.createElement('div'), { className: 'scene', innerHTML: scene(p) })); const cv = $('canvas.tr', m.lastChild); if (cv) signals(cv);
}
// ——— Повзунок прокрутки ———
function bars() {
  $$('#win .scr').forEach(s => {
    let b = s.nextElementSibling; if (!b?.classList.contains('sb')) { b = document.createElement('div'); s.after(b); b.innerHTML = '<div class="ticks"></div><div class="th"></div>'; s.addEventListener('scroll', () => place(s, b)); b.addEventListener('pointerdown', e => grab(e, s, b)); }
    b.className = `sb b${st.bar}`; b.hidden = s.scrollHeight <= s.clientHeight + 1; if (b.hidden) return;
    b.setAttribute('role', 'scrollbar'); b.setAttribute('aria-orientation', 'vertical'); b.setAttribute('aria-label', 'Прокрутка'); if (s.id) b.setAttribute('aria-controls', s.id);
    b.style.top = s.offsetTop + 4 + 'px'; b.style.height = s.clientHeight - 8 + 'px';
    const H = s.scrollHeight, box = s.getBoundingClientRect(), k = box.height / s.clientHeight;
    $('.ticks', b).innerHTML = st.bar === 3 ? $$('.row', s).map(r => { const q = r.getBoundingClientRect(); return `<i data-tick="${r.dataset.tw}" style="top:${((q.top + q.height / 2 - box.top) / k + s.scrollTop) / H * 100}%"></i>`; }).join('') : '';
    place(s, b);
  });
}
const thumb = (s, h) => st.bar === 2 ? 34 : Math.max(36, h * s.clientHeight / s.scrollHeight);
function place(s, b) {
  const h = s.clientHeight - 8, t = thumb(s, h), far = s.scrollHeight - s.clientHeight, y = (h - t) * s.scrollTop / far, th = $('.th', b), now = performance.now();
  // Крапля тягнеться за рухом
  if (st.bar === 2 && b.was) { const v = (y - b.y) / Math.max(8, now - b.was); th.style.setProperty('--sy', 1 + Math.min(.75, Math.abs(v) * .5)); th.style.transformOrigin = v > 0 ? '50% 100%' : '50% 0'; clearTimeout(b.calm); b.calm = setTimeout(() => th.style.setProperty('--sy', 1), 60); }
  b.y = y; b.was = now; th.style.height = t + 'px'; th.style.setProperty('--y', y + 'px'); b.setAttribute('aria-valuenow', Math.round(100 * s.scrollTop / far));
}
function grab(e, s, b) {
  if (e.button) return; e.preventDefault(); const th = $('.th', b), box = b.getBoundingClientRect(), k = box.height / b.clientHeight, t = th.offsetHeight, room = b.clientHeight - t, far = s.scrollHeight - s.clientHeight;
  const at = ev => (ev.clientY - box.top) / k, on = at(e) >= b.y && at(e) <= b.y + t, hold = on ? at(e) - b.y : t / 2;
  if (!on) s.scrollTo({ top: (at(e) - hold) / room * far, behavior: calm.matches ? 'auto' : 'smooth' });
  b.setPointerCapture(e.pointerId); b.classList.add('drag');
  const move = ev => { s.scrollTop = (at(ev) - hold) / room * far; }, end = () => { b.classList.remove('drag'); b.removeEventListener('pointermove', move); };
  b.addEventListener('pointermove', move); b.addEventListener('pointerup', end, { once: true }); b.addEventListener('pointercancel', end, { once: true });
}
function lists() {
  const can = $('#can'); if (!can) return; const l = TW.filter(t => !st.only || t.part === st.only), a = l.filter(t => !st.on.has(t.id)).sort((x, y) => !!BLOCK[x.id] - !!BLOCK[y.id] || y.rec - x.rec), b = l.filter(t => st.on.has(t.id));
  can.innerHTML = a.map(t => row(t, 1)).join('') || '<p class="none">Тут уже ввімкнено все.</p>'; $('#has').innerHTML = b.map(t => row(t, 1)).join('') || '<p class="none">Поки нічого не ввімкнено.</p>'; $('#n1').textContent = a.length; $('#n2').textContent = b.length;
  $$('[data-only]').forEach(x => x.setAttribute('aria-current', x.dataset.only === st.only));
}
function apply(kind) {
  const n = st.pend.size, plus = [...st.pend].filter(want).length, minus = n - plus, adm = [...st.pend].some(id => byId[id].admin);
  const title = st.busy ? 'Застосовую…' : n ? `Позначено ${many(n, 'зміну', 'зміни', 'змін')}` : st.done ? `<span class="ok">Готово. Застосовано ${many(st.done, 'зміну', 'зміни', 'змін')}</span>` : 'Змін не позначено';
  const sub = st.busy ? 'Зачекайте кілька секунд' : n ? [[plus && `увімкнути ${plus}`, minus && `вимкнути ${minus}`].filter(Boolean).join(', '), adm && 'Windows попросить дозволу адміністратора'].filter(Boolean).join('. ').replace(/^./, c => c.toUpperCase()) : st.done ? 'Будь-яку зміну можна вимкнути тут само' : 'Перемкніть щось у списку або виберіть профіль';
  const point = `<button class="rp" role="switch" aria-checked="${st.point}" data-point><span>Точка відновлення перед змінами</span><span class="sw"></span></button>`;
  const no = !n || st.busy ? 'disabled' : '', two = `<button class="b" data-reset ${no}>Скасувати</button><button class="b p" data-apply ${no}>Застосувати</button>`;
  return kind === 'bar' ? `<div class="txt" role="status"><p class="sum">${title}</p><p class="adm">${sub}</p></div>${point}${two}` : `<div role="status"><p class="sum">${title}</p><p class="adm">${sub}</p></div>${point}<div class="two">${two}</div>`;
}
// Лише стан: перемикачі, лічильники, світло
function sync() {
  $$('[data-tw]').forEach(r => { const id = r.dataset.tw; r.setAttribute('aria-checked', want(id)); r.classList.toggle('pend', st.pend.has(id)); $('.st', r).textContent = want(id) ? 'увімкнеться' : 'вимкнеться'; });
  $$('[data-pic]').forEach(x => x.style.setProperty('--lit', st.glow === 'all' ? 1 : st.v === 1 && st.sub ? level(x.dataset.pic) : share(x.dataset.pic)));
  $$('[data-glow]').forEach(b => b.setAttribute('aria-pressed', b.dataset.glow === st.glow));
  const lit = p => !(st.v === 1 && st.sub) || st.glow === 'all' ? 1 : st.glow === 'one' && p !== st.part ? 0 : level(p);
  $$('[data-light]').forEach(x => { x.style.opacity = lit(x.dataset.light); });
  $$('[data-shade]').forEach(x => { x.style.opacity = .62 * (1 - lit(x.dataset.shade)); });
  $$('[data-lamp]').forEach(x => { x.classList.toggle('on', st.on.has(x.dataset.lamp)); x.classList.toggle('mark', st.pend.has(x.dataset.lamp)); });
  $$('[data-tick]').forEach(x => { x.className = st.pend.has(x.dataset.tick) ? 'mark' : st.on.has(x.dataset.tick) ? 'on' : ''; });
  $$('[data-count]').forEach(x => { x.textContent = count(x.dataset.count || x.closest('[data-part]').dataset.part); });
  $$('[data-rec]').forEach(b => { b.hidden = recs(of(b.dataset.rec)).every(t => want(t.id)); });
  $$('[data-few]').forEach(b => b.setAttribute('aria-pressed', !!b.dataset.few === st.few));
  const [n, m] = total(); $$('[data-total]').forEach(x => { x.textContent = n === m ? 'Увімкнено все рекомендоване' : `Увімкнено ${n} з ${m} рекомендованих`; });
  $$('[data-prof]').forEach(b => b.setAttribute('aria-pressed', b.dataset.prof === st.profile));
  $$('[data-ap]').forEach(x => { const f = document.activeElement, k = f && x.contains(f) && ['point', 'reset', 'apply'].find(a => a in f.dataset); x.innerHTML = apply(x.dataset.ap); if (k) $(`[data-${k}]`, x)?.focus(); });
}
function spy() { const sc = $('#scroll'); if (!sc) return; const top = sc.scrollTop + 60; let now = 'cpu'; if (sc.scrollTop + sc.clientHeight >= sc.scrollHeight - 2) now = 'win'; else for (const p in PARTS) if ($('#s-' + p).offsetTop <= top) now = p; st.part = now; $$('[data-part]').forEach(b => b.setAttribute('aria-current', b.dataset.part === now)); }
const set = (id, on) => { if (BLOCK[id]) return; st.on.has(id) === on ? st.pend.delete(id) : st.pend.add(id); };

$('#win').addEventListener('click', e => {
  const b = e.target.closest('button'); if (!b || b.disabled || st.busy) return; const d = b.dataset;
  if (d.tw) { if (BLOCK[d.tw]) return; set(d.tw, !want(d.tw)); st.profile = ''; st.done = 0; }
  else if (d.part && st.v === 2) return $('#scroll').scrollTo({ top: $('#s-' + d.part).offsetTop - 6, behavior: calm.matches ? 'auto' : 'smooth' });
  else if (d.part) show(d.part);
  else if ('only' in d) { st.only = d.only; lists(); bars(); }
  else if (d.open) { st.part = d.open; st.open = true; paint(); $('[data-back]').focus({ focusVisible: false }); return; }
  else if ('back' in d) { st.open = false; paint(); $(`[data-open="${st.part}"]`).focus({ focusVisible: false }); return; }
  else if (d.rec) { recs(of(d.rec)).forEach(t => set(t.id, true)); st.profile = ''; st.done = 0; }
  else if (d.prof) { const p = PROF.find(x => x.id === d.prof); st.pend.clear(); (p.on || recs(TW).map(t => t.id)).forEach(id => set(id, true)); p.off.forEach(id => set(id, false)); st.profile = d.prof; st.done = 0; }
  else if ('few' in d) { st.few = !!d.few; st.part = 'cpu'; paint(); $(`[data-few="${d.few}"]`).focus({ focusVisible: false }); return; }
  else if ('point' in d) st.point = !st.point;
  else if ('reset' in d) { st.pend.clear(); st.profile = ''; }
  else if ('apply' in d) { st.busy = true; setTimeout(() => { st.done = st.pend.size; st.pend.forEach(id => st.on.has(id) ? st.on.delete(id) : st.on.add(id)); st.pend.clear(); st.busy = false; st.profile = ''; lists(); bars(); sync(); }, 1100); }
  sync();
});
// Деталі прямо на моделі: натискання вибирає, наведення підсвічує її картку
$('#win').addEventListener('pointerover', e => { const p = e.target.dataset?.hot; $$('.v2 .pt').forEach(b => b.classList.toggle('lit', b.dataset.part === p)); });
$('#win').addEventListener('click', e => { const p = e.target.dataset?.hot; if (p) { show(p); sync(); } });
$('#eyes').innerHTML = EYES.map(e => `<button data-eye="${e.id}" aria-label="${e.n}" title="${e.n}" style="--c:#${e.dark.accent}"></button>`).join('');
// Щоб побачити світло: порожній ПК, частково й повністю налаштований
function fill(k) { st.on = new Set(k === 'none' ? [] : k === 'some' ? SOME : recs(TW).map(t => t.id)); st.pend = new Set(k === 'some' ? ['game_dvr'] : []); st.done = 0; st.profile = ''; }
$('.mock').addEventListener('click', e => { const d = e.target.closest('button')?.dataset; if (!d) return; if ('glow' in d) { st.glow = d.glow; return sync(); } if (d.set) { fill(d.set); lists(); return sync(); } if ('dark' in d) st.dark = !!d.dark; if (d.eye) st.eye = d.eye; paint(); });
const fit = () => { const f = $('#fit'), k = Math.min((f.clientWidth - 24) / 1120, (f.clientHeight - 24) / 752, 1.25); $('#win').style.transform = `scale(${k})`; };
// #4-tide-night-gpu чи #2b-tide-board відкриває макет одразу на потрібному варіанті, оці, режимі й деталі
for (const w of location.hash.slice(1).split('-')) { if (/^[1-5]$/.test(w)) { st.v = w - 1; st.sub = 0; } if (/^2[abgc]$/.test(w)) { st.v = 1; st.sub = ' abgc'.indexOf(w[1]); } if (/^(none|all)$/.test(w)) fill(w); if (/^(one|every)$/.test(w)) st.glow = w === 'one' ? w : 'all'; if (EYES.some(e => e.id === w)) st.eye = w; if (w === 'night') st.dark = true; if (PARTS[w]) st.part = w; if (w === 'open') st.open = true; if (/^bar[1-4]$/.test(w)) st.bar = w[3] - 1; if (w === 'press') setTimeout(() => $$('.sb').forEach(b => b.classList.add('drag')), 300); if (w === 'still') document.documentElement.classList.add('still'); }
new ResizeObserver(fit).observe($('#fit')); paint();
