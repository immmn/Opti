// Спільне для всіх варіантів: стан, розрахунок кривої, складники, редактор, вікна. Самі варіанти — у variants.js.
// Якір: #1…#5, далі через дефіс набір (opti|flower|tide|dawn|eclipse|wings|shutter), night, small, mic, edit, off (обхід), order, devs, still.
const $ = (q, r = document) => r.querySelector(q), $$ = (q, r = document) => [...r.querySelectorAll(q)];
const clamp = (x, a, b) => Math.max(a, Math.min(b, x)), esc = s => s.replace(/[&<>"]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c]);
const ic = (n, s = 18) => `<svg class="ic" width="${s}" height="${s}" viewBox="0 0 24 24" aria-hidden="true">${IC[n]}</svg>`;
const still = () => document.documentElement.classList.contains('still') || matchMedia('(prefers-reduced-motion:reduce)').matches;
const OWN = [{ id: 'own1', cat: 'custom', n: 'Музика для великих навушників у вітальні', d: 'Ваш пресет', gain: 0, f: [['ls', 85, 3.5, .7], ['pk', 900, -1.5, 1], ['pk', 4200, 2, 1.4]] }];
const st = { v: 0, set: 'opti', dark: false, small: false, tab: 'output', cur: { output: 'balanced', input: 'mic_clean' }, prev: { output: 'bass', input: 'mic_calls' }, fav: ['balanced', 'bass', 'steps', 'voice', 'movie'], cat: 'all', q: '', by: false, dn: '2', pin: false, ed: null, dlg: '', dev: [true, false, true], mix: null };
const CATS = { all: 'Усі', music: 'Музика', games: 'Ігри', voice: 'Голос', fix: 'Корекція', custom: 'Свої', mic: 'Мікрофон' }, KIND = { pk: 'Дзвін', ls: 'Полиця низів', hs: 'Полиця верхів', hp: 'Зріз низів', lp: 'Зріз верхів' };
const DEV = 'Динаміки (Realtek(R) Audio)', MIC = 'Мікрофон (HyperX QuadCast S)';

// ——— пресети й крива ———
const mic = () => st.tab === 'input', all = () => [...PRE.filter(p => (p.cat === 'mic') === mic()), ...(mic() ? [] : OWN)], get = id => PRE.find(p => p.id === id) || OWN.find(p => p.id === id), act = () => get(st.cur[st.tab]);
const list = () => all().filter(p => (st.cat === 'all' || p.cat === st.cat) && p.n.toLowerCase().includes(st.q.trim().toLowerCase()));
const N = 97, FR = [...Array(N)].map((_, i) => 20 * 1000 ** (i / (N - 1))), at = f => Math.log(f / 20) / Math.log(1000), db = (n, d = 1) => Math.abs(n) < .05 ? '0' : (n > 0 ? '+' : '−') + Math.abs(n).toFixed(d).replace('.', ',').replace(/,0$/, '');
const hz = f => f >= 1000 ? (f / 1000).toFixed(f % 1000 && f < 1e4 ? 1 : 0).replace('.', ',') + ' кГц' : Math.round(f) + ' Гц';
function mag([k, fc, g, q], f) {   // той самий біквад, що в Equalizer APO
  const w0 = 2 * Math.PI * fc / 48000, c = Math.cos(w0), al = Math.sin(w0) / (2 * q), A = 10 ** (g / 40), r = 2 * Math.sqrt(A) * al; let b, a;
  if (k === 'pk') [b, a] = [[1 + al * A, -2 * c, 1 - al * A], [1 + al / A, -2 * c, 1 - al / A]];
  else if (k === 'ls') [b, a] = [[A * (A + 1 - (A - 1) * c + r), 2 * A * (A - 1 - (A + 1) * c), A * (A + 1 - (A - 1) * c - r)], [A + 1 + (A - 1) * c + r, -2 * (A - 1 + (A + 1) * c), A + 1 + (A - 1) * c - r]];
  else if (k === 'hs') [b, a] = [[A * (A + 1 + (A - 1) * c + r), -2 * A * (A - 1 + (A + 1) * c), A * (A + 1 + (A - 1) * c - r)], [A + 1 - (A - 1) * c + r, 2 * (A - 1 - (A + 1) * c), A + 1 - (A - 1) * c - r]];
  else { const s = k === 'hp' ? 1 : -1; [b, a] = [[(1 + s * c) / 2, -s * (1 + s * c), (1 + s * c) / 2], [1 + al, -2 * c, 1 - al]]; }
  const w = 2 * Math.PI * f / 48000, m = ([x, y, z]) => (x + y * Math.cos(w) + z * Math.cos(2 * w)) ** 2 + (y * Math.sin(w) + z * Math.sin(2 * w)) ** 2; return 10 * Math.log10(m(b) / m(a));
}
const MEMO = {}, resp = (f, gain = 0) => FR.map(x => clamp(f.reduce((s, q) => s + mag(q, x), gain), -14, 14)), of = p => MEMO[p.id] ||= resp(p.f, p.gain);
const avg = (d, a, b) => { let s = 0, n = 0; FR.forEach((f, i) => { if (f >= a && f <= b) { s += d[i]; n++; } }); return s / n; }, val = (d, f) => { const x = clamp(at(f) * (N - 1), 0, N - 1), i = Math.min(N - 2, Math.floor(x)); return d[i] + (d[i + 1] - d[i]) * (x - i); };
const BAND = [[20, 180], [350, 2600], [6000, 20000]];
const goal = () => st.ed ? resp(st.ed.f, st.ed.gain) : st.mix ? st.mix.d : st.by ? FR.map(() => 0) : of(act()), room = d => { const m = Math.max(...d); return m > .05 ? '−' + m.toFixed(1).replace('.', ',') + ' дБ' : '0 дБ'; };
let D = null, G = null, raf = 0, last = 0; const PAINT = [];
function run() { G = goal(); if (!D || still()) D = G.slice(); if (!raf) { last = 0; raf = requestAnimationFrame(tick); } }
function tick(t) { raf = 0; const dt = Math.min(.04, last ? (t - last) / 1000 : .012); last = t; let far = 0; const k = 1 - Math.exp(-dt * 13); D = D.map((v, i) => { const e = G[i] - v; far = Math.max(far, Math.abs(e)); return v + e * k; }); if (far < .01) D = G.slice(); paint(); if (far >= .01) raf = requestAnimationFrame(tick); }

// ——— колір ———
function look() {
  const s = SETS[st.set], p = s[st.dark ? 'dark' : 'light'], sky = s.sky[+st.dark], hi = st.dark ? '#ffffff1f' : '#ffffff66';
  return { '--bg': p.bg, '--bgt': p['bg-text'], '--mu2': p['bg-text-2'], '--txt': p.text, '--txt2': p['text-2'], '--card': p.card, '--shine': hi, '--solid': st.dark ? `color-mix(in srgb,${p.card.slice(0, 7)},#fff 7%)` : '#fff', '--rim2': st.dark ? '#ffffff2e' : '#ffffffb0', '--on': p.on, '--onk': st.dark ? p['invert-text'] : '#fff', '--inv': p.invert, '--invt': p['invert-text'], '--okc': st.dark ? '#4cd37f' : '#137a48',
    '--w1': '#' + sky[3], '--w2': '#' + sky[4], '--dk': st.dark ? '#e3e9f0' : '#28323e', '--lp': st.dark ? p.on : s.light.on, '--pin': st.dark ? `color-mix(in srgb,${p.card.slice(0, 7)} 82%,#fff)` : '#ffffffd9' };
}
const SKY = c => { const s = (o, h) => `<stop offset="${o}" stop-color="#${h}"/>`; return `<svg class="sky" viewBox="0 0 1120 752" preserveAspectRatio="none" aria-hidden="true"><defs><linearGradient id="a" x1="0" y1="0" x2="1" y2="1">${s(0, c[0]) + s(.55, c[1]) + s(1, c[2])}</linearGradient><linearGradient id="b">${s(0, c[3]) + s(1, c[4])}</linearGradient><linearGradient id="c" x1="0" y1="1" x2="1" y2="0">${s(0, c[5]) + s(1, c[6])}</linearGradient></defs><rect width="1120" height="752" fill="url(#a)"/><path d="M0 60C200 0 260 230 470 190S760 0 1120 40V0H0Z" fill="url(#b)"/>${st.v === 3 ? '' : '<path d="M0 640C220 560 420 740 700 620S1000 360 1120 330V752H0Z" fill="url(#c)"/>'}</svg>`; };
function eye(size, ink = st.dark ? '#f4faff' : '#10243f', bg = st.dark ? '#162337' : '#fff') {
  const e = SETS[st.set].eye; if (!e) return `<svg width="${size}" height="${size}" viewBox="0 0 40 40" aria-hidden="true"><path fill="${ink}" d="M2 20C8 10.5 13.500 7.500 20 7.500S32 10.500 38 20C32 29.500 26.500 32.500 20 32.500S8 29.500 2 20Z"/><circle cx="20" cy="21.500" r="8.600" fill="${bg}"/><circle cx="20" cy="23" r="4.400" fill="${ink}"/></svg>`;
  return `<svg width="${size}" height="${size}" viewBox="0 0 40 40" aria-hidden="true"><path fill="${ink}" d="${e.m}"/><path fill="${bg}" d="${e.w}"/><path fill="${st.dark ? e.g : e.c}" d="${e.t}"/><circle cx="20" cy="20" r="8" fill="${e.c}"/><circle cx="20" cy="20" r="3.400" fill="${bg}"/></svg>`;
}

// ——— складники ———
const B = (d, t, cls = '', more = '') => `<button class="c ${cls}" data-do="${d}" ${more}>${t}</button>`, I = (d, g, label, cls = '', more = '') => `<button class="c i ${cls}" data-do="${d}" aria-label="${label}" title="${label}" ${more}>${ic(g, cls.includes('s') ? 14 : 16)}</button>`;
const cut = (t, tag = 'span', more = '') => `<${tag} class="cut" title="${esc(t)}" ${more}>${esc(t)}</${tag}>`;
const pills = (key, items, sel, cls = '') => `<div class="pl ${cls}" data-pl="${key}">${items.map(([k, t]) => `<button class="${k === sel ? 'on' : ''}" data-do="${key}:${k}" aria-pressed="${k === sel}"><span>${t}</span></button>`).join('')}</div>`;
const tabs = () => pills('tab', [['output', 'Вивід'], ['input', 'Ввід']], st.tab, 't'), cats = () => pills('cat', (mic() ? ['all', 'mic', 'custom'] : ['all', 'music', 'games', 'voice', 'fix', 'custom']).map(k => [k, CATS[k]]), st.cat);
const search = (more = '') => `<label class="sr" ${more}>${ic('search', 15)}<input id="q" value="${esc(st.q)}" placeholder="Пошук" aria-label="Пошук пресетів"></label>`;
const star = p => mic() ? '' : `<button class="st" data-do="star:${p.id}" aria-label="Обраний" title="Обраний" aria-pressed="${st.fav.includes(p.id)}">${ic('star', 14)}</button>`;
const adds = () => `<div class="g">${I('imp', 'import', 'Імпортувати пресет', 's', dis())}${I('new', 'plus', 'Новий пресет', 's', dis())}</div>`;
const none = '<p class="no">Нічого не знайдено</p>', dis = () => st.ed ? 'disabled' : '';
const bypass = (cls = '', more = '') => mic() ? '' : B('by', st.by ? 'Повернути обробку' : 'Обхід — послухати без обробки', (st.by ? 'p ' : '') + cls, more + dis());
const tags = () => { const p = act(); return `<span class="tag">${CATS[p.cat]}</span><span class="tag">Запас гучності ${room(goal())}</span>${p.gain ? `<span class="tag">Гучність ${db(p.gain)} дБ</span>` : `<span class="tag">Фільтрів ${(st.ed || p).f.length}</span>`}`; };
const acts = (s = '') => st.mix ? `<div class="g">${B('unmix', 'Скасувати', s)}${B('mixed', 'Зробити свій', 'p ' + s)}</div>` : `<div class="g">${I('exp', 'export', 'Експортувати пресет', s)}${act().id === 'flat' ? '' : B('edit', act().cat === 'custom' ? 'Змінити' : 'Зробити свій', s)}</div>`;
const head = () => { const p = act(), t = st.ed ? ['Редагування', ['', 'Тягніть ручки пульта або міняйте фільтри нижче', 'Тягніть шкалу динаміка або міняйте фільтри нижче'][st.v] || 'Тягніть точки на кривій. Подвійний клік — новий фільтр, коліщатко — ширина смуги'] : st.mix ? ['Ваше поєднання', st.mix.n] : st.by ? [p.n, 'Обхід: зараз звук без обробки'] : [p.n, p.d]; return cut(t[0], 'h1') + cut(t[1], 'p', 'class="cut mu"').replace('class="cut" ', ''); };
// Швидке перемикання обраних, пристрій, рушій
function quick() {
  const f = st.fav.map(get), i = st.fav.indexOf(st.cur.output), n = f.length, c = get(st.prev.output);
  return `<div class="ln"><h3>Швидке перемикання</h3><span class="mu sm" style="white-space:nowrap">${i < 0 ? '—' : i + 1} з ${n}</span><i class="w"></i><div class="g">${B('ab', 'A/B', 's', `title="Порівняти: ${esc(c.n)}" ` + dis())}${B('order', 'Порядок', 's')}${B('keys', 'Клавіші', 's')}</div></div>
<div class="ln g" style="gap:10px">${I('step:-1', 'chevron-left', 'Попередній пресет', '', dis())}${cut(n ? f[(Math.max(i, 0) + n - 1) % n].n : '', 'span', 'style="flex:1;text-align:right"').replace('class="cut"', 'class="cut mu sm"')}${cut(act().n, 'b', 'style="flex:0 1 auto;padding:7px 18px;border-radius:18px;background:var(--on);color:var(--onk);font-weight:600"')}${cut(n ? f[(i + 1) % n].n : '', 'span', 'style="flex:1"').replace('class="cut"', 'class="cut mu sm"')}${I('step:1', 'chevron-right', 'Наступний пресет', '', dis())}</div>`;
}
const device = () => `<div class="ln"><i class="dot ${st.pin ? 'ok' : ''}"></i>${cut(st.pin ? 'Діє лише на ' + DEV : 'Діє на всі пристрої · грає ' + DEV, 'span', 'style="flex:1"').replace('class="cut"', 'class="cut mu sm"')}<div class="g">${B('pin', st.pin ? 'Зняти' : 'Закріпити', 's', dis())}</div></div>`;
const engine = () => `<div class="ln"><i class="dot ok"></i>${cut('Equalizer APO готовий. Перемикання миттєве, без запитів', 'span', 'style="flex:1"').replace('class="cut"', 'class="cut mu sm"')}<div class="g">${B('devs', 'Пристрої…', 's')}${B('detach', 'Повернути мій конфіг', 's')}</div></div>`;
const micBox = () => `<div class="ln"><i class="dot ok"></i>${cut(MIC, 'h3', 'style="flex:1"').replace('<h3 class="cut"', '<h3 class="cut"')}<div class="g">${B('by', st.by ? 'Повернути обробку' : 'Без обробки', 's ' + (st.by ? 'p' : ''), dis())}${B('devs', 'Обрати мікрофон', 's')}</div></div><div class="ln" style="flex-wrap:wrap;row-gap:7px"><span class="sm" style="font-weight:600;flex:1;white-space:nowrap">Шумоприглушення</span>${pills('dn', [['0', 'Вимк'], ['1', 'Легке'], ['2', 'Середнє'], ['3', 'Сильне']], st.dn)}</div>${cut('Глушить усе, що не схоже на голос: клавіатуру, вентилятор, гомін довкола', 'p').replace('class="cut"', 'class="cut mu sm"')}`;
const mic3 = () => `<div class="ln"><i class="dot ok"></i>${cut(MIC, 'h3', 'style="flex:1"')}<div class="g">${B('by', st.by ? 'Обробити' : 'Без обробки', 's ' + (st.by ? 'p' : ''), dis())}${B('devs', 'Обрати', 's')}</div></div><div class="ln"><span class="sm" style="font-weight:600;flex:none">Шумоприглушення</span>${cut('Глушить усе, що не схоже на голос: клавіатуру, вентилятор, гомін довкола', 'span').replace('class="cut"', 'class="cut mu sm"')}</div>${pills('dn', [['0', 'Вимк'], ['1', 'Легке'], ['2', 'Середнє'], ['3', 'Сильне']], st.dn)}`;
const info = () => mic() ? micBox() : quick() + device() + engine();
const card = (x, y, w, h, html, pad = '16px 18px', more = '') => `<section class="gl" style="left:${x}px;top:${y}px;width:${w}px;height:${h}px;padding:${pad};display:flex;flex-direction:column;gap:10px;${more}">${html}</section>`;
const infoCard = (x, y, w, h) => card(x, y, w, h, info(), '14px 18px', 'justify-content:space-between;gap:6px');

// ——— крива: малюється з D, точки — фільтри ———
const cv = (w, h, o = {}) => `<svg class="cv" width="${w}" height="${h}" data-cv='${JSON.stringify({ w, h, x0: 0, x1: w, z: h / 2, k: (h / 2 - 8) / 10, ...o })}'></svg>`;
const line = (d, o) => 'M' + d.map((v, i) => `${(o.x0 + (o.x1 - o.x0) * i / (N - 1)).toFixed(1)} ${(o.free ? o.z - v * o.k + Math.max(0, -11 - v) * 160 : Math.min(o.h - 14, o.z - v * o.k)).toFixed(1)}`).join('L');
const mini = (p, w, h, k = h / 22, z = h / 2) => { const d = of(p).filter((_, i) => i % 4 === 0), l = 'M' + d.map((v, i) => `${(w * i / 24).toFixed(1)} ${(z - v * k).toFixed(1)}`).join('L'); return [l, `${l}V${h}H0Z`]; };
function paintCv(s) {
  const o = JSON.parse(s.dataset.cv), l = line(D, o), X = f => o.x0 + (o.x1 - o.x0) * at(f), f = st.ed?.f || (o.free && !st.by ? act().f : []);
  if (!s.firstChild) s.innerHTML = `${o.ax ? [6, 0, -6].map(g => `<line class="gr" x1="${o.x0}" x2="${o.x1}" y1="${o.z - g * o.k}" y2="${o.z - g * o.k}" stroke="currentColor"/><text x="${o.x0}" y="${o.z - g * o.k - 5}">${db(g, 0) || 0}</text>`).join('') + [20, 100, 1000, 10000, 20000].map((q, i) => `<text x="${X(q)}" y="${o.ty || o.h + 4}" text-anchor="${i ? i > 3 ? 'end' : 'middle' : 'start'}">${q >= 1000 ? q / 1000 + 'k' : q}</text>`).join('') : ''}<path class="ar" fill="var(--on)" opacity=".2"/><path class="li" fill="none" stroke="var(--on)" stroke-width="2.500" stroke-linejoin="round"/><g></g>`;
  $('.li', s).setAttribute('d', l); if (!o.free) $('.ar', s).setAttribute('d', `${l}V${o.z}H${o.x0}Z`);
  $('g', s).innerHTML = f.map((q, i) => { const g = /p$/.test(q[0]) ? val(D, q[1]) : q[2]; return `<circle class="pt ${st.ed && st.ed.sel === i ? 'on' : ''}" data-pt="${i}" cx="${X(q[1])}" cy="${o.z - g * o.k}" r="${st.ed && st.ed.sel === i ? 9 : 7.5}"/>`; }).join('');
}
const paint = () => { $$('[data-cv]').forEach(paintCv); PAINT.forEach(f => f()); };

// ——— редактор ———
function start(p = act()) { if (st.ed) return; st.mix = null; st.by = false; st.ed = { from: p.id, id: p.cat === 'custom' ? p.id : '', n: p.cat === 'custom' ? p.n : `${p.n}, копія`, f: p.f.map(q => [...q]), gain: p.gain, sel: 0 }; }
const sel = () => st.ed.f[st.ed.sel], S = (k, t, off) => `<div class="stp"><button class="st" style="background:none;box-shadow:none" data-do="set:${k},-1" aria-label="Менше" ${off ? 'disabled' : ''}>${ic('minus', 14)}</button><b>${t}</b><button class="st" style="background:none;box-shadow:none" data-do="set:${k},1" aria-label="Більше" ${off ? 'disabled' : ''}>${ic('plus', 14)}</button></div>`;
const filt = () => { const q = sel(), e = !q, pass = q && /p$/.test(q[0]); return `${B('kind', q ? KIND[q[0]] : '—', 'a', `style="width:124px" title="Тип фільтра" ${e ? 'disabled' : ''}`)}${S('fc', q ? hz(q[1]) : '—', e)}${S('g', q && !pass ? db(q[2]) + ' дБ' || '0 дБ' : '—', e || pass)}${S('q', q ? 'Q ' + q[3].toFixed(2).replace('.', ',') : '—', e)}${mic() ? S('vol', `Гучн. ${db(st.ed.gain) || 0}`) : ''}`; };
const plusMinus = () => `<div class="g">${I('addf', 'plus', 'Додати фільтр')}${I('rmf', 'minus', 'Прибрати фільтр', '', sel() ? '' : 'disabled')}</div>`;
const done = () => `<div class="g">${st.ed.id ? I('del', 'trash', 'Видалити пресет') : ''}${B('cancel', 'Скасувати')}${B('save', 'Зберегти', 'p')}</div>`;
const nameIn = () => `<input class="nmi" id="nm" value="${esc(st.ed.n)}" aria-label="Назва пресета" title="${esc(st.ed.n)}" maxlength="60">`;
const edWide = () => `<div class="ln">${nameIn()}<span class="mu sm" style="white-space:nowrap">Фільтрів ${st.ed.f.length} з 20 · запас ${room(goal())}</span></div><div class="ln" style="flex-wrap:wrap">${filt()}</div><div class="ln">${plusMinus()}<div class="g" style="gap:4px;margin-left:8px">${I('sel:-1', 'chevron-left', 'Попередній фільтр', 's')}<span class="sm" style="white-space:nowrap;font-weight:600">Фільтр ${sel() ? st.ed.sel + 1 : 0}</span>${I('sel:1', 'chevron-right', 'Наступний фільтр', 's')}</div><i class="w"></i>${done()}</div>`;
const edTall = (w, h) => `<h3>Редагування</h3><div class="ln">${nameIn()}</div>${cv(w, h - 22, { ax: 1 })}<div style="height:12px"></div><div class="ln" style="flex-wrap:wrap">${filt()}</div><p class="mu sm">Тягніть точки на кривій. Подвійний клік — новий фільтр, коліщатко — ширина смуги</p><i class="w"></i><div class="ln">${plusMinus()}${big() ? `<span class="mu sm" style="white-space:nowrap">${st.ed.f.length} з 20</span>` : ''}<i class="w"></i>${done()}</div>`;
function nudge(k, s) { const q = sel(); if (k === 'vol') { st.ed.gain = clamp(st.ed.gain + s, -20, 20); return; } if (!q) return; if (k === 'fc') q[1] = Math.round(clamp(q[1] * 2 ** (s / 6), 20, 20000)); if (k === 'g') q[2] = clamp(q[2] + s * .5, -12, 12); if (k === 'q') q[3] = clamp(+(q[3] * 1.15 ** s).toFixed(2), .1, 10); }
// Пульт і динаміки: зміна смуги — це фільтр на її частоті
function band(fc, kind, q, to) { start(); const f = st.ed.f; let i = f.findIndex(x => x[4] === fc || x[0] === kind && kind !== 'pk' && Math.abs(Math.log2(x[1] / fc)) < 1); if (i < 0) { if (f.length > 19) return toast('Не більше 20 фільтрів в одному пресеті'); f.push([kind, fc, 0, q, fc]); i = f.length - 1; } st.ed.sel = i; f[i][2] = clamp(f[i][2] + to, -12, 12); }

// ——— вікна поверх сторінки ———
const DLG = {
  order: () => ['Порядок обраних', `<p class="mu sm">У цьому порядку пресети гортають гарячі клавіші, стрілки й меню в треї.</p>${st.fav.map((id, i) => `<div class="or">${ic('grip', 15)}${cut(get(id).n, 'span', 'style="flex:1"')}<div class="g">${I(`up:${i}`, 'chevron-left', 'Вище', 's', (i ? '' : 'disabled') + ' style="rotate:90deg"')}${I(`star:${id}`, 'x', 'Прибрати', 's')}</div></div>`).join('') || '<p class="no">Позначте пресети зірочкою</p>'}`, B('close', 'Готово', 'p')],
  devs: () => [mic() ? 'Мікрофони' : 'Пристрої виводу', `<p class="mu sm">Equalizer APO обробляє звук лише на пристроях, де його ввімкнено.</p>${(mic() ? [MIC, 'Мікрофон веб-камери (Logitech C920)'] : [DEV, 'LG ULTRAGEAR (NVIDIA High Definition Audio)', 'Навушники (Arctis Nova 7)']).map((n, i) => `<div class="or">${cut(n, 'span', 'style="flex:1"')}<button class="tg" role="switch" aria-checked="${st.dev[i]}" aria-label="${esc(n)}" data-do="dev:${i}"></button></div>`).join('')}<p class="mu sm">Потрібні права адміністратора. Після змін Windows перезапустить звук на кілька секунд.</p>`, `${B('sel', 'Відкрити DeviceSelector')}<i class="w"></i>${B('close', 'Скасувати')}${B('close', 'Застосувати', 'p')}`],
  keys: () => ['Гарячі клавіші', [['Наступний пресет', '.'], ['Попередній пресет', ','], ['Обхід', '/'], ['Порівняти A/B', ';']].map(([n, k]) => `<div class="or"><span class="w">${n}</span><span class="kb">Ctrl</span><span class="kb">Alt</span><span class="kb">${k}</span></div>`).join('') + '<p class="mu sm">Змінюється в «Налаштуваннях»</p>', B('close', 'Готово', 'p')],
};
let toastT = 0; function toast(t) { clearTimeout(toastT); $('.toast')?.remove(); $('#win').insertAdjacentHTML('beforeend', `<div class="toast" role="status">${esc(t)}</div>`); toastT = setTimeout(() => $('.toast')?.remove(), 2400); }

// ——— дії ———
const DO = {
  pick(id) { if (st.ed) return; st.mix = null; if (id !== st.cur[st.tab]) { st.prev[st.tab] = st.cur[st.tab]; st.cur[st.tab] = id; } st.by = false; },
  star(id) { const i = st.fav.indexOf(id); i < 0 ? st.fav.push(id) : st.fav.splice(i, 1); }, cat(k) { st.cat = k; }, tab(k) { if (st.ed || k === st.tab) return; Object.assign(st, { tab: k, cat: 'all', q: '', by: false, mix: null }); D = null; },
  step(s) { const n = st.fav.length; if (n) DO.pick(st.fav[(st.fav.indexOf(st.cur.output) + +s + n + (st.fav.includes(st.cur.output) ? 0 : +(s < 0))) % n]); }, ab() { DO.pick(st.prev[st.tab]); }, order() { st.dlg = 'order'; }, keys() { st.dlg = 'keys'; }, devs() { st.dlg = 'devs'; }, close() { st.dlg = ''; }, sel(s) { if (!s) return toast('Відкриваю DeviceSelector'); const n = st.ed.f.length; if (n) st.ed.sel = (st.ed.sel + +s + n) % n; }, dev(i) { st.dev[i] = !st.dev[i]; },
  up(i) { i = +i; [st.fav[i - 1], st.fav[i]] = [st.fav[i], st.fav[i - 1]]; }, pin() { st.pin = !st.pin; }, detach() { toast('Повертаю ваш конфіг Equalizer APO'); }, by() { st.by = !st.by; st.mix = null; }, dn(k) { st.dn = k; }, exp() { toast('Експортовано'); }, imp() { toast('Імпортовано'); },
  new() { start(get('flat')); Object.assign(st.ed, { n: 'Мій пресет', f: [['pk', 1000, 0, 1]] }); }, edit() { start(); }, cancel() { st.ed = null; }, unmix() { st.mix = null; }, del() { const i = OWN.findIndex(p => p.id === st.ed.id); OWN.splice(i, 1); st.fav = st.fav.filter(x => x !== st.ed.id); if (st.cur.output === st.ed.id) st.cur.output = 'flat'; if (st.prev.output === st.ed.id) st.prev.output = 'balanced'; st.ed = null; },
  save() { const e = st.ed, p = { id: e.id || 'own' + Date.now(), cat: mic() ? 'mic' : 'custom', n: e.n.trim() || 'Мій пресет', d: 'Ваш пресет', gain: e.gain, f: e.f.map(q => q.slice(0, 4)) }, L = mic() ? PRE : OWN, i = L.findIndex(x => x.id === p.id); delete MEMO[p.id]; i < 0 ? L.push(p) : L[i] = p; st.ed = null; DO.pick(p.id); toast('Збережено'); },
  mixed() { const m = st.mix; st.ed = { from: '', id: '', n: 'Мій пресет', gain: 0, sel: 0, f: m.f }; st.mix = null; },
  addf() { if (st.ed.f.length > 19) return toast('Не більше 20 фільтрів в одному пресеті'); st.ed.f.push(['pk', 1000, 0, 1]); st.ed.sel = st.ed.f.length - 1; }, rmf() { st.ed.f.splice(st.ed.sel, 1); st.ed.sel = Math.max(0, st.ed.sel - 1); }, kind() { const k = Object.keys(KIND), q = sel(); q[0] = k[(k.indexOf(q[0]) + 1) % k.length]; }, set(a) { const [k, s] = a.split(','); nudge(k, +s); }, nav(n) { if (n !== 'sound') toast('У макеті — лише «Звук»'); else st.dlg = ''; }, theme() { st.dark = !st.dark; bar(); }, cap() {},
};
$('#win').addEventListener('click', e => { const b = e.target.closest('[data-do]'); if (!b || b.disabled) return; const [k, ...a] = b.dataset.do.split(':'); DO[k](...a); draw(); });
$('#win').addEventListener('input', e => { if (e.target.id === 'q') { st.q = e.target.value; const p = e.target.selectionStart; draw(); const q = $('#q'); q.focus(); q.setSelectionRange(p, p); } if (e.target.id === 'nm') st.ed.n = e.target.value; });
// Тягнути можна точку кривої; у «Хвилі» й без редактора — він відкриється сам
let drag = null; const spot = (s, e) => { const o = JSON.parse(s.dataset.cv), r = s.getBoundingClientRect(), z = r.width / o.w; return { x: (e.clientX - r.left) / z, y: (e.clientY - r.top) / z, o }; };
const toF = ({ x, y, o }) => [Math.round(20 * 1000 ** clamp((x - o.x0) / (o.x1 - o.x0), 0, 1)), Math.round(clamp((o.z - y) / o.k, -12, 12) * 2) / 2];
$('#win').addEventListener('pointerdown', e => { const p = e.target.closest('[data-pt]'); if (!p) return; e.preventDefault(); start(); st.ed.sel = +p.dataset.pt; drag = 1; draw(); });
addEventListener('pointermove', e => { if (!drag || drag !== 1) return; const [f, g] = toF(spot($('[data-cv]'), e)), q = sel(); q[1] = f; if (!/p$/.test(q[0])) q[2] = g; G = goal(); D = G.slice(); draw(); }); addEventListener('pointerup', () => { drag = null; });
$('#win').addEventListener('dblclick', e => { const s = e.target.closest('[data-cv]'); if (!s || !st.ed && !JSON.parse(s.dataset.cv).free) return; const [f, g] = toF(spot(s, e)); start(); if (st.ed.f.length > 19) return toast('Не більше 20 фільтрів в одному пресеті'); st.ed.f.push(['pk', f, g, 1]); st.ed.sel = st.ed.f.length - 1; draw(); });
$('#win').addEventListener('wheel', e => { if (st.ed && e.target.closest('[data-cv]')) { e.preventDefault(); nudge('q', e.deltaY > 0 ? -1 : 1); draw(); } else { const s = e.target.closest('[data-h]'); if (s) { e.preventDefault(); s.scrollLeft += e.deltaY; } } }, { passive: false });
addEventListener('keydown', e => { if (e.key === 'Escape') { if (st.dlg) st.dlg = ''; else if (st.ed) st.ed = null; else if (st.mix) st.mix = null; else return; draw(); } });

// ——— після кожного малювання: світло, краплі, прокрутка ———
const mouse = { x: -1, y: -1 }, WAS = {}, SCROLL = {}; addEventListener('pointermove', e => { mouse.x = e.clientX; mouse.y = e.clientY; }, true);
function glide(box) {
  const lt = document.createElement('i'); lt.className = 'lt'; box.prepend(lt);
  const to = (b, now) => { const n = 3; lt.classList.toggle('jump', now || !lt.classList.contains('on')); lt.classList.toggle('bad', b.dataset.bad === '1'); lt.style.width = b.offsetWidth - 2 * n + 'px'; lt.style.height = b.offsetHeight - 2 * n + 'px'; lt.style.transform = `translate(${b.offsetLeft + n}px,${b.offsetTop + n}px)`; void lt.offsetWidth; lt.classList.remove('jump'); lt.classList.add('on'); };
  box.addEventListener('pointerover', e => { const b = e.target.closest('button'); if (b && !b.disabled && box.contains(b)) to(b); else lt.classList.remove('on'); }); box.addEventListener('pointerleave', () => lt.classList.remove('on', 'press')); box.addEventListener('pointerdown', () => lt.classList.add('press')); box.addEventListener('pointerup', () => lt.classList.remove('press'));
  const b = mouse.x < 0 ? null : document.elementFromPoint(mouse.x, mouse.y)?.closest('button'); if (b && box.contains(b) && !b.disabled) { lt.style.transition = 'none'; to(b, true); lt.style.transition = ''; }
}
// Крапля їде цілою й видовжується щонайбільше на 12 px; плашка в списку (tall) не тягнеться зовсім
function drop(key, box, on, tall) {
  if (!on) { delete WAS[key]; return; } const d = document.createElement('i'); d.className = 'dr'; box.insertBefore(d, $('button,.row,.pin', box)); const [p, s] = tall ? ['top', 'height'] : ['left', 'width'], now = tall ? [on.offsetTop, on.offsetHeight] : [on.offsetLeft, on.offsetWidth, on.offsetTop], was = WAS[key]; WAS[key] = now;
  if (!tall) { d.style.top = now[2] + 'px'; d.style.height = on.offsetHeight + 'px'; if (was && was[2] !== now[2] && !still()) d.animate([{ top: was[2] + 'px' }, { top: now[2] + 'px' }], { duration: 300, easing: 'cubic-bezier(.2,.7,.2,1)' }); }
  d.style[p] = now[0] + 'px'; d.style[s] = now[1] + 'px'; if (!was || was[0] === now[0] || still()) return; const ex = tall ? 0 : Math.min(12, Math.abs(now[0] - was[0]) / 8), m = k => was[k] + (now[k] - was[k]) * .62;
  d.animate([{ [p]: was[0] + 'px', [s]: was[1] + 'px' }, { [p]: m(0) - ex / 2 + 'px', [s]: m(1) + ex + 'px', offset: .34 }, { [p]: now[0] + 'px', [s]: now[1] + 'px' }], { duration: 300, easing: 'cubic-bezier(.2,.7,.2,1)' });
}
function after() {
  $$('[data-pl]').forEach(p => drop(p.dataset.pl, p, $('.on', p))); $$('.rows').forEach(r => drop('rows' + st.tab, r, $('.row.on', r), true)); $$('.g,.pl,.nav,.caps').forEach(glide);
  $$('.scr').forEach((s, i) => { const k = st.v + st.tab + i, h = 'h' in s.dataset; const bar = document.createElement('i'); bar.className = 'bar'; if (!h && s.scrollHeight > s.clientHeight + 2) { s.after(bar); } const f = () => { SCROLL[k] = h ? s.scrollLeft : s.scrollTop; if (bar.isConnected) { bar.style.cssText = `height:${s.clientHeight ** 2 / s.scrollHeight}px;right:5px;top:${s.offsetTop + s.scrollTop * s.clientHeight / s.scrollHeight}px`; } }; if (SCROLL[k]) s[h ? 'scrollLeft' : 'scrollTop'] = SCROLL[k]; f(); s.onscroll = f; });
}
