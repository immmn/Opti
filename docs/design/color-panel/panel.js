// Панель кольорів: три варіанти над одним станом. Зміни видно на моделі одразу, окремої кнопки «Зберегти» немає.
const $ = id => document.getElementById(id), clone = o => JSON.parse(JSON.stringify(o));
const PARTS = { cooler: 'Охолодження', gpu: 'Відеокарта', ram: "Пам'ять", board: 'Плата' };
const GLOW = { cooler: 'Світло вентиляторів', gpu: 'Світло кілець', ram: 'Світло планок', board: 'Світло знаків' };
const COLORS = [['#38e6ff', 'бірюзовий'], ['#3f8bff', 'синій'], ['#8a45ff', 'фіолетовий'], ['#ff3cc0', 'рожевий'], ['#ff4b3a', 'червоний'], ['#ff9a2e', 'помаранчевий'], ['#ffd83a', 'жовтий'], ['#4df08a', 'зелений'], ['#c9f1ff', 'холодний білий'], ['#ffe9cf', 'теплий білий'], ['#ffffff', 'білий']];
const BLACK = '#1b1f26', WHITE = '#f1f3f6', GRAPH = '#4a505a', PAINTS = [[BLACK, 'чорний'], [GRAPH, 'графіт'], [SIL, 'срібло'], [WHITE, 'білий']];
const all = v => Object.fromEntries(Object.keys(PARTS).map(p => [p, clone(v)])), lamp = (...c) => ({ on: true, c }), DEF = { light: all(lamp(...AURORA)), body: all(null) };
const SETS = [
  ['aurora', 'Аврора', DEF],
  ['snow', 'Сніг', { light: all(lamp('#c9f1ff', '#3f8bff')), body: all(WHITE) }],
  ['heat', 'Жар', { light: all(lamp('#ff4b3a', '#ff9a2e')), body: { ...all(null), ram: BLACK } }],
  ['mint', "М'ята", { light: all(lamp('#4df08a', '#38e6ff')), body: { cooler: WHITE, gpu: WHITE, ram: WHITE, board: GRAPH } }],
  ['steel', 'Сталь', { light: all(lamp('#ffe9cf')), body: { cooler: GRAPH, gpu: SIL, ram: SIL, board: GRAPH } }],
  ['quiet', 'Тиша', { light: all({ on: false, c: AURORA }), body: { ...all(null), ram: BLACK } }],
];
const ABOUT = { 1: 'Панель праворуч, на місці подробиць. Вибираєте деталь у списку, тоді її світло й корпус.', 2: 'Панелі немає. Натискаєте саму деталь: на світлі відкриється світло, на корпусі — корпус.', 3: 'Замість карток унизу — набори зі справжнім виглядом ПК. Під ними — кольори кожної деталі.' };
const PATHS = { home: 'M3 9l9-7 9 7v11a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2zM9 22V12h6v10', sl: 'M4 21v-7M4 10V3M12 21v-9M12 8V3M20 21v-5M20 12V3M1 14h6M9 8h6M17 16h6', pad: 'M6 11h4M8 9v4M15 12h.01M18 10h.01M17.3 5H6.7a4 4 0 0 0-4 3.6l-.9 8a2.5 2.5 0 0 0 4.6 1.6L8 16h8l1.6 2.2a2.5 2.5 0 0 0 4.6-1.6l-.9-8a4 4 0 0 0-4-3.6z', bin: 'M3 6h18M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6M10 11v6M14 11v6M9 6V3h6v3', cpu: 'M6 4h12a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2zM9 9h6v6H9zM9 1v3M15 1v3M9 20v3M15 20v3M20 9h3M20 14h3M1 9h3M1 14h3', pow: 'M18.4 6.6a9 9 0 1 1-12.8 0M12 2v10', box: 'M21 16V8l-9-5-9 5v8l9 5zM3.3 7L12 12l8.7-5M12 22V12', pal: 'M12 2a10 10 0 1 0 0 20c1 0 1.7-.8 1.7-1.7 0-1-.9-1.2-.9-2.3 0-.9.8-1.6 1.7-1.6h2A5.5 5.5 0 0 0 22 11C22 6 17.500 2 12 2zM13.500 6.500h.01M17.500 10.500h.01M8.500 7.500h.01M6.500 12.500h.01', x: 'M18 6L6 18M6 6l12 12', down: 'M6 9l6 6 6-6', plus: 'M12 5v14M5 12h14', ok: 'M20 6L9 17l-5-5', eye: 'M2 12c5-8 15-8 20 0-5 8-15 8-20 0zM12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6z' };
const ic = (n, s = 20) => `<svg class="ic" width="${s}" height="${s}" viewBox="0 0 24 24" aria-hidden="true"><path d="${PATHS[n]}"/></svg>`;

