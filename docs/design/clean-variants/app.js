// «Очищення»: п'ять варіантів. Якір: #1…#5, далі через дефіс набір (opti|flower|tide|dawn|eclipse|wings|shutter), night, small, done, half (на середині очищення), still.
const $ = (q, r = document) => r.querySelector(q), $$ = (q, r = document) => [...r.querySelectorAll(q)];
Object.assign(IC, { refresh: '<path d="M23 4v6h-6"/><path d="M20.490 15a9 9 0 1 1-2.120-9.360L23 10"/>', lock: '<rect x="3" y="11" width="18" height="11" rx="2"/><path d="M7 11V7a5 5 0 0 1 10 0v4"/>' });
const ic = (n, s = 18) => `<svg class="ic" width="${s}" height="${s}" viewBox="0 0 24 24" aria-hidden="true">${IC[n]}</svg>`;
const clamp = (x, a, b) => Math.max(a, Math.min(b, x)), mix = (a, b, t) => a + (b - a) * t, ease = t => 1 - (1 - t) ** 3;
const KB = 1024, MB = KB * KB, GB = MB * KB;

// ——— що знайдено: назви й описи з програми, розміри правдоподібні ———
const C = [   // назва, опис, байти, файлів, замок, позначено
  ['Тимчасові файли користувача', '%TEMP% — залишки інсталяторів і програм (старші за 1 год)', 3.3 * GB, 41208, 0, 1],
  ['Тимчасові файли Windows', 'C:\\Windows\\Temp', 588 * KB, 34, 1, 1],
  ['Кеш браузерів', 'Chrome, Edge, Firefox, Opera, Brave, Yandex, Vivaldi (паролі та історія не чіпаються)', 625 * MB, 12874, 0, 1],
  ['Кеш програм', 'Discord, Slack, VS Code (і завантажені розширення), Teams, Spotify, Steam, pip, npm', 94.2 * MB, 3120, 0, 1],
  ['Кеш Інтернету Windows', 'INetCache (вкладення, відкриті з Outlook, не чіпаються)', 4.5 * KB, 3, 0, 1],
  ['Кеш мініатюр', 'Мініатюри провідника (перебудуються автоматично)', 7 * MB, 17, 0, 1],
  ['Дампи збоїв і звіти про помилки', 'CrashDumps і WER ваших програм', 0, 0, 0, 1],
  ['Системні дампи збоїв', 'Minidump, LiveKernelReports, MEMORY.DMP, системні звіти WER', 0, 0, 1, 1],
  ['Кеш завантажень Windows Update', 'Файли оновлень, старші за 1 добу. Потрібні Windows завантажить знову', 410 * KB, 12, 1, 1],
  ['Кеш оптимізації доставки', 'Delivery Optimization — копії оновлень для роздачі іншим ПК', 0, 0, 1, 1],
  ['Старі логи Windows', 'Panther, DISM та інші журнали (старші за 7 днів)', 18.4 * MB, 96, 1, 1],
  ['Кеш ігрових лаунчерів', 'Steam, Epic, Battle.net, Riot, EA, GOG — веб-кеш і логи (ігри не чіпаються)', 212 * MB, 2903, 0, 1],
  ['Залишки інсталяторів драйверів', 'C:\\NVIDIA, C:\\AMD — розпаковані файли старих інсталяторів', 0, 0, 0, 1],
  ['Кеш шейдерів', 'DirectX / NVIDIA / AMD / Intel. Безпечно, але ігри перший раз можуть підвисати', 486 * MB, 1540, 0, 0],
  ['Кошик', 'Остаточно видаляє все з кошика на всіх дисках', 1.1 * GB, 218, 0, 0],
].map(([name, desc, size, files, lock, sel], i) => ({ i, name, desc, size, full: size, files, lock, sel: !!sel, def: !!sel, s: sel, left: 1, hot: 0 }));
const DISK = { all: 476, free: 323 };
const st = { v: 0, set: 'opti', dark: false, small: false, phase: 'idle', freed: 0, skipped: 0, now: -1, t: 0, hot: -1, pop: false, shown: 0, scan: 1 };
const still = () => document.documentElement.classList.contains('still') || matchMedia('(prefers-reduced-motion:reduce)').matches;
const size = (b, part) => { if (b < 1) return '—'; const [v, u] = b >= GB * .995 ? [b / GB, 'ГБ'] : b >= MB * .995 ? [b / MB, 'МБ'] : [b / KB, 'КБ']; return (part ? '≥ ' : '') + (v >= 100 || Math.abs(v - Math.round(v)) < .05 ? Math.round(v) : v.toFixed(1)).toString().replace('.', ',') + ' ' + u; };
const part = c => c.lock && c.size > 0 && c.size < MB, bytes = c => c.size * c.left;
const chosen = () => C.filter(c => c.sel), total = () => chosen().reduce((a, c) => a + bytes(c), 0), group = n => n.toString().replace(/\B(?=(\d{3})+$)/g, ' ');

