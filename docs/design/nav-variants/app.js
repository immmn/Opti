// Бокова панель: п'ять варіантів. Якір: #1…#5, далі через дефіс набір (opti|flower|tide|dawn|eclipse|wings|shutter), сторінка (home|play|tweaks|…), night, own, names, still.
const $ = (q, r = document) => r.querySelector(q), $$ = (q, r = document) => [...r.querySelectorAll(q)];
const ic = (n, s = 18) => `<svg class="ic" width="${s}" height="${s}" viewBox="0 0 24 24" aria-hidden="true">${IC[n]}</svg>`;
const clamp = (x, a, b) => Math.max(a, Math.min(b, x));
const VARS = [
  ['Капсули', 'Кожен значок у своїй скляній капсулі, як кнопки вікна справа зверху. Світло під курсором переїжджає від значка до значка, вибраний розділ заливає крапля кольору набору.'],
  ['Рідина', 'Скляна трубка вздовж панелі. Рідина кольору охолодження підіймається до вибраного розділу й наповнює його колбу.'],
  ['Клавіші', 'Металева планка з клавішами. Вибрана втиснута й підсвічена світлом деталей, корпус білий або чорний, як у ПК.'],
  ['Доріжки', 'Шматок плати. Від ока до вибраного розділу біжить сигнал мідною доріжкою.'],
  ['Угорі', 'Без бокової панелі: розділи стоять у смузі заголовка, а сторінка ширша на 72 пікселі.'],
];
const SEC = [['home', 'Головна', 'home'], ['sound', 'Звук', 'sliders'], ['play', 'Ігри й сцени', 'gamepad'], ['clean', 'Очищення', 'trash'], ['tweaks', 'Оптимізація', 'cpu'], ['startup', 'Автозапуск', 'power'], ['health', 'Стан ПК', 'heart'], ['apps', 'Програми', 'package'], ['settings', 'Налаштування', 'settings']];
const Y = [82, 130, 178, 234, 282, 330, 386, 434, 623, 671], Y3 = [90, 142, 194, 254, 306, 358, 418, 470, 609, 661];
const SHOTS = ['home', 'play', 'tweaks'], OWN = ['#38e6ff', '#38e6ff'];
const st = { v: 0, set: 'opti', dark: false, own: false, page: 'home', names: false, tg: [false, true, true] };
const still = () => document.documentElement.classList.contains('still') || matchMedia('(prefers-reduced-motion:reduce)').matches;

