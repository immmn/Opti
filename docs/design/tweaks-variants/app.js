// Сторінка «Оптимізація»: п'ять варіантів над одним станом. Справжній перелік оптимізацій і кольори очей — у data.js.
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
// Чого на цьому вигаданому ПК увімкнути не можна й чому
const BLOCK = { copilot: 'Тут Copilot — окрема програма: її можна видалити в «Програмах»', svc_bluetooth: 'Є Bluetooth — служби потрібні' };
const byId = Object.fromEntries(TW.map(t => [t.id, t]));
var st = {
  v: 0, part: 'cpu', eye: 'tide', dark: false, open: false, only: '', point: true, busy: false, few: false, done: 0, profile: '',
  on: new Set('power_plan menu_delay game_mode startup_delay ads ad_id show_ext web_search no_ducking windowed_opt dark_mode'.split(' ')), pend: new Set(['game_dvr', 'diagtrack']),
};
const want = id => st.on.has(id) !== st.pend.has(id);
const of = p => TW.filter(t => t.part === p).sort((a, b) => !!BLOCK[a.id] - !!BLOCK[b.id] || b.rec - a.rec), recs = l => l.filter(t => t.rec && !BLOCK[t.id]);
// Лічильники й світло показують те, що вже діє; позначене діє лише після «Застосувати»
const share = p => { const r = recs(of(p)); return r.filter(t => st.on.has(t.id)).length / r.length; };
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
  const vars = { ink: p.text, mu: p['text-2'], ln: p.outline, raised: p.raised, hover: p.hover, track: p['ring-lit'], inv: p.invert, 'inv-t': p['invert-text'], on: '#' + s.accent, off: `color-mix(in srgb,${p['text-3']} ${st.dark ? 45 : 80}%,transparent)`, 'off-l': p['text-3'], dis: p['disabled-fill'], disk: p['disabled-knob'], bgt: p['bg-text'], bgm: p['bg-text-2'], ok: `color-mix(in srgb,${p.ok} 55%,${p.text})`, tag: `color-mix(in srgb,#${s.accent} ${st.dark ? 40 : 72}%,${p.text})`, glow: '#' + e.dark.accent, knob: st.dark ? '#10202c' : '#fff', dim: st.dark ? .62 : 1,
    pend: st.dark ? `color-mix(in srgb,${p.raised} 75%,transparent)` : `color-mix(in srgb,#${s.accent} 9%,transparent)`, gl: st.dark ? 'linear-gradient(150deg,#ffffff33,#ffffff12 45%,#ffffff21)' : 'linear-gradient(150deg,#ffffffd1,#ffffff8f 50%,#ffffffb8)', sh: st.dark ? 'inset 1.5px 1.5px 1px #ffffff78,inset -1px -1px 1px #ffffff3d,0 14px 34px #020c2459' : 'inset 1.5px 1.5px 1px #fff,inset -1px -1px 1px #ffffffb3,0 0 0 1px #1b45681a,0 12px 30px #1b456829' };
  for (const [k, v] of Object.entries(vars)) w.style.setProperty('--' + k, v);
  w.className = `win v${st.v + 1}`;
  w.innerHTML = `${sky(s.sky)}<div class="gl rail">${RAIL.map(n => `<span${n === 'sl' ? ' class="on"' : ''}>${ic(n)}</span>`).join('')}</div>${PAGES[st.v]()}<div class="wc" aria-hidden="true"><span><svg viewBox="0 0 12 12"><path d="M1 6h10"/></svg></span><span><svg viewBox="0 0 12 12"><path d="M1.5 1.5h9v9h-9z"/></svg></span><span><svg viewBox="0 0 12 12"><path d="M1.5 1.5l9 9M10.5 1.5l-9 9"/></svg></span></div>`;
  show(st.part); lists(); sync();
  const sc = $('#scroll'); if (sc) { sc.onscroll = spy; if (st.part !== 'cpu') sc.scrollTop = $('#s-' + st.part).offsetTop - 6; spy(); }
  $$('#variants button').forEach((b, i) => b.setAttribute('aria-pressed', i === st.v)); $$('#mode button').forEach(b => b.setAttribute('aria-pressed', !!b.dataset.dark === st.dark)); $$('#eyes button').forEach(b => b.setAttribute('aria-pressed', b.dataset.eye === st.eye));
  $('#about').textContent = VARIANTS[st.v][1];
}
// Вибрана деталь: заголовок, рядки, модель
function show(p) {
  st.part = p; $$('[data-part]').forEach(b => b.setAttribute('aria-current', b.dataset.part === p));
  if ($('#head')) { $('#head').innerHTML = headText(p); $('#rows').innerHTML = `<div class="swap">${rows(p)}</div>`; $('#rows').scrollTop = 0; }
  const m = $('#model'); if (!m) return; $$('img', m).forEach(i => { i.className = 'out'; setTimeout(() => i.remove(), 460); });
  m.append(Object.assign(new Image(), { alt: '', src: url(`m-${MODEL[p] ?? 9}-${st.eye}`) }));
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
  $$('[data-pic]').forEach(x => x.style.setProperty('--lit', share(x.dataset.pic)));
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
  else if (d.part && st.v === 2) return $('#scroll').scrollTo({ top: $('#s-' + d.part).offsetTop - 6, behavior: matchMedia('(prefers-reduced-motion:reduce)').matches ? 'auto' : 'smooth' });
  else if (d.part) show(d.part);
  else if ('only' in d) { st.only = d.only; lists(); }
  else if (d.open) { st.part = d.open; st.open = true; paint(); $('[data-back]').focus({ focusVisible: false }); return; }
  else if ('back' in d) { st.open = false; paint(); $(`[data-open="${st.part}"]`).focus({ focusVisible: false }); return; }
  else if (d.rec) { recs(of(d.rec)).forEach(t => set(t.id, true)); st.profile = ''; st.done = 0; }
  else if (d.prof) { const p = PROF.find(x => x.id === d.prof); st.pend.clear(); (p.on || recs(TW).map(t => t.id)).forEach(id => set(id, true)); p.off.forEach(id => set(id, false)); st.profile = d.prof; st.done = 0; }
  else if ('few' in d) { st.few = !!d.few; st.part = 'cpu'; paint(); $(`[data-few="${d.few}"]`).focus({ focusVisible: false }); return; }
  else if ('point' in d) st.point = !st.point;
  else if ('reset' in d) { st.pend.clear(); st.profile = ''; }
  else if ('apply' in d) { st.busy = true; setTimeout(() => { st.done = st.pend.size; st.pend.forEach(id => st.on.has(id) ? st.on.delete(id) : st.on.add(id)); st.pend.clear(); st.busy = false; st.profile = ''; lists(); sync(); }, 1100); }
  sync();
});
// Деталі прямо на моделі: натискання вибирає, наведення підсвічує її картку
$('#win').addEventListener('pointerover', e => { const p = e.target.dataset?.hot; $$('.v2 .pt').forEach(b => b.classList.toggle('lit', b.dataset.part === p)); });
$('#win').addEventListener('click', e => { const p = e.target.dataset?.hot; if (p) { show(p); sync(); } });
$('#variants').innerHTML = VARIANTS.map(([n], i) => `<button data-v="${i}">${i + 1}. ${n}</button>`).join('');
$('#eyes').innerHTML = EYES.map(e => `<button data-eye="${e.id}" aria-label="${e.n}" title="${e.n}" style="--c:#${e.dark.accent}"></button>`).join('');
$('.mock').addEventListener('click', e => { const d = e.target.closest('button')?.dataset; if (!d) return; if (d.v) { st.v = +d.v; st.open = false; } if ('dark' in d) st.dark = !!d.dark; if (d.eye) st.eye = d.eye; paint(); });
const fit = () => { const f = $('#fit'), k = Math.min((f.clientWidth - 24) / 1120, (f.clientHeight - 24) / 752, 1.25); $('#win').style.transform = `scale(${k})`; };
// #4-tide-night-gpu відкриває макет одразу на потрібному варіанті, оці, режимі й деталі
for (const w of location.hash.slice(1).split('-')) { if (/^[1-5]$/.test(w)) st.v = w - 1; if (EYES.some(e => e.id === w)) st.eye = w; if (w === 'night') st.dark = true; if (PARTS[w]) st.part = w; if (w === 'open') st.open = true; }
new ResizeObserver(fit).observe($('#fit')); paint();