// ——— кольори набору ———
const colors = () => { const p = SETS[st.set][st.dark ? 'dark' : 'light']; return p; };
function css() {
  const p = colors();
  return { '--bgt': p['bg-text'], '--bgt2': p['bg-text-2'], '--txt': p.text, '--txt2': p['text-2'], '--card': p.card, '--solid': st.dark ? `color-mix(in srgb,${p.card.slice(0, 7)},#fff 7%)` : '#fff', '--rim2': `color-mix(in srgb,${p.text} ${st.dark ? 24 : 16}%,transparent)`, '--tface': `color-mix(in srgb,${p.text} 8%,transparent)`,
    '--on': p.on, '--onk': st.dark ? p['invert-text'] : '#fff', '--inv': p.invert, '--invk': p['invert-text'], '--pap': st.dark ? '#e3e8ee' : '#fdfdfc', '--papo': st.dark ? '#9aa4b0' : '#d3d9e0', '--paph': st.dark ? '#f6f9fc' : '#ffffff' };
}
function eye(s) {
  const e = SETS[st.set].eye, ink = st.dark ? '#f4faff' : '#10243f', bg = st.dark ? '#162337' : '#fff';
  if (!e) return `<svg class="eye" width="${s}" height="${s}" viewBox="0 0 40 40" aria-hidden="true"><path fill="${ink}" d="M2 20C8 10.500 13.500 7.500 20 7.500S32 10.500 38 20C32 29.500 26.500 32.500 20 32.500S8 29.500 2 20Z"/><circle cx="20" cy="21.500" r="8.600" fill="${bg}"/><circle cx="20" cy="23.500" r="4.400" fill="${ink}"/></svg>`;
  return `<svg class="eye" width="${s}" height="${s}" viewBox="0 0 40 40" aria-hidden="true"><path fill="${ink}" d="${e.m}"/><path fill="${bg}" d="${e.w}"/><path fill="${st.dark ? e.g : e.c}" d="${e.t}"/><circle cx="20" cy="20" r="8" fill="${e.c}"/><circle cx="20" cy="20" r="3.400" fill="${bg}"/></svg>`;
}
function sky(W, H) {
  const c = SETS[st.set].sky[+st.dark], s = (o, h) => `<stop offset="${o}" stop-color="#${h}"/>`;
  return `<svg width="${W}" height="${H}" viewBox="0 0 1120 752" preserveAspectRatio="none" style="left:0;top:0"><defs><linearGradient id="sa" x1="0" y1="0" x2="1" y2="1">${s(0, c[0]) + s(.55, c[1]) + s(1, c[2])}</linearGradient><linearGradient id="sb">${s(0, c[3]) + s(1, c[4])}</linearGradient><linearGradient id="sc" x1="0" y1="1" x2="1" y2="0">${s(0, c[5]) + s(1, c[6])}</linearGradient></defs><rect width="1120" height="752" fill="url(#sa)"/><path d="M0 60C200 0 260 230 470 190S760 0 1120 40V0H0Z" fill="url(#sb)"/><path d="M0 640C220 560 420 740 700 620S1000 360 1120 330V752H0Z" fill="url(#sc)"/></svg>`;
}