const st = { v: 1, open: false, part: 'gpu', kind: 'light', pop: false, slot: 0, own: '', same: false, look: clone(DEF) };
const dark = h => { const [r, g, b] = linear(h); return .21 * r + .72 * g + .07 * b < .179; };
const lit = p => st.look.light[p], bodyCss = p => st.look.body[p] || (p === 'ram' ? `linear-gradient(135deg,#dfe4ec 50%,${BLACK} 50%)` : BLACK);
const changed = p => JSON.stringify([lit(p), st.look.body[p]]) !== JSON.stringify([DEF.light[p], null]), any = () => Object.keys(PARTS).some(changed);

// ——— Зміни ———
function light(p, f) { for (const q of st.same ? Object.keys(PARTS) : [p]) { if (q !== p) st.look.light[q] = clone(lit(p)); f(st.look.light[q]); } }
const setColor = (kind, p, hex) => kind === 'body' ? st.look.body[p] = hex === BLACK && p !== 'ram' ? null : hex : light(p, l => { l.on = true; l.c[st.slot] = hex; });
const nowColor = (kind, p) => kind === 'body' ? st.look.body[p] || BLACK : lit(p).c[st.slot] || lit(p).c[0];

// ——— Частини, спільні для варіантів ———
const btn = (a, label, html = '', cls = '', more = '') => `<button class="${cls}" data-a="${a}" ${label ? `aria-label="${label}" title="${label}"` : ''} ${more}>${html}</button>`;
const sw = (a, on, label) => `<button class="sw" role="switch" data-a="${a}" aria-checked="${!!on}" aria-label="${label}"><i></i></button>`;
const chip = p => `<u class="${lit(p).on ? '' : 'no'}" data-s="light.${p}" style="--c:${cssBlend(lit(p).c)}"></u>`, block = p => `<u class="b" data-s="body.${p}" style="--c:${bodyCss(p)}"></u>`;
function dots(kind, p) {
  const list = kind === 'body' ? PAINTS : COLORS, now = kind === 'body' ? st.look.body[p] : nowColor(kind, p), dim = kind === 'light' && !lit(p).on, own = now && !list.some(([c]) => c === now), key = `${kind}.${p}`;
  const base = kind === 'body' && p === 'ram' ? btn(`c.${key}.`, 'типовий: біло-чорний', '', 'd', `style="--c:${bodyCss('zz').replace(BLACK, `linear-gradient(135deg,#dfe4ec 50%,${BLACK} 50%)`)}" aria-pressed="${!now}"`) : '';
  return `<div class="dots" role="group" aria-label="${kind === 'body' ? 'Колір корпусу' : 'Колір світла'}">${base}${list.map(([c, n]) => btn(`c.${key}.${c}`, n, '', 'd', `style="--c:${c}" aria-pressed="${!dim && (now === c || (kind === 'body' && p !== 'ram' && !now && c === BLACK))}"`)).join('')}${btn(`own.${key}`, 'свій колір', ic('plus', 18), `d own${own && dark(now) ? ' dk' : ''}`, `data-own="${key}" aria-expanded="${st.own === key}" aria-pressed="${!!own && !dim}" ${own ? `style="--c:${now}"` : ''}`)}</div>${st.own === key ? picker(kind, p) : ''}`;
}
const HUES = `linear-gradient(90deg,${[0, 60, 120, 180, 240, 300, 360].map(h => `hsl(${h} 90% 58%)`).join()})`;
const lightG = (h, s) => `linear-gradient(90deg,#000,${hsl(h, s, .25)},${hsl(h, s, .5)},${hsl(h, s, .75)},#fff)`;
function picker(kind, p) { const c = nowColor(kind, p), [h, s, l] = toHsl(c); return `<div class="pick" data-pick="${kind}.${p}" data-h="${h}"><span id="lh">Тон</span><input type="range" min="0" max="359" value="${h | 0}" data-r="h" aria-labelledby="lh" style="--g:${HUES}"><span id="ll">Світлість</span><input type="range" min="${kind === 'body' ? 4 : 25}" max="98" value="${l * 100 | 0}" data-r="l" aria-labelledby="ll" style="--g:${lightG(h, Math.max(s, .5))}"><label for="hx">Код</label><input class="hex" id="hx" data-r="hex" maxlength="7" spellcheck="false" autocomplete="off" value="${c}"></div>`; }
const tone = p => { const c = lit(p).c, two = c.length > 1; return `<div class="two" role="group" aria-label="Кольори світла">${c.map((h, i) => btn(`slot.${i}`, '', `<u data-s="slot.${p}.${i}" style="--c:${h}"></u>${two ? (i ? 'Другий' : 'Перший') : 'Один колір'}`, '', `aria-pressed="${st.slot === i}"`)).join('')}${two ? btn(`one.${p}`, 'Прибрати другий колір', ic('x', 14), 'cut') : btn(`two.${p}`, '', `${ic('plus', 15)}Другий`)}</div>`; };
const lightBox = p => `<section class="sec"><div class="rw"><h3>${GLOW[p]}</h3>${sw(`on.${p}`, lit(p).on, GLOW[p])}</div>${lit(p).on ? tone(p) + dots('light', p) : ''}</section>`;
const bodyBox = p => `<section class="sec"><h3>Корпус</h3>${dots('body', p)}</section>`;
const NOTE = '<p class="nt">Цифри стану на платі й попередження лишаються своїх кольорів. Довжина смужок на відеокарті й пам\'яті й далі показує навантаження.</p>';
const same = () => `<div class="rw all"><span>Однакове світло всюди</span>${sw('same', st.same, 'Однакове світло всюди')}</div>`;
const head = (t, x = '') => `<div class="hd"><h2>${t}</h2>${x}${btn('close', 'Закрити', ic('x', 16), 'x')}</div>`;
const undo = () => any() ? btn('reset', '', 'Повернути все', 'lk') : '';

// ——— Варіанти ———
const VIEW = {
  1: () => `<aside class="glass pan side" role="dialog" aria-label="Кольори">${head('Кольори', undo())}<div class="scr">${same()}${Object.entries(PARTS).map(([p, n]) => `<div class="it${st.part === p ? ' on' : ''}">${btn(`part.${p}`, '', `<span>${n}</span>${chip(p)}${block(p)}${ic('down', 16)}`, '', `aria-expanded="${st.part === p}" data-part="${p}"`)}${st.part === p ? `<div class="ed">${lightBox(p)}${bodyBox(p)}${changed(p) ? `<div>${btn(`back.${p}`, '', 'Повернути типові', 'lk')}</div>` : ''}</div>` : ''}</div>`).join('')}<div style="padding:12px 6px 0">${NOTE}</div></div></aside>`,
  2: () => `${Object.entries(PARTS).map(([p, n]) => btn(`zone.${p}`, '', `${chip(p)}${block(p)}${n}`, 'glass zone', `data-zone="${p}" data-part="${p}" aria-expanded="${st.pop && st.part === p}"`)).join('')}${st.pop ? pop2(st.part) : ''}`,
  3: () => `<aside class="glass pan low" role="dialog" aria-label="Кольори">${head('Кольори', `<span class="nt" style="margin-right:auto">${SETS.some(s => is(s[2])) ? '' : 'Свій набір'}</span>${undo()}`).replace('<h2>', '<h2 style="flex:none">')}<div class="sets" role="group" aria-label="Готові набори">${SETS.map(([k, n, l]) => `<button class="set" data-a="set.${k}" aria-pressed="${is(l)}"><canvas data-set="${k}" aria-hidden="true"></canvas>${n}</button>`).join('')}</div><div class="fine">${Object.entries(PARTS).map(([p, n]) => `<div data-part="${p}"><span>${n}</span>${btn(`fine.light.${p}`, `${n}: світло`, chip(p), 'c', `aria-expanded="${st.pop && st.part === p && st.kind === 'light'}"`)}${btn(`fine.body.${p}`, `${n}: корпус`, block(p), 'c', `aria-expanded="${st.pop && st.part === p && st.kind === 'body'}"`)}</div>`).join('')}<div class="all"><span>Світло</span>${sw('lights', Object.keys(PARTS).some(p => lit(p).on), 'Уся підсвітка')}</div></div></aside>${st.pop ? `<div class="glass pan pop" role="dialog" aria-label="${PARTS[st.part]}">${head(`${PARTS[st.part]}: ${st.kind === 'light' ? 'світло' : 'корпус'}`).replace('"close"', '"shut"')}${st.kind === 'light' ? lightBox(st.part) + same() : bodyBox(st.part)}</div>` : ''}`,
};
const is = l => JSON.stringify(l) === JSON.stringify(st.look);
// Поле: ліворуч-праворуч — тон, вгору-вниз — від білого до темного
const LOW = { light: .3, body: .05 }, SAT = { light: .95, body: .55 };
function pop2(p) {
  const k = st.kind, l = lit(p), c = k === 'body' ? [nowColor(k, p)] : l.c, s = SAT[k] * 100;
  const f = `<div class="fld" data-fld style="background:linear-gradient(90deg,${[0, 60, 120, 180, 240, 300, 360].map(h => `hsl(${h} ${s}% 50%)`).join()});${k === 'light' && !l.on ? 'opacity:.35' : ''}"><i style="background:linear-gradient(#fff,#fff0 50%,rgb(0 0 0/${k === 'body' ? .9 : .4}))"></i>${c.map((h, i) => `<button class="knob${dark(h) ? ' dk' : ''}" data-knob="${i}" data-a="knob.${i}" style="--c:${h};${spot(k, h)}" aria-label="${c.length > 1 ? (i ? 'Другий колір' : 'Перший колір') : 'Колір'}: ${h}. Стрілки змінюють тон і світлість">${c.length > 1 ? i + 1 : ''}</button>`).join('')}</div>`;
  return `<div class="glass pan pop" role="dialog" aria-label="${PARTS[p]}: колір">${head(PARTS[p], changed(p) ? btn(`back.${p}`, '', 'Типові', 'lk') : '').replace('"close"', '"shut"')}<div class="two" role="group" aria-label="Що фарбувати">${btn('kind.light', '', 'Світло', '', `aria-pressed="${k === 'light'}"`)}${btn('kind.body', '', 'Корпус', '', `aria-pressed="${k === 'body'}"`)}</div>${f}${k === 'body' ? `<div class="dots">${dots('body', p).match(/<button.*?<\/button>/g).filter(b => !b.includes('data-own')).join('')}</div>` : ''}<div class="rw"><label for="hx" style="flex:1">Код</label><input class="hex" id="hx" data-r="hex2" maxlength="7" spellcheck="false" autocomplete="off" value="${nowColor(k, p)}"></div>${k === 'light' ? `<div class="rw"><span>Два кольори</span>${sw(`${l.c.length > 1 ? 'one' : 'two'}.${p}`, l.c.length > 1, 'Два кольори')}</div><div class="rw"><span>Світиться</span>${sw(`on.${p}`, l.on, GLOW[p])}</div><div class="two">${btn(`spread.${p}`, '', 'Таке світло всюди')}</div>` : ''}</div>`;
}
const spot = (k, hex) => { const [h, , l] = toHsl(hex), y = l >= .5 ? (1 - l) : .5 + (.5 - l) / (.5 - LOW[k]) * .5; return `left:${h / 3.6}%;top:${Math.min(1, Math.max(0, y)) * 100}%`; };
const fromSpot = (k, x, y) => hsl(x * 359.9, SAT[k], y <= .5 ? 1 - y : .5 - (y - .5) * 2 * (.5 - LOW[k]));

// ——— Показ ———
let scene, moved = false; 
const WHERE = { cooler: [16.8, -3, 6.6], gpu: [3.1, 17.4, 0], ram: [16.5, 6.5, 2.6], board: [21.2, 13.6, 0] };
let shift = [0, 0, 1];
function layout() {
  const s = $('stage'), w = s.clientWidth, h = s.clientHeight, r = Math.min(2, devicePixelRatio || 1); if (scene.w !== w || scene.h !== h || scene.r !== r) { scene.w = w; scene.h = h; $('ring').width = Math.round(w * r); $('ring').height = Math.round(h * r); scene.size(w, h, r); scene.draw(); }
  // Модель відступає від панелі рівно настільки, скільки треба, і меншає лише у вузькому вікні
  const low = st.open && st.v === 3, side = st.open && (st.v === 1 || (low && st.pop) ? 1 : st.v === 2 && st.pop ? (st.part === 'gpu' ? -1 : 1) : 0); shift = [0, 0, 1];
  let up = 0; if (low) { up = $('ui').querySelector('.low').offsetHeight - 96; shift = [0, -up * .45, Math.max(.6, (h - up) / h)]; }
  if (side) { const room = w - 304, wide = (BOX[2] - BOX[0]) * scene.f, k = Math.min(shift[2], room / wide), free = (w - wide * k) / 2; shift = [-side * Math.max(0, 304 - free), shift[1], k]; } $('win').querySelector('.tools').style.transform = up ? `translateY(${-up}px)` : '';
  const t = `translate(${shift[0]}px,${shift[1]}px) scale(${shift[2]})`;
  s.style.transform = t; $('cards').classList.toggle('gone', low); place();
}
function place() { // позначки й вікно біля деталі
  const W = $('win').clientWidth, H = $('win').clientHeight, s = $('stage'); document.querySelectorAll('.zone').forEach(z => { let [x, y] = scene.at(...WHERE[z.dataset.zone]); const cx = s.clientWidth / 2, cy = s.clientHeight * .45; x = cx + (x - cx) * shift[2] + shift[0]; y = cy + (y - cy) * shift[2] + shift[1]; z.style.left = Math.min(W - 80, Math.max(170, s.offsetLeft + x)) + 'px'; z.style.top = s.offsetTop + y + 'px'; });
  const p = $('ui').querySelector('.pop'); if (!p) return; const w = p.offsetWidth, h = p.offsetHeight; let x, y;
  if (st.v === 2) { const z = $('ui').querySelector(`[data-zone="${st.part}"]`); x = st.part === 'gpu' ? 96 : W; y = parseFloat(z.style.top) - h / 2; y = Math.max(st.part === 'gpu' ? 118 : 66, Math.min(y, H - h - (st.part === 'gpu' ? 176 : 124))); }
  else { x = W; y = $('ui').querySelector('.low').offsetTop - h - 10; }
  p.style.left = Math.max(96, Math.min(W - w - 14, x)) + 'px'; p.style.top = Math.max(12, Math.min(H - h - 14, y)) + 'px';
}
// Повна перебудова: лише коли змінилася будова. Фокус лишається на тій самій кнопці
function render(focus) {
  const f = document.activeElement, key = focus || f?.dataset?.a, scroll = $('ui').querySelector('.scr')?.scrollTop, ui = $('ui'), was = ui.querySelector('.side,.low') && !moved;
  document.querySelectorAll('.mock [data-v]').forEach(b => b.setAttribute('aria-pressed', +b.dataset.v === st.v)); $('about').textContent = ABOUT[st.v];
  $('open').setAttribute('aria-expanded', st.open); $('open').innerHTML = st.open && st.v === 2 ? `${ic('ok')}Готово` : `${ic('pal')}Кольори`; $('hint').hidden = !(st.open && st.v === 2 && !st.pop); $('undo').hidden = !(st.open && st.v === 2 && any());
  ui.classList.toggle('fresh', moved || !ui.firstChild); ui.classList.toggle('newpop', !ui.querySelector('.pop')); ui.innerHTML = st.open ? VIEW[st.v]() : ''; const pan = ui.querySelector('.side,.low'); if (pan && !was && !calm.matches) { pan.classList.add('away'); pan.offsetWidth; pan.classList.remove('away'); } moved = false;
  if (scroll) ui.querySelector('.scr') && (ui.querySelector('.scr').scrollTop = scroll); thumbs(); layout(); sync();
  const slid = pan && !was && !calm.matches; // поки панель ще невидима, фокус на неї не стає
  const at = () => (ui.querySelector(`[data-a="${CSS.escape(key)}"]`) || (focus && ui.querySelector(focus)))?.focus({ preventScroll: focus === undefined || slid }); if (key) slid ? setTimeout(at, 60) : at();
  $('stage').style.cursor = st.open && st.v === 2 ? 'pointer' : '';
}
// Легке оновлення: кольори зразків і модель
function sync() {
  document.querySelectorAll('[data-s]').forEach(e => { const [k, p, i] = e.dataset.s.split('.'); e.style.setProperty('--c', k === 'light' ? cssBlend(lit(p).c) : k === 'slot' ? lit(p).c[i] : bodyCss(p)); if (k === 'light') e.classList.toggle('no', !lit(p).on); });
  scene.dirty = true; stale = true; aim(hov); if (ready) cardsDraw();
}
let hov = null, shown, stale = true, ready = false;
function aim(p) { hov = p; const want = st.open ? (st.v === 2 && st.pop ? st.part : p) : null; if (want === shown) return; shown = want; scene.outline($('ring'), want); }
function cardsDraw() { document.querySelectorAll('#cards canvas').forEach(c => { const n = c.dataset.n, i = scene.img(n), g = c.getContext('2d'), k = Math.min(128 / i.width, 112 / i.height); c.width = 128; c.height = 112; g.imageSmoothingQuality = 'high'; g.drawImage(i, (128 - i.width * k) / 2, (112 - i.height * k) / 2, i.width * k, i.height * k); }); }
const small = {}; function thumbs() { // маленький ПК у кожному наборі — та сама модель у його кольорах
  document.querySelectorAll('[data-set]').forEach(c => { const l = SETS.find(s => s[0] === c.dataset.set)[2], k = c.dataset.set; if (!small[k]) { const s = new Scene(canvas(1, 1), l); s.size(300, 212); s.draw(); small[k] = s.cv; } c.width = 300; c.height = 212; c.getContext('2d').drawImage(small[k], 0, 0); });
}

// ——— Дії ———
function toggle(on, focus = true) { if (st.open === on) return; st.open = on; st.pop = false; st.own = ''; if (on) moved = true; if (!on && !calm.matches) { const p = $('ui').querySelector('.side,.low'); if (p) { p.classList.add('away'); p.inert = true; $('open').setAttribute('aria-expanded', false); scene.w = 0; layout(); aim(null); $('open').focus(); setTimeout(() => !st.open && render(), 300); return; } } render(on && focus ? (st.v === 1 ? `part.${st.part}` : st.v === 2 ? 'zone.cooler' : 'set.aurora') : undefined); if (!on) $('open').focus(); }
const shut = () => { const a = st.v === 2 ? `zone.${st.part}` : `fine.${st.kind}.${st.part}`; st.pop = false; st.own = ''; render(a); };
const ACT = {
  close: () => toggle(false), shut, same: () => { st.same = !st.same; if (st.same) light(st.part, () => { }); }, reset: () => { st.look = clone(DEF); st.slot = 0; st.own = ''; },
  part: p => { st.part = st.part === p ? '' : p; st.slot = 0; st.own = ''; }, back: p => { st.look.light[p] = clone(DEF.light[p]); st.look.body[p] = null; st.slot = 0; st.own = ''; },
  on: p => { const v = !lit(p).on; light(p, l => l.on = v); }, one: p => { st.slot = 0; light(p, l => l.c = [l.c[0]]); }, two: p => light(p, l => { if (l.c.length < 2) l.c = [l.c[0], l.c[0] === '#ff3cc0' ? '#38e6ff' : '#ff3cc0']; st.slot = 1; }),
  slot: i => st.slot = +i, c: (k, p, hex) => k === 'body' ? st.look.body[p] = hex === BLACK && p !== 'ram' ? null : hex || null : setColor(k, p, hex), own: (k, p) => st.own = st.own === `${k}.${p}` ? '' : `${k}.${p}`,
  zone: p => { if (st.pop && st.part === p) return shut(); st.part = p; st.pop = true; st.slot = 0; return render('knob.0'); }, kind: k => { st.kind = k; st.slot = 0; }, knob: i => st.slot = +i, spread: p => Object.keys(PARTS).forEach(q => st.look.light[q] = clone(lit(p))),
  set: k => { st.look = clone(SETS.find(s => s[0] === k)[2]); st.pop = false; st.slot = 0; st.same = false; }, lights: () => { const v = !Object.keys(PARTS).some(p => lit(p).on); Object.keys(PARTS).forEach(p => lit(p).on = v); },
  fine: (k, p) => { if (st.pop && st.part === p && st.kind === k) return shut(); Object.assign(st, { part: p, kind: k, pop: true, slot: 0, own: '' }); return render('.pop .d'); },
};
document.addEventListener('click', e => {
  const v = e.target.closest('[data-v]'); if (v) { Object.assign(st, { v: +v.dataset.v, pop: false, own: '', part: st.part || 'gpu', kind: 'light' }); moved = true; return render(); }
  if (e.target.closest('#open')) return toggle(!st.open); if (e.target.closest('#undo')) { ACT.reset(); return render(); }
  const b = e.target.closest('[data-a]'); if (!b) return; const [a, ...x] = b.dataset.a.split('.'); if (a === 'knob') return; const r = ACT[a](...x); if (!['close', 'shut', 'zone', 'fine'].includes(a)) render(a === 'one' || a === 'two' ? (document.activeElement.classList.contains('sw') ? `${a === 'one' ? 'two' : 'one'}.${x[0]}` : undefined) : undefined); return r;
});
document.addEventListener('keydown', e => {
  if (e.key === 'Escape' && st.open) { e.preventDefault(); return st.own ? (st.own = '', render()) : st.pop ? shut() : toggle(false); }
  const k = e.target.closest?.('.knob'), d = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[e.key]; if (!k || !d) return; e.preventDefault(); const n = e.shiftKey ? 5 : 1.5, at = [parseFloat(k.style.left), parseFloat(k.style.top)].map((v, i) => Math.min(100, Math.max(0, v + d[i] * n))); drag(k, at[0] / 100, at[1] / 100);
});
function drag(k, x, y) { st.slot = +k.dataset.knob; const hex = fromSpot(st.kind, x, y), off = st.kind === 'light' && !lit(st.part).on; k.style.left = x * 100 + '%'; k.style.top = y * 100 + '%'; k.style.setProperty('--c', hex); k.classList.toggle('dk', dark(hex)); k.setAttribute('aria-label', k.getAttribute('aria-label').replace(/#\w+/, hex)); setColor(st.kind, st.part, hex); $('hx').value = hex; $('undo').hidden = false; if (off) return render(); sync(); }
document.addEventListener('pointerdown', e => {
  const f = e.target.closest('[data-fld]'); if (!f) return; e.preventDefault(); const r = f.getBoundingClientRect(), to = e => [Math.min(1, Math.max(0, (e.clientX - r.left) / r.width)), Math.min(1, Math.max(0, (e.clientY - r.top) / r.height))];
  const near = () => { const ks = [...$('ui').querySelectorAll('.knob')], [x] = to(e); return e.target.closest('.knob') || ks.sort((a, b) => Math.abs(parseFloat(a.style.left) / 100 - x) - Math.abs(parseFloat(b.style.left) / 100 - x))[0]; }; const i = near().dataset.knob, knob = () => $('ui').querySelector(`[data-knob="${i}"]`); knob().focus();
  const go = e => drag(knob(), ...to(e)); go(e); const end = () => { removeEventListener('pointermove', go); removeEventListener('pointerup', end); render(`knob.${i}`); }; addEventListener('pointermove', go); addEventListener('pointerup', end);
});
document.addEventListener('input', e => {
  const r = e.target.dataset.r; if (!r) return; const box = e.target.closest('[data-pick]'), [k, p] = box ? box.dataset.pick.split('.') : [st.kind, st.part]; let hex;
  if (r.startsWith('hex')) { const v = '#' + e.target.value.replace(/^#/, '').toLowerCase(), ok = /^#[0-9a-f]{6}$/.test(v); e.target.setAttribute('aria-invalid', !ok); if (!ok) return; hex = v; if (box) { const [h, , l] = toHsl(hex); box.dataset.h = h; box.querySelector('[data-r=h]').value = h; const L = box.querySelector('[data-r=l]'); L.value = l * 100; L.style.setProperty('--g', lightG(h, .8)); } }
  else { const [, s] = toHsl(nowColor(k, p)), h = +box.querySelector('[data-r=h]').value, l = box.querySelector('[data-r=l]').value / 100; hex = hsl(h, Math.max(s, k === 'body' ? .5 : .9), Math.min(l, r === 'h' ? .8 : 1)); box.querySelector('[data-r=l]').style.setProperty('--g', lightG(h, .8)); box.querySelector('.hex').value = hex; }
  setColor(k, p, hex); box?.parentElement.querySelectorAll('.d').forEach(b => { const o = b.hasAttribute('data-own'); b.setAttribute('aria-pressed', o); if (o) { b.style.setProperty('--c', hex); b.classList.toggle('dk', dark(hex)); } }); sync();
});
document.addEventListener('change', e => { if (e.target.dataset.r) render(); });
document.addEventListener('mouseover', e => { if (st.open && e.target !== $('pc')) aim(e.target.closest('[data-part]')?.dataset.part || null); }); document.addEventListener('focusin', e => { if (st.open) aim(e.target.closest('[data-part]')?.dataset.part || null); });
const under = e => { const r = $('pc').getBoundingClientRect(); return scene.hit((e.clientX - r.left) * scene.w / r.width, (e.clientY - r.top) * scene.h / r.height); };
$('pc').onmousemove = e => { if (st.open) { const h = under(e); aim(h?.part || null); $('pc').style.cursor = h ? 'pointer' : ''; } else $('pc').style.cursor = ''; };
$('pc').onclick = e => { const h = st.open && under(e); if (!h) { if (st.open && st.pop) shut(); return; } st.slot = 0; if (st.v === 1) { st.part = h.part; st.own = ''; render(`part.${h.part}`); } else { Object.assign(st, h, { pop: true, own: '' }); render(st.v === 2 ? 'knob.0' : '.pop .d'); } };

// ——— Запуск ———
$('rail').innerHTML = ['eye', 'home', 'sl', 'pad', 'bin', 'cpu', 'pow', 'box', 'pal'].map(n => `<span>${ic(n)}</span>`).join('');
$('cards').innerHTML = [['cpu', 'Процесор', '32%'], ['ram', "Пам'ять", '62%'], ['gpu', 'Відеокарта', '36%'], ['nvme', 'Диск C:', '330 ГБ'], ['nvme', 'Диск D:', '830 ГБ']].map(([n, t, v]) => `<div class="glass"><canvas data-n="${n}"></canvas><span><small>${t}</small><b>${v}</b></span></div>`).join('');
// Стан з адреси: #v=2&open=1&part=gpu&pop=1&kind=body&set=snow&off=1&light=ff4b3a,ff9a2e&body=f1f3f6&own=body
function fromHash() {
  const q = new URLSearchParams(location.hash.slice(1)), g = k => q.get(k); st.v = +g('v') || 1; st.open = g('open') === '1'; st.part = g('part') || 'gpu'; st.kind = g('kind') || 'light'; st.pop = g('pop') === '1'; if (g('set')) st.look = clone(SETS.find(s => s[0] === g('set'))[2]);
  const who = g('all') ? Object.keys(PARTS) : [st.part]; for (const p of who) { if (g('light')) st.look.light[p] = lamp(...g('light').split(',').map(c => '#' + c)); if (g('body')) st.look.body[p] = '#' + g('body'); if (g('off')) lit(p).on = false; } if (g('own')) st.own = `${g('own')}.${st.part}`; st.same = g('same') === '1';
}
loadLayers().then(() => {
  fromHash(); scene = new Scene($('pc'), st.look, true); Object.defineProperty(scene, 'look', { get: () => st.look }); ready = true; render(); new ResizeObserver(() => layout()).observe($('win'));
  let last = 0; const loop = t => { requestAnimationFrame(loop); const dt = Math.min(.1, (t - last) / 1000); last = t; scene.spun = !calm.matches; if (scene.spun) scene.turn += dt * 48; else if (!stale && !scene.dirty) return; stale = false; scene.draw(); }; requestAnimationFrame(loop);
});