// ——— колір: те саме правило, що в програмі (livepc/colors.rs) ———
const lin = h => [1, 3, 5].map(i => { const v = parseInt(h.slice(i, i + 2), 16) / 255; return v <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4; });
const hex = c => '#' + c.map(v => { v = clamp(v, 0, 1); return Math.round(255 * (v <= .0031308 ? v * 12.92 : 1.055 * v ** (1 / 2.4) - .055)).toString(16).padStart(2, '0'); }).join('');
const lum = ([r, g, b]) => .2126 * r + .7152 * g + .0722 * b;
function readable(h, dark) { const c = lin(h), y = lum(c); if (dark && y < .35) { const t = (.35 - y) / (1 - y); return hex(c.map(v => v + (1 - v) * t)); } return !dark && y > .17 ? hex(c.map(v => v * .17 / y)) : h; }
function look() {
  const s = SETS[st.set], p = s[st.dark ? 'dark' : 'light'], [la, lb] = st.own ? OWN : s.lit, white = st.own;
  const on = d => st.own ? readable(OWN[0], d) : s[d ? 'dark' : 'light'].on;
  return { p, la, lb, white, on: on(st.dark), led: white ? on(false) : on(true), css: {
    '--bg': p.bg, '--bgt': p['bg-text'], '--bgt2': p['bg-text-2'], '--txt': p.text, '--txt2': p['text-2'], '--card': p.card, '--solid': st.dark ? `color-mix(in srgb,${p.card.slice(0, 7)},#fff 7%)` : '#fff',
    '--rim2': `color-mix(in srgb,${p.text} ${st.dark ? 24 : 16}%,transparent)`, '--tface': `color-mix(in srgb,${p.text} 8%,transparent)`, '--on': on(st.dark), '--onk': st.dark ? p['invert-text'] : '#fff', '--la': la, '--lb': lb, '--glow': la,
    '--led': white ? on(false) : on(true), '--leg': white ? '#39434f' : '#c9d2dc', '--cap': `url(img/cap${white ? 'w' : 'k'}.webp)`, '--c1': white ? '#f2f5f8' : '#39424e', '--c2': white ? '#c6ced7' : '#1d232b',
    '--pcb': white ? '#e6eaee' : '#161b22', '--pad': white ? '#f6f8fa' : '#222a34', '--cu': white ? '#b98a4e' : '#a9793f', '--sil': white ? '#39434f' : '#d6dde5', '--ledp': white ? on(false) : on(true), '--pcbk': white ? '#fff' : '#10151b' } };
}
function eye(size) {
  const e = SETS[st.set].eye, ink = st.dark || (st.v === 2 || st.v === 3) && !st.own ? '#f4faff' : '#10243f', [bg, c] = [ink === '#10243f' ? '#fff' : '#162337', e && (ink === '#10243f' ? e.c : e.g)];
  if (!e) return `<svg class="eye" width="${size}" height="${size}" viewBox="0 0 40 40" aria-hidden="true"><path fill="${ink}" d="M2 20C8 10.5 13.500 7.500 20 7.500S32 10.500 38 20C32 29.500 26.500 32.500 20 32.500S8 29.500 2 20Z"/><circle cx="20" cy="20" r="8.600" fill="${bg}"/><circle cx="20" cy="20" r="4.400" fill="${ink}"/></svg>`;
  return `<svg class="eye" width="${size}" height="${size}" viewBox="0 0 40 40" aria-hidden="true"><path fill="${ink}" d="${e.m}"/><path fill="${bg}" d="${e.w}"/><path fill="${c}" d="${e.t}"/><circle cx="20" cy="20" r="8" fill="${e.c}"/><circle cx="20" cy="20" r="3.400" fill="${bg}"/></svg>`;
}

// ——— світло, що переїжджає ———
function glide(box, inset = 3) {
  const lt = document.createElement('i'); lt.className = 'lt'; box.prepend(lt); let last = null;
  const to = b => {
    lt.classList.toggle('jump', !last || !lt.classList.contains('on')); lt.classList.toggle('bad', b.dataset.bad === '1');
    lt.style.width = b.offsetWidth - 2 * inset + 'px'; lt.style.height = b.offsetHeight - 2 * inset + 'px'; lt.style.transform = `translate(${b.offsetLeft + inset}px,${b.offsetTop + inset}px)`;
    void lt.offsetWidth; lt.classList.remove('jump'); lt.classList.add('on'); last = b;
  };
  box.addEventListener('pointerover', e => { const b = e.target.closest('button'); if (b) to(b); });
  box.addEventListener('pointerleave', () => { lt.classList.remove('on', 'press'); });
  box.addEventListener('pointerdown', () => lt.classList.add('press')); box.addEventListener('pointerup', () => lt.classList.remove('press'));
}