// ——— світло, що переїжджає ———
function glide(box, inset = 3) {
  const lt = document.createElement('i'); lt.className = 'lt'; box.prepend(lt); let last = null;
  const to = b => {
    lt.classList.toggle('jump', !last || !lt.classList.contains('on')); lt.classList.toggle('bad', b.dataset.bad === '1');
    lt.style.width = b.offsetWidth - 2 * inset + 'px'; lt.style.height = b.offsetHeight - 2 * inset + 'px'; lt.style.transform = `translate(${b.offsetLeft + inset}px,${b.offsetTop + inset}px)`;
    void lt.offsetWidth; lt.classList.remove('jump'); lt.classList.add('on'); last = b;
  };
  box.addEventListener('pointerover', e => { const b = e.target.closest('button'); if (b && box.contains(b)) to(b); });
  box.addEventListener('pointerleave', () => lt.classList.remove('on', 'press'));
  box.addEventListener('pointerdown', () => lt.classList.add('press')); box.addEventListener('pointerup', () => lt.classList.remove('press'));
}

// ——— спільні шматки сторінки ———
const lockIc = c => c.lock ? `<i class="lk" title="Потрібні права адміністратора">${ic('lock', 12)}</i>` : '';
const box = '<i class="bx"><svg viewBox="0 0 24 24"><path d="M4 12l5 5L20 6"/></svg></i>';
const pick = (c, inner, cls = '', style = '') => `<button class="${cls}" role="checkbox" data-c="${c.i}" aria-checked="${c.sel}" aria-label="${c.name}, ${size(c.size)}" title="${c.name}&#10;${c.desc}" style="${style}">${inner}</button>`;
const goBtn = '<button class="go" id="go"><i></i><span></span></button>';
const track = '<div class="track"><i class="x"></i><i class="u"></i></div>';
const head = (h = 1) => `${h ? `<h1 class="h1">Очищення</h1><p class="sub" data-t="sub"></p>` : ''}<div class="tools"><button class="cap" id="safe" aria-expanded="${st.pop}"><span>Що не чіпаємо</span></button><button class="cap" id="all"><span>Усі</span></button><button class="cap" id="none"><span>Жодної</span></button><button class="cap ico" id="scan" aria-label="Пересканувати" title="Пересканувати">${ic('refresh', 16)}</button></div>`;
const bar = () => `<div class="bar card"><div class="a"><div class="num" data-t="total"></div><p class="dim el" data-t="files"></p></div><div class="d"><div><b style="font-weight:600">Диск C:</b><span class="dim" data-t="disk"></span></div>${track}</div>${goBtn}</div>`;
const files = () => { const s = chosen(); return s.length ? `${group(s.reduce((a, c) => a + c.files, 0))} файлів у ${s.length} категоріях` : 'Нічого не позначено'; };
function texts() {   // усі підписи, що залежать від стану
  const t = { }, sum = total(), any = chosen().some(c => bytes(c) > 0), p = chosen().some(part), w = $('#win');
  t.total = st.phase === 'scan' ? '…' : st.phase === 'done' ? size(st.freed) : size(st.shown, p) === '—' ? '0 ГБ' : size(st.shown, p);
  t.files = st.phase === 'scan' ? 'Сканування…' : st.phase === 'clean' ? (st.now < 0 ? 'Очищення…' : C[st.now].name) : st.phase === 'done' ? `Пропущено файлів, зайнятих програмами: ${st.skipped}` : files();
  t.what = st.phase === 'done' ? 'Готово, звільнено' : st.phase === 'clean' ? 'Лишилося прибрати' : 'Буде звільнено';
  const after = DISK.free + (st.phase === 'done' ? st.freed : sum + st.freed) / GB, now = DISK.free + st.freed / GB;
  t.disk = st.phase === 'done' ? `вільно ${Math.round(now)} ГБ з ${DISK.all} ГБ` : `вільно ${Math.round(now)}, після очищення ${Math.round(after)} ГБ з ${DISK.all} ГБ`;
  t.sub = st.phase === 'done' ? `Готово: звільнено ${size(st.freed)}` : st.phase === 'clean' ? 'Очищення…' : st.phase === 'scan' ? 'Сканування…' : 'Кеші й тимчасові файли, які Windows і програми створять знову';
  const c = C[st.hot >= 0 ? st.hot : st.now]; t.hint = c ? `<b style="font-weight:600;color:var(--bgt)">${c.name}</b>, ${size(bytes(c), part(c))}. ${c.desc}` : V[st.v].hint || '';
  for (const e of $$('[data-t]', w)) { const v = t[e.dataset.t]; if (e.dataset.last !== v) { e.dataset.last = v; e.innerHTML = v; } }
  for (const e of $$('[data-s]', w)) { const c = C[e.dataset.s], v = st.phase === 'scan' ? '…' : c.left < 1 && c.left > 0 ? 'Очищення…' : c.left === 0 && c.size ? 'прибрано' : size(c.size, part(c)); if (e.textContent !== v) e.textContent = v; }
  const u = (DISK.all - now) / DISK.all * 100, x = clamp(st.shown / GB / DISK.all * 100, 0, 100);
  $$('.track', w).forEach(e => { e.children[0].style.width = u + '%'; e.children[1].style.width = u - (st.phase === 'done' ? 0 : Math.max(x, x > .02 ? 1.2 : 0)) + '%'; });
  const g = $('#go', w), run = st.phase === 'clean'; g.disabled = !run && (!any || st.phase === 'scan'); g.classList.toggle('run', run); g.children[1].textContent = run ? Math.round(st.t * 100) + ' %' : st.phase === 'scan' ? 'Сканування…' : 'Очистити'; g.children[0].style.transform = `scaleX(${st.t})`;
}

// ——— очищення й сканування ———
let plan = [], raf = 0, last = 0, calm = 0;
const span = c => bytes(c) > 0 ? .34 + .1 * Math.max(0, Math.log10(bytes(c)) - 5) + (V[st.v].slow || 0) : .06;
function start() {
  if (st.phase !== 'idle' || !chosen().some(c => bytes(c) > 0)) return;
  const l = V[st.v].order ? V[st.v].order(chosen()) : chosen(); let t = 0; plan = l.map(c => ({ c, a: t, b: t += span(c) })); plan.t = 0; plan.end = t + .15; plan.sum = total();
  Object.assign(st, { phase: 'clean', freed: 0, skipped: 12, t: 0, hot: -1 }); V[st.v].begin?.(); wake();
}
function rescan() { if (st.phase === 'clean') return; C.forEach(c => { c.left = 1; }); Object.assign(st, { phase: 'scan', scan: 0, freed: 0, t: 0, now: -1 }); V[st.v].reset?.(); wake(); }
function toggle(i, on) { if (st.phase === 'clean' || st.phase === 'scan') return; if (st.phase === 'done') return rescan(); C[i].sel = on ?? !C[i].sel; marks(); wake(); }
const marks = () => $$('[data-c]').forEach(b => b.setAttribute('aria-checked', C[b.dataset.c].sel));
function wake() { calm = 0; if (!raf) { last = 0; raf = requestAnimationFrame(tick); } }
function step(dt) {
  if (st.phase === 'scan' && (st.scan += dt / .9) >= 1) st.phase = 'idle';
  if (st.phase === 'clean') {
    plan.t += dt; st.t = Math.min(plan.t / plan.end, 1); st.now = -1;
    for (const p of plan) { p.c.left = 1 - clamp((plan.t - p.a) / (p.b - p.a), 0, 1); if (plan.t >= p.a && plan.t < p.b) st.now = p.c.i; }
    st.freed = plan.sum - total();
    if (plan.t >= plan.end) Object.assign(st, { phase: 'done', now: -1, t: 0, freed: plan.sum });
  }
  const k = still() ? 1 : 1 - Math.exp(-dt * 13); let moving = st.phase === 'clean' || st.phase === 'scan';
  const go = (o, n, to, q = k, eps = .002) => { o[n] += (to - o[n]) * q; if (Math.abs(to - o[n]) < eps) o[n] = to; else moving = true; };
  for (const c of C) { go(c, 's', c.sel ? 1 : 0); go(c, 'hot', c.i === st.hot || c.i === st.now ? 1 : 0); }
  go(st, 'shown', total(), st.phase === 'clean' ? 1 : k, 200);
  return V[st.v].step?.(dt, still()) || moving;
}
function tick(t) {
  raf = 0; const dt = last ? Math.min((t - last) / 1000, .033) : .008; last = t; const m = step(dt); texts(); V[st.v].draw?.();
  calm = m ? 0 : calm + 1; if (calm < 3) raf = requestAnimationFrame(tick);
}