// ——— розмітка ———
const cur = () => SEC.findIndex(s => s[0] === st.page), ys = () => st.v === 2 ? Y3 : Y;
const nm = (n, k, i) => `<span class="nm" style="--i:${i}">${n}${k ? `<s>${k}</s>` : ''}</span>`;
function button(i, h, inner = '') {
  const [id, n, g] = i < 9 ? SEC[i] : ['', st.dark ? 'День' : 'Ніч', st.dark ? 'sun' : 'moon'], on = id === st.page;
  return `<button data-i="${i}" class="${on ? 'on' : ''}" ${id ? `aria-current="${on ? 'page' : 'false'}"` : ''} aria-label="${n}" ${h ? `style="top:${ys()[i] - h / 2}px"` : ''}>${inner}${ic(g)}${st.v === 4 && id ? `<span class="t">${n}</span>` : ''}${nm(n, i < 8 ? 'Ctrl+' + (i + 1) : '', i + 1)}</button>`;
}
const eyeBtn = (y, w, h, inner = '') => `<button data-eye aria-expanded="${st.names}" aria-label="${st.names ? 'Сховати назви' : 'Показати назви'}" style="${y ? `top:${y - h / 2}px;height:${h}px` : ''}">${inner}${eye(w)}</button>`;
const all = (h, inner) => [...Array(10).keys()].map(i => button(i, h, inner)).join('');
const NAV = [
  () => `${eyeBtn(28, 24, 40, '<i class="c"></i>')}${all(40, '<i class="c"></i>')}<i class="drop"><span>${SEC.map((s, i) => `<b style="top:${Y[i] - 9}px">${ic(s[2])}</b>`).join('')}</span></i>`,
  () => `<div class="gl"></div><svg width="60" height="699" id="tube"></svg>${eyeBtn(28, 24, 40)}${all(40)}`,
  () => `<img class="base" src="img/base${st.own ? 'w' : 'k'}.webp" alt=""><i class="led"></i>${eyeBtn(34, 26, 46, '<i class="k"></i>')}${all(46, '<i class="k"></i>')}`,
  () => `<div class="pcb"></div><svg width="60" height="699" id="pcb"></svg>${eyeBtn(28, 26, 34)}${all(34, '<i class="pad"></i>')}`,
  () => `<i class="c"></i><i class="drop"></i>${eyeBtn(0, 22, 0)}${[0, 1, 2].map(i => button(i)).join('')}<i class="gap"></i>${[3, 4, 5].map(i => button(i)).join('')}<i class="gap"></i>${[6, 7].map(i => button(i)).join('')}<i class="gap"></i>${[8, 9].map(i => button(i)).join('')}`,
];
const CAPS = ['<path d="M1 5h8"/>', '<rect x="1" y="1" width="8" height="8" rx="2"/>', '<path d="M1 1l8 8M9 1L1 9"/>'];
const sky = c => { const s = (o, h) => `<stop offset="${o}" stop-color="#${h}"/>`; return 'data:image/svg+xml,' + encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" width="1120" height="752" viewBox="0 0 1120 752"><defs><linearGradient id="a" x1="0" y1="0" x2="1" y2="1">${s(0, c[0]) + s(.55, c[1]) + s(1, c[2])}</linearGradient><linearGradient id="b">${s(0, c[3]) + s(1, c[4])}</linearGradient><linearGradient id="c" x1="0" y1="1" x2="1" y2="0">${s(0, c[5]) + s(1, c[6])}</linearGradient></defs><rect width="1120" height="752" fill="url(#a)"/><path d="M0 60C200 0 260 230 470 190S760 0 1120 40V0H0Z" fill="url(#b)"/><path d="M0 640C220 560 420 740 700 620S1000 360 1120 330V752H0Z" fill="url(#c)"/></svg>`); };
let shown = '';
function page() {
  const has = SHOTS.includes(st.page), src = has ? `img/${st.set}_${st.dark ? 'dark' : 'light'}${st.own && st.page !== 'tweaks' ? '_own' : ''}_${st.page}${st.v === 4 ? '_w' : ''}.webp` : sky(SETS[st.set].sky[+st.dark]);
  const w = $('#win'), key = src; if (key === shown) return; const first = !shown; shown = key;
  const i = new Image(); i.className = 'pg'; i.alt = ''; i.src = src; if (!first && !still()) i.style.opacity = 0;
  const old = $$('.pg', w); old.length ? old.at(-1).after(i) : w.prepend(i);
  const done = () => { i.style.opacity = 1; setTimeout(() => old.forEach(o => o.remove()), still() ? 0 : 260); }; i.decode().then(done, done);
  $('.later', w)?.remove(); if (!has) w.insertAdjacentHTML('beforeend', `<div class="later" ${st.v === 4 ? 'style="left:28px"' : ''}><h1>${SEC[cur()][1]}</h1><p>Дизайн цього розділу покажу окремо</p></div>`);
  $$('.tg', w).forEach(t => t.remove());
  if (st.page === 'play') { const X = st.v === 4 ? [219, 773, 1050] : [273, 791, 1050], N = ['Ігровий режим', 'Звук за програмами', 'Вікно поверх усіх'], k = [1, 2, 3, 4, 1][st.v];
    X.forEach((x, n) => { w.insertAdjacentHTML('beforeend', `<button class="tg t${k}" role="switch" aria-checked="${st.tg[n]}" aria-label="${N[n]}" style="left:${x}px;top:629px"><span></span><b><u></u></b>${k === 3 ? '<i></i>' : ''}</button>`); w.lastElementChild.onclick = e => { st.tg[n] = !st.tg[n]; e.currentTarget.setAttribute('aria-checked', st.tg[n]); }; }); }
}
function draw() {   // усе вікно: інший варіант чи кольори
  const w = $('#win'), l = look(); for (const k in l.css) w.style.setProperty(k, l.css[k]);
  $$('.nav,.caps', w).forEach(n => n.remove()); shown = shown && st.lastV === st.v ? shown : ''; st.lastV = st.v;
  if (!shown) $$('.pg,.tg,.later', w).forEach(n => n.remove()); page();
  w.insertAdjacentHTML('beforeend', `<nav class="nav v${st.v + 1} ${st.names ? 'names' : ''}" aria-label="Розділи">${NAV[st.v]()}</nav><div class="caps">${CAPS.map((d, i) => `<button aria-label="${['Згорнути', 'Розгорнути', 'Закрити'][i]}" data-bad="${+(i > 1)}" style="left:${5 + i * 40}px"><svg viewBox="0 0 10 10">${d}</svg></button>`).join('')}</div>`);
  const nav = $('.nav', w); if (st.v !== 2) glide(nav, st.v === 1 ? 0 : 3); glide($('.caps', w));
  nav.onclick = e => { const b = e.target.closest('button'); if (!b) return; if ('eye' in b.dataset) { st.names = !st.names; nav.classList.toggle('names', st.names); b.setAttribute('aria-expanded', st.names); b.setAttribute('aria-label', st.names ? 'Сховати назви' : 'Показати назви'); run(); return; } const i = +b.dataset.i; if (i === 9) { st.dark = !st.dark; bar(); draw(); $('[data-i="9"]').focus({ preventScroll: true }); } else go(SEC[i][0]); };
  mark(true); bar();
}
function go(p) { if (p === st.page) return; st.page = p; $$('.nav button[data-i]').forEach(b => { const on = +b.dataset.i === cur(); b.classList.toggle('on', on); if (+b.dataset.i < 9) b.setAttribute('aria-current', on ? 'page' : 'false'); }); page(); mark(false); }

// ——— позначка вибраного: пружина ———
const STRETCH = 12;   // більше капсула не видовжується, хоч який далекий перехід
const m = { a: 0, va: 0, b: 0, vb: 0, sl: 0, ph: 0, raf: 0, t: 0, until: 0 };
function goal() {
  if (st.v !== 4) { const y = ys()[cur()]; return [y, y]; }
  const b = $('.nav button.on'), x = b.offsetLeft; return [x + 3, x + b.offsetWidth - 3];
}
function mark(jump) { const [a, b] = goal(); if (jump || still()) { Object.assign(m, { a, b, va: 0, vb: 0, sl: 0 }); paint(); } else m.sl = 1; run(); }
function run() { m.until = performance.now() + 700; if (!m.raf) { m.t = 0; m.raf = requestAnimationFrame(tick); } }
function tick(t) {
  m.raf = 0; const dt = Math.min(.033, m.t ? (t - m.t) / 1000 : .008); m.t = t; const [ga, gb] = goal(), down = ga + gb > m.a + m.b;
  if (still()) Object.assign(m, { a: ga, b: gb, sl: 0 });
  else if (st.v === 0) for (let k = 0; k < 4; k++) { const h = dt / 4; m.vb += ((gb - m.b) * 320 - m.vb * 33) * h; m.b += m.vb * h; m.a = m.b; }   // капсула їде цілою
  else for (let k = 0; k < 4; k++) { const h = dt / 4, s = [st.v === 1 ? 150 : 420, st.v === 1 ? 19 : 38]; m.va += ((ga - m.a) * s[0] * (down ? .55 : 1.3) - m.va * s[1] * (down ? .8 : 1.1)) * h; m.a += m.va * h; m.vb += ((gb - m.b) * s[0] * (down ? 1.3 : .55) - m.vb * s[1] * (down ? 1.1 : .8)) * h; m.b += m.vb * h; }
  m.sl *= Math.exp(-dt * 1.6); m.ph += dt * (2 + m.sl * 7); paint();
  if (t < m.until || Math.abs(ga - m.a) + Math.abs(gb - m.b) > .2 || st.v === 1 && !still() && !document.hidden) m.raf = requestAnimationFrame(tick);
}
const BUB = [...Array(7)].map((_, i) => ({ x: 9 + i * 37 % 9, s: 16 + i * 13 % 17, o: i * 91 % 600, r: .9 + i % 3 * .5 }));
function paint() {
  const nav = $('.nav'); if (!nav) return;
  if (st.v === 0) { const d = $('.drop', nav), s = STRETCH * (1 - Math.exp(-Math.abs(m.vb) / 600)), top = m.b - 20 - s / 2; d.style.cssText = `top:${top}px;height:${40 + s}px;left:${8 + s / 8}px;width:${44 - s / 4}px`; d.firstChild.style.transform = `translate(${-s / 8}px,${-top}px)`; }
  if (st.v === 1) { const y = m.b, w = Math.sin(m.ph * 3) * (.6 + m.sl * 2.6), [x0, x1, bot] = [7, 19, 674], bulb = `M${x1 - 2} ${y - 3}Q${x1 + 3} ${y - 4} ${x1 + 5} ${y - 9}A17 17 0 1 1 ${x1 + 5} ${y + 9}Q${x1 + 3} ${y + 4} ${x1 - 2} ${y + 3}Z`;
    const top = y - 9 + w, bub = still() ? '' : BUB.map(b => { const h = bot - y - 8, p = h > 30 ? (b.o + m.ph * b.s) % h : -1; return p < 0 ? '' : `<circle cx="${b.x + Math.sin(p / 14)}" cy="${bot - p}" r="${b.r}" fill="#fff" opacity=".55"/>`; }).join('');
    $('#tube').innerHTML = `<defs><linearGradient id="lq" x1="0" y1="0" x2="0" y2="1"><stop stop-color="var(--la)"/><stop offset="1" stop-color="var(--lb)"/></linearGradient><linearGradient id="gs"><stop stop-color="#fff" stop-opacity=".55"/><stop offset=".35" stop-color="#fff" stop-opacity=".08"/><stop offset="1" stop-color="#000" stop-opacity=".16"/></linearGradient></defs>
<rect x="${x0 - 2}" y="60" width="16" height="616" rx="8" fill="var(--tface)" stroke="var(--rim2)"/><path d="M${x0} ${top}Q${(x0 + x1) / 2} ${top - w * 2} ${x1} ${top}V${bot - 6}Q${x1} ${bot} ${x0 + 6} ${bot}Q${x0} ${bot} ${x0} ${bot - 6}Z" fill="url(#lq)"/><path d="${bulb}" fill="var(--on)"/>${bub}<rect x="${x0 - 2}" y="60" width="16" height="616" rx="8" fill="url(#gs)"/><path d="M${x1 + 9} ${y - 11}A15 15 0 0 1 ${x1 + 20} ${y - 14.5}" fill="none" stroke="#fff" stroke-opacity=".6" stroke-width="2" stroke-linecap="round"/>${[60, 676].map(c => `<rect x="3" y="${c - 5}" width="20" height="10" rx="3" fill="#8e99a6"/><rect x="3" y="${c - 3}" width="20" height="2.500" fill="#fff" opacity=".5"/>`).join('')}`;
    $('.nav button.on').style.color = Math.abs(ys()[cur()] - y) < 16 ? 'var(--onk)' : ''; $$('.nav button:not(.on)').forEach(b => b.style.color = ''); }
  if (st.v === 2) $('.led', nav).style.top = ys()[cur()] - 27 + 'px';
  if (st.v === 3) { const P = $('#pcb'), Yp = ys(), y = m.b, t = Yp[cur()], near = clamp(1 - Math.abs(t - y) / 14, 0, 1);
    if (!P.firstChild) P.innerHTML = `<g fill="none" stroke="var(--cu)" stroke-width="2" stroke-linejoin="round"><path d="M37 45V50L11 64V${Yp[9] - 10}"/>${Yp.map(v => `<path d="M11 ${v - 10}L21 ${v}"/>`).join('')}<path d="M52 ${Yp[2] + 26}H30L24 ${Yp[2] + 32}V${Yp[3] - 30}" opacity=".55"/><path d="M52 ${Yp[7] + 40}V${Yp[7] + 78}L40 ${Yp[7] + 90}V${Yp[8] - 40}" opacity=".55"/><path d="M46 ${Yp[7] + 40}V${Yp[7] + 74}L34 ${Yp[7] + 86}V${Yp[8] - 40}" opacity=".55"/></g>${[[52, Yp[2] + 26], [24, Yp[3] - 30], [52, Yp[7] + 40], [46, Yp[7] + 40], [40, Yp[8] - 40], [34, Yp[8] - 40]].map(([x, v]) => `<circle cx="${x}" cy="${v}" r="3.200" fill="var(--cu)"/><circle cx="${x}" cy="${v}" r="1.300" fill="var(--pcb)"/>`).join('')}<path id="sig" fill="none" stroke="var(--ledp)" stroke-width="2.500" stroke-linejoin="round" stroke-linecap="round"/><circle id="dot" r="3.500" fill="var(--ledp)"/>`;
    const e = Math.max(64, y - 10); $('#sig').setAttribute('d', `M37 45V50L11 64V${e}${near ? `L${11 + 10 * near} ${e + 10 * near}` : ''}`); $('#dot').setAttribute('cx', 11 + 10 * near); $('#dot').setAttribute('cy', e + 10 * near); $('#dot').setAttribute('opacity', near > .98 ? 0 : 1); }
  if (st.v === 4) { const d = $('.drop', nav); d.style.left = Math.min(m.a, m.b) + 'px'; d.style.width = Math.abs(m.b - m.a) + 'px'; const bs = $$('button', nav); $('.c', nav).style.width = bs.at(-1).offsetLeft + bs.at(-1).offsetWidth + 'px'; }
}

// ——— смуга макета ———
function bar() {
  $('#vars').innerHTML = VARS.map((v, i) => `<button data-k="v" data-v="${i}">${i + 1}. ${v[0]}</button>`).join('');
  $('#sets').innerHTML = Object.entries(SETS).map(([k, s]) => `<button data-k="set" data-v="${k}"><i style="background:linear-gradient(135deg,${s.lit})"></i>${s.n}</button>`).join('');
  $$('.mock [data-k]').forEach(b => b.setAttribute('aria-pressed', String(typeof st[b.dataset.k] === 'boolean' ? +st[b.dataset.k] || '' : st[b.dataset.k]) === b.dataset.v)); $('#about').textContent = VARS[st.v][1] + ' Натисніть око, щоб побачити всі назви.';
}
$('.mock').onclick = e => { const b = e.target.closest('[data-k]'); if (!b) return; const { k, v } = b.dataset; st[k] = k === 'v' ? +v : k === 'set' ? v : !!v; draw(); $(`.mock [data-k="${k}"][data-v="${v}"]`).focus(); };
addEventListener('keydown', e => { if (e.key === 'Escape' && st.names) { st.names = false; $('.nav').classList.remove('names'); run(); } });
const fit = () => { const f = $('#fit').getBoundingClientRect(); $('#win').style.scale = Math.min(1, (f.width - 24) / 1120, (f.height - 24) / 751); }; addEventListener('resize', fit);
function hash() { for (const h of location.hash.slice(1).split('-')) { if (/^[1-5]$/.test(h)) st.v = h - 1; else if (h in SETS) st.set = h; else if (h === 'night') st.dark = true; else if (h === 'own' || h === 'names') st[h] = true; else if (h === 'still') document.documentElement.classList.add('still'); else if (SEC.some(s => s[0] === h)) st.page = h; } }
hash(); draw(); fit();