// ——— вікно ———
const SEC = [['Головна', 'home'], ['Звук', 'sliders'], ['Ігри й сцени', 'gamepad'], ['Очищення', 'trash'], ['Оптимізація', 'cpu'], ['Автозапуск', 'power'], ['Стан ПК', 'heart'], ['Програми', 'package'], ['Налаштування', 'settings']];
const CAPS = ['<path d="M1 5h8"/>', '<rect x="1" y="1" width="8" height="8" rx="2"/>', '<path d="M1 1l8 8M9 1L1 9"/>'];
const dims = () => st.small ? [980, 600] : [1120, 751];
function canvas(x, y, w, h) { const c = document.createElement('canvas'), k = Math.max(2, devicePixelRatio); c.width = w * k; c.height = h * k; c.style.cssText = `left:${x}px;top:${y}px;width:${w}px;height:${h}px`; const g = c.getContext('2d'); g.scale(k, k); g.w = w; g.h = h; return g; }
const img = (n, x, y, w, z = '') => `<img src="img/${n}.webp" alt="" draggable="false" style="left:${x}px;top:${y}px;width:${w}px;${z}">`;
function page() {
  const w = $('#win'), [W, H] = dims(), p = css(); w.style.cssText = `width:${W}px;height:${H}px;margin:${-H / 2}px 0 0 ${-W / 2}px`; for (const k in p) w.style.setProperty(k, p[k]);
  const R = H - 52, s = clamp((R - 174) / 8, 44, 48), at = i => i === 8 ? R - 96 : 62 + i * s + (i > 5 ? 16 : i > 2 ? 8 : 0);
  w.innerHTML = `${sky(W, H)}<div class="pg v${st.v + 1}">${V[st.v].html(W, H)}<div class="pop ${st.pop ? 'on' : ''}" id="pop"><h2>Що не чіпаємо</h2><p>Лише кеші й тимчасові файли. Документи, паролі, закладки й історія браузерів лишаються. Свіжі файли, якими програми можуть користуватися просто зараз, пропускаються.</p><p>${ic('lock', 14)}<span>Для категорій із замком Opti попросить права адміністратора.</span></p></div></div>
<nav class="nav" aria-label="Розділи"><button style="top:8px" aria-label="Показати назви">${eye(24)}</button>${SEC.map(([n, g], i) => `<button class="${i === 3 ? 'cur' : ''}" style="top:${at(i)}px" aria-label="${n}">${ic(g)}<span class="nm">${n}</span></button>`).join('')}<button id="theme" style="top:${R - 48}px" aria-label="${st.dark ? 'День' : 'Ніч'}">${ic(st.dark ? 'sun' : 'moon')}<span class="nm">${st.dark ? 'День' : 'Ніч'}</span></button></nav>
<div class="caps">${CAPS.map((d, i) => `<button aria-label="${['Згорнути', 'Розгорнути', 'Закрити'][i]}" data-bad="${+(i > 1)}" style="left:${5 + i * 40}px"><svg viewBox="0 0 10 10">${d}</svg></button>`).join('')}</div>`;
  glide($('.nav', w)); glide($('.caps', w)); glide($('.tools', w)); $$('.rows', w).forEach(r => glide(r, +r.dataset.in || 0));
  V[st.v].mount?.($('.pg', w), W, H);
  $('#theme').onclick = () => { st.dark = !st.dark; all(); }; $('#go').onclick = start; $('#scan').onclick = rescan; $('#all').onclick = () => C.forEach(c => toggle(c.i, true)); $('#none').onclick = () => C.forEach(c => toggle(c.i, false));
  $('#safe').onclick = e => { st.pop = !st.pop; $('#pop').classList.toggle('on', st.pop); $('#safe').setAttribute('aria-expanded', st.pop); e.stopPropagation(); };
  const pg = $('.pg', w); pg.addEventListener('click', e => { const b = e.target.closest('[data-c]'); if (b) toggle(+b.dataset.c); else if (st.pop && !e.target.closest('#pop,#safe')) $('#safe').click(); });
  const hot = i => { if (st.phase !== 'clean' && st.hot !== i) { st.hot = i; wake(); } }; pg.addEventListener('pointerover', e => hot(+(e.target.closest('[data-c]')?.dataset.c ?? -1))); pg.addEventListener('pointerleave', () => hot(-1)); pg.addEventListener('focusin', e => { if (e.target.dataset.c && e.target.matches(':focus-visible')) hot(+e.target.dataset.c); });
  wake();
}
function strip() {
  $('#vars').innerHTML = V.map((v, i) => `<button data-k="v" data-v="${i}">${i + 1}. ${v.name}</button>`).join('');
  $('#sets').innerHTML = Object.entries(SETS).map(([k, s]) => `<button data-k="set" data-v="${k}"><i style="background:linear-gradient(135deg,${s.lit})"></i>${s.n}</button>`).join('');
  $$('.mock [data-k]').forEach(b => b.setAttribute('aria-pressed', String(typeof st[b.dataset.k] === 'boolean' ? +st[b.dataset.k] || '' : st[b.dataset.k]) === b.dataset.v)); $('#about').textContent = V[st.v].about;
}
const fit = () => { const f = $('#fit').getBoundingClientRect(), [W, H] = dims(); $('#win').style.scale = Math.min(1, (f.width - 16) / W, (f.height - 16) / H); };
function all() { strip(); page(); fit(); }
$('.mock').onclick = e => { const b = e.target.closest('[data-k]'); if (!b) return; const { k, v } = b.dataset; if (k === 'v') { C.forEach(c => { c.left = 1; }); Object.assign(st, { phase: 'idle', freed: 0, t: 0, now: -1 }); } st[k] = k === 'v' ? +v : k === 'set' ? v : !!v; all(); $(`.mock [data-k="${k}"][data-v="${v}"]`).focus(); };
addEventListener('keydown', e => { if (e.key === 'Escape' && st.pop) $('#safe').click(); }); addEventListener('resize', fit);
function boot() {
  const h = location.hash.slice(1).split('-'); for (const x of h) { if (/^[1-5]$/.test(x)) st.v = x - 1; else if (x in SETS) st.set = x; else if (x === 'night') st.dark = true; else if (x === 'small') st.small = true; else if (x === 'still') document.documentElement.classList.add('still'); }
  st.shown = total(); all();
  const run = t => { start(); while (st.phase === 'clean' && st.t < t) step(.016); }; if (h.includes('half')) { run(.45); cancelAnimationFrame(raf); raf = 1; texts(); setTimeout(() => V[st.v].draw(), 400); } if (h.includes('done')) { run(2); wake(); }
}
