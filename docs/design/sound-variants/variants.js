// П'ять варіантів вкладки «Звук» і збирання вікна.
const VARS = [
  ['Платівка', 'Кожен пресет — платівка в конверті з власною кривою. Вибрана лягає на диск, крива пресета обвиває її, як доріжка. Обхід підіймає тонарм.'],
  ['Пульт', 'Металевий пульт із моторними фейдерами: виберіть пресет, і десять ручок самі роз’їжджаються по місцях. Потягніть будь-яку, і вийде свій пресет.'],
  ['Динаміки', 'Три справжні динаміки: низ, середина, верх. Шкала довкола кожного показує, що пресет із ним робить; потягніть її, щоб додати басу чи голосу.'],
  ['Хвиля', 'Тло вкладки і є крива: хвиля Opti набуває форми пресета, а точки фільтрів тягнуться просто на ній, без окремого редактора.'],
  ['Мапа звуку', 'Пресети лежать на мапі: ліворуч басовитіші, праворуч світліші, вгорі голос ближче. Натисніть порожнє місце, і почуєте суміш сусідів.'],
];
let W = 1120, H = 751; const X = 84, T = 40, R = () => W - 12, Bt = () => H - 12, big = () => !st.small;
const title = (w, more = '') => `<div style="left:100px;top:43px;width:${w}px;${more}">${head()}</div>`, rowTop = () => `<div class="ln">${tabs()}<i class="w"></i>${adds()}</div>`;
const scr = (html, more = '') => `<div class="scr" style="flex:1;${more}">${html}</div>`, on = p => p.id === st.cur[st.tab] ? 'on' : '';
const polar = (cx, cy, r, a) => [cx + r * Math.cos(a), cy + r * Math.sin(a)];
const V = [];

// ——— 1. Платівка ———
const HUES = [['var(--on)', 'var(--onk)'], ['color-mix(in srgb,var(--w1) 60%,var(--solid))', 'var(--txt)'], ['color-mix(in srgb,var(--on) 72%,#000)', '#fff']];
const INK = { music: ['var(--on)', 'var(--onk)'], games: ['var(--inv)', 'var(--invt)'], voice: ['var(--w1)', 'var(--onk)'], fix: ['var(--solid)', 'var(--txt)'], custom: ['color-mix(in srgb,var(--on) 45%,var(--solid))', 'var(--txt)'], mic: ['var(--on)', 'var(--onk)'] };
V[0] = () => {
  const cw = big() ? 404 : 344, x = R() - cw, lw = x - 12 - X, ih = mic() ? 116 : 164, u = Math.min((lw - 8) / 22.9, (Bt() - ih - 14 - T - (big() ? 64 : 58)) / 21.6), cx = X + (lw - 22.9 * u) / 2 + 10.8 * u, cy = Bt() - ih - 14 - 10.8 * u, s = 21.6 * u, off = st.by;
  PAINT.push(() => {
    const p = $('#gro'); if (!p) return; const c = 10.8 * u, a = i => (120 + 300 * i / (N - 1)) * Math.PI / 180, r = v => (6.9 + v * .3) * u, P = (v, i) => polar(c, c, v, a(i)).map(z => z.toFixed(1)).join(' ');
    const l = D.map((v, i) => P(r(v), i)).join('L'), b = D.map((_, i) => P(r(0), i)).reverse().join('L');
    p.innerHTML = `<path d="M${b}" fill="none" stroke="#fff" stroke-opacity=".3" stroke-dasharray="2 5"/><path d="M${l}L${b}Z" fill="var(--gv)" opacity=".34"/><path d="M${l}" fill="none" stroke="var(--gv)" stroke-width="${big() ? 3.5 : 3}" stroke-linejoin="round" stroke-linecap="round"/>${[20, 100, 1000, 10000, 20000].map(f => { const [tx, ty] = polar(c, c, 4.35 * u, a(at(f) * (N - 1))); return `<text x="${tx}" y="${ty + 4}" text-anchor="middle" font-size="11" fill="#dfe6f0">${f >= 1000 ? f / 1000 + 'k' : f}</text>`; }).join('')}`;
  });
  const ro = t => { const d2 = 168.5, L = 12.52, b = Math.acos((d2 + L * L - t * t) / (2 * Math.sqrt(d2) * L)) * 180 / Math.PI; return 142.5 - b - 93.2; };
  const sleeve = p => { const [cb, ck] = p.cat === 'music' || p.cat === 'mic' ? HUES[all().indexOf(p) % 3] : INK[p.cat], [l, a] = mini(p, 100, 100, 4.2, 54), sh = k => l.replace(/ (-?[\d.]+)/g, (_, y) => ' ' + (+y + k)); return `<div class="sl ${on(p)}" style="--cb:${cb};--ck:${ck}"><div class="bx"><i class="vn"></i><button class="cv0" style="display:block;width:86%" data-do="pick:${p.id}" aria-label="${esc(p.n)}" title="${esc(p.d)}"><svg viewBox="0 0 100 100" preserveAspectRatio="none"><path d="${a}" fill="currentColor" opacity=".16"/>${[0, 9, 18, 27].map((k, i) => `<path d="${sh(k)}" fill="none" stroke="currentColor" stroke-width="${i ? 1.1 : 3}" opacity="${[1, .7, .45, .25][i]}"/>`).join('')}</svg></button>${star(p)}</div>${cut(p.n, 'b')}</div>`; };
  return `${title(x - 130)}
<div class="deck" style="left:${cx - s / 2}px;top:${cy - s / 2}px;width:${s}px;height:${s}px;--gv:color-mix(in srgb,var(--on) ${st.dark ? 100 : 62}%,#fff)"><i class="shade" style="inset:3% 2% -3%"></i><img src="img/record.webp" alt="" style="width:100%;height:100%"><svg id="gro" style="inset:0;width:100%;height:100%;overflow:visible"></svg>
<div class="lab" id="lab" style="left:50%;top:50%;width:${6.7 * u}px;height:${6.7 * u}px;translate:-50% -50%"><svg viewBox="0 0 100 100" style="position:absolute;inset:0"><circle cx="50" cy="50" r="45" fill="none" stroke="currentColor" opacity=".4"/><circle cx="50" cy="50" r="42" fill="none" stroke="currentColor" opacity=".25"/><path d="M14 72H86M20 78H80" stroke="currentColor" opacity=".4"/></svg><span style="position:absolute;top:17%">${eye(Math.round(1.9 * u), 'currentColor', 'var(--on)')}</span><i style="width:7px;height:7px;border-radius:50%;background:#0b0e13;box-shadow:0 0 0 3px #c3ccd6"></i></div>
<img class="arm" src="img/arm.webp" alt="" style="width:${6 * u}px;left:${s / 2 + 10.3 * u - 3 * u}px;top:${s / 2 - 7.9 * u - 4 * u}px;rotate:${ro(off ? 13.2 : 8.6)}deg"></div>
${infoCard(X, Bt() - ih, lw, ih)}
${st.ed ? card(x, T, cw, Bt() - T, edTall(cw - 36, big() ? 340 : 190)) : card(x, T, cw, Bt() - T, `${rowTop()}${search()}${cats()}${scr(`<div class="slv" style="grid-template-columns:repeat(3,1fr)">${list().map(sleeve).join('')}</div>${list().length ? '' : none}`, 'margin:0 -4px;padding:0 6px 8px 2px')}<div class="ln">${tags()}</div><div class="ln">${(b => big() ? b : b.replace('Обхід — послухати без обробки', 'Без обробки'))(bypass('w', 'style="flex:1;padding:0 8px" '))}${acts()}</div>`, '14px 18px 16px')}`;
};
V[0].pick = () => { if (!still()) $('#lab')?.animate([{ rotate: '-200deg' }, { rotate: '0deg' }], { duration: 900, easing: 'cubic-bezier(.1,.6,.2,1)' }); };

// ——— 2. Пульт ———
const F10 = [31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
V[1] = () => {
  const cw = big() ? 332 : 304, x = R() - cw, lw = x - 12 - X, u = lw / 40, h = 21 * u, y = T + (big() ? 66 : 60), ix = i => (3.35 + 3.7 * i) * u, my = 10.5 * u, tr = 5.15 * u, k = st.dark ? 'k' : 'w', iy = y + h + 12;
  PAINT.push(() => $$('.desk .cap').forEach((c, i) => { const g = clamp(val(D, F10[i]), -9, 9), t = my - g / 9 * tr; c.style.top = t - 2.15 * u + 'px'; const l = $(`#l${i}`), v = $(`#v${i}`); l.style.top = Math.min(t, my) + 'px'; l.style.height = Math.max(2, Math.abs(t - my)) + 'px'; v.textContent = db(val(D, F10[i])) || '0'; }));
  const pad = p => `<div class="pad ${on(p)}" data-do="pick:${p.id}" role="button" tabindex="0" title="${esc(p.n + '. ' + p.d)}"><i></i>${cut(p.n)}${star(p)}</div>`;
  return `${title(lw - 20)}
<div class="desk" style="left:${X}px;top:${y}px;width:${lw}px;height:${h}px"><img src="img/desk${k}.webp" alt="" style="width:100%;height:100%">${[9, 0, -9].map(g => `<span style="left:${1.45 * u}px;top:${my - g / 9 * tr - 9}px;opacity:.75;font-size:11px">${db(g, 0) || 0}</span>`).join('')}
${F10.map((f, i) => `<span id="v${i}" style="left:${ix(i)}px;top:${1.25 * u}px"></span><span style="left:${ix(i)}px;top:${18.35 * u}px;opacity:.8;font-weight:500">${f >= 1000 ? f / 1000 + 'k' : f}</span><i class="led" id="l${i}" style="left:${ix(i) + 1.12 * u}px"></i><img class="cap" src="img/cap.webp" alt="" draggable="false" data-fd="${i}" style="width:${2.3 * u}px;left:${ix(i) - 1.15 * u}px" title="${hz(f)}">`).join('')}</div>
${st.ed ? card(X, iy, lw, Bt() - iy, (big() ? cv(lw - 36, Bt() - iy - 172, { k: 6 }) : '') + edWide(), '14px 18px', 'justify-content:space-between') : big() ? `${card(X, iy, lw, Bt() - iy - (mic() ? 128 : 172), cv(lw - 36, Bt() - iy - (mic() ? 128 : 172) - 16, { k: 6 }), '8px 18px')}${infoCard(X, Bt() - (mic() ? 116 : 160), lw, mic() ? 116 : 160)}` : infoCard(X, iy, lw, Bt() - iy)}
${card(x, T, cw, Bt() - T, `${rowTop()}${search()}${cats()}${scr(`<div class="pads">${list().map(pad).join('')}</div>${list().length ? '' : none}`, 'padding-bottom:4px')}<div class="ln">${tags().split('</span>').slice(1).join('</span>')}<i class="w"></i></div>${st.ed ? '' : `<div class="ln" style="justify-content:flex-end">${acts()}</div>`}${bypass('', 'style="height:38px;border-radius:19px" ')}`, '14px 16px 16px')}`;
};

// ——— 3. Динаміки ———
V[2] = () => {
  const cw = big() ? 356 : 326, x = R() - cw, lw = x - 12 - X, d = [.385, .27, .18].map(k => k * lw), gap = (lw - 14 - d[0] - d[1] - d[2] - 24) / 2, cx = [d[0] / 2 + 13, d[0] + gap + d[1] / 2 + 13, d[0] + d[1] + 2 * gap + d[2] / 2 + 13], cy = d[0] / 2 + 14, y = T + (big() ? 68 : 60), ly = 2 * cy + 2, cyd = y + ly + 46, names = ['Низ', 'Середина', 'Верх'], im = ['low', 'mid', 'high'];
  PAINT.push(() => im.forEach((n, i) => { const s = $(`#a${i}`); if (!s) return; const g = clamp(avg(D, ...BAND[i]), -9, 9), r = d[i] / 2 + 8, A = a => (a - 90) * Math.PI / 180, arc = (a, b) => { const p = polar(0, 0, r, A(Math.min(a, b))), q = polar(0, 0, r, A(Math.max(a, b))); return `M${p}A${r} ${r} 0 ${Math.abs(b - a) > 180 ? 1 : 0} 1 ${q}`; }, e = g / 9 * 135, m = polar(0, 0, r, A(e));
    s.innerHTML = `<g fill="none" stroke-linecap="round"><path d="${arc(-135, 135)}" stroke="currentColor" stroke-opacity=".2" stroke-width="9"/><path d="${arc(0, e || .1)}" stroke="var(--on)" stroke-width="9"/></g><path d="M0 ${-r - 9}V${-r - 4}" stroke="currentColor" stroke-width="2"/><circle cx="${m[0]}" cy="${m[1]}" r="7" fill="var(--solid)" stroke="var(--on)" stroke-width="3"/>`; $(`#t${i}`).textContent = (db(g) || '0') + ' дБ'; }));
  const bars = p => `<span class="br" aria-hidden="true">${BAND.map(b => { const g = clamp(avg(of(p), ...b), -5, 5) / 5 * 50; return `<i><u style="${g >= 0 ? 'bottom' : 'top'}:50%;height:${Math.max(4, Math.abs(g))}%"></u></i>`; }).join('')}</span>`;
  const row = p => `<div class="row ${on(p)}" data-do="pick:${p.id}" role="button" tabindex="0">${bars(p)}<div class="tx">${cut(p.n, 'b')}${cut(p.d, 'small')}</div>${star(p)}</div>`;
  const ih = mic() ? 128 : 160;
  return `${title(lw - 10)}
<div class="drv" style="left:${X}px;top:${y}px;width:${lw}px;height:${ly + 44}px">${im.map((n, i) => `<i class="shade" style="left:${cx[i] - d[i] / 2}px;top:${cy - d[i] / 2 + d[i] * .05}px;width:${d[i]}px;height:${d[i]}px"></i><img src="img/${n}.webp" alt="" style="left:${cx[i] - d[i] / 2}px;top:${cy - d[i] / 2}px;width:${d[i]}px"><svg id="a${i}" style="left:${cx[i]}px;top:${cy}px" width="1" height="1"></svg><i class="hit" data-dr="${i}" title="${names[i]}: тягніть угору або вниз" style="left:${cx[i] - d[i] / 2 - 14}px;top:${cy - d[i] / 2 - 14}px;width:${d[i] + 28}px;height:${d[i] + 28}px"></i><div class="lb" style="left:${cx[i]}px;top:${ly}px"><b style="font-size:17px;font-weight:600" id="t${i}"></b><br><span class="mu sm">${names[i]}</span></div>`).join('')}</div>
${st.ed ? card(X, cyd, lw, Bt() - cyd, `${Bt() - cyd > 235 ? cv(lw - 36, Bt() - cyd - 196, { ax: 1 }) + '<i style="height:6px"></i>' : ''}${edWide()}`, '14px 18px', 'justify-content:space-between;gap:8px') : card(X, cyd, lw, Bt() - cyd, `<div class="ln"><span class="ln" style="flex:1">${big() ? tags() : tags().replace(/^.*?<\/span>/, '')}</span>${big() ? '' : bypass('s').replace('Обхід — послухати без обробки', 'Без обробки')}${acts(big() ? '' : 's')}</div>${cv(lw - 36, Bt() - cyd - (big() ? 88 : 84), { ax: 1 })}`)}
${card(x, T, cw, Bt() - T - ih - 12, `${rowTop()}${search()}${cats()}${scr(`<div class="rows">${list().map(row).join('')}</div>${list().length ? '' : none}`, 'margin:0 -6px')}${big() ? bypass('', 'style="height:38px;border-radius:19px" ') : ''}`, '14px 16px 14px')}
${card(x, Bt() - ih, cw, ih, mic() ? mic3() : small3(), '13px 16px', 'justify-content:space-between;gap:5px')}`;
};
// Те саме, що info(), але для вузької картки
const small3 = () => quick().replace('Швидке перемикання', 'Обрані') + device() + engine().replace('Equalizer APO готовий. Перемикання миттєве, без запитів', 'Equalizer APO').replace('Повернути мій конфіг', 'Мій конфіг');

// ——— 4. Хвиля ———
V[3] = () => {
  const sh = mic() ? 172 : 176, sy = Bt() - sh, z = (T + 86 + sy) / 2 + 4, k = (sy - T - 130) / 19, o = { w: W, h: H, x0: 112, x1: W - 30, z, k, free: 1, ty: sy - 12 }, edge = d => { const l = line(d, o); return `M0 ${l.match(/ ([-\d.]+)/)[1]}${l.replace('M', 'L')}L${W} ${l.match(/([-\d.]+)$/)[1]}`; }, w = () => `${edge(D)}V${H}H0Z`;
  PAINT.push(() => { const a = $('#wv'); if (!a) return; a.setAttribute('d', w()); const s = $('[data-cv]'); $('.ar', s)?.remove(); $('.li', s).setAttribute('d', edge(D)); });
  const old = of(get(st.prev[st.tab])), ghost = edge(old);
  const tile = p => { const [l, a] = mini(p, 138, 64, 2.7, 34); return `<div class="tile ${on(p)}" data-do="pick:${p.id}" role="button" tabindex="0" title="${esc(p.n + '. ' + p.d)}"><svg class="mc" viewBox="0 0 138 64" preserveAspectRatio="none"><path d="${a}" fill="currentColor" opacity=".16"/><path d="${l}" fill="none" stroke="currentColor" stroke-width="2"/></svg>${cut(p.n, 'b')}${star(p)}</div>`; };
  return `<svg style="inset:0;width:${W}px;height:${H}px;pointer-events:none"><defs><linearGradient id="wg" x1="0" y1="0" x2="0" y2="1"><stop stop-color="var(--on)" stop-opacity=".62"/><stop offset="1" stop-color="var(--on)" stop-opacity=".1"/></linearGradient></defs><path id="wv" fill="url(#wg)"/><path d="${ghost}" fill="none" stroke="currentColor" stroke-opacity=".34" stroke-width="1.500" stroke-dasharray="3 6"/></svg>
${cv(W, H, { ...o, ax: 1 }).replace('class="cv"', 'class="cv" style="inset:0"')}
${title(W - 560, st.ed ? 'pointer-events:none;' : '')}
<div style="right:12px;top:${T + 4}px;pointer-events:auto" class="ln">${tabs()}${st.ed ? '' : acts()}</div>
<div class="ln" style="left:100px;top:${T + 58}px;color:var(--bgt)">${tags().replace(/class="tag"/g, 'class="tag" style="background:var(--face);color:inherit"')}<span class="mu sm" style="margin-left:4px;white-space:nowrap">пунктир — ${esc(get(st.prev[st.tab]).n)}</span></div>
${st.ed ? card(X, sy, R() - X, sh, edWide(), '16px 18px', 'justify-content:space-between') : card(X, sy, R() - X, sh, `<div class="ln">${search(`style="width:${big() ? 190 : 150}px"`)}${cats()}<i class="w"></i>${mic() ? '' : `<div class="g">${I('step:-1', 'chevron-left', 'Попередній обраний', 's')}<span class="mu sm" style="white-space:nowrap">${st.fav.indexOf(st.cur.output) + 1 || '—'} з ${st.fav.length}</span>${I('step:1', 'chevron-right', 'Наступний обраний', 's')}${B('ab', 'A/B', 's')}${B('order', 'Порядок', 's')}${big() ? B('keys', 'Клавіші', 's') : ''}</div>`}${adds()}</div>
<div class="scr" data-h style="display:flex;gap:9px;flex:none;margin:0 -8px;padding:0 8px">${list().map(tile).join('') || none}</div>`, '13px 18px', 'justify-content:space-between')}
${st.ed ? '' : `<div class="ln" style="left:${X}px;width:${R() - X}px;top:${sy - 78}px;pointer-events:none"><div class="gl ln" style="border-radius:23px;height:46px;padding:0 8px 0 16px;max-width:${big() || mic() ? 640 : 500}px;pointer-events:auto">${mic() ? `<i class="dot ok"></i>${cut(MIC).replace('class="cut"', 'class="cut mu sm"')}${pills('dn', [['0', 'Вимк'], ['1', 'Легке'], ['2', 'Середнє'], ['3', 'Сильне']], st.dn)}` : `<i class="dot ok" title="Equalizer APO готовий"></i>${cut((st.pin ? 'Діє лише на ' : 'Діє на всі пристрої · грає ') + DEV).replace('class="cut"', 'class="cut mu sm"')}`}<div class="g">${mic() ? '' : B('pin', st.pin ? 'Зняти' : 'Закріпити', 's')}${B('devs', mic() ? 'Обрати' : 'Пристрої…', 's')}${mic() || !big() ? '' : B('detach', 'Мій конфіг', 's')}</div></div><i class="w"></i><div class="gl g" style="border-radius:23px;height:46px;padding:0 6px;pointer-events:auto">${mic() ? B('by', st.by ? 'Повернути обробку' : 'Без обробки', st.by ? 'p' : '') : bypass()}</div></div>`}`;
};

// ——— 5. Мапа звуку ———
function places(w, h, ps) {   // басовитість і близькість голосу з самої кривої, далі назви розсуваються, щоб не налазили
  const m = ps.map(p => { const d = of(p), lo = avg(d, 30, 160), hi = avg(d, 6000, 16000), v = avg(d, 1500, 4500) - avg(d, 150, 500); return { p, x: Math.tanh((hi - lo) / 6), y: Math.tanh((v - 1.2) / 3.2), w: Math.min(p.n.length * 7.1 + 28, 172) + (st.fav.includes(p.id) && !mic() ? 18 : 0) }; });
  for (const k of 'xy') [...m].sort((a, b) => a[k] - b[k]).forEach((q, i) => { q['r' + k] = i / Math.max(1, m.length - 1) * 2 - 1; }); m.forEach(q => { q.x = (q.x + q.rx) / 2; q.y = (q.y + q.ry) / 2; });
  m.forEach(q => { q.x = w / 2 + q.x * (w / 2 - 60); q.y = h / 2 - q.y * (h / 2 - 30); });
  for (let n = 0; n < 260; n++) { for (let i = 0; i < m.length; i++) for (let j = i + 1; j < m.length; j++) { const a = m[i], b = m[j], dx = (a.w + b.w) / 2 + 7 - Math.abs(a.x - b.x), dy = 37 - Math.abs(a.y - b.y); if (dx > 0 && dy > 0) { if (dy * 1.6 < dx) { const s = (a.y <= b.y ? -1 : 1) * dy / 4; a.y += s; b.y -= s; } else { const s = (a.x <= b.x ? -1 : 1) * dx / 4; a.x += s; b.x -= s; } } } m.forEach(q => { q.x = clamp(q.x, q.w / 2, w - q.w / 2); q.y = clamp(q.y, 15, h - 15); }); }
  return m;
}
let MAP = [];
function blend(x, y) {
  const n = MAP.map(q => ({ q, w: 1 / ((q.x - x) ** 2 + (q.y - y) ** 2 + 60) ** 1.4 })).sort((a, b) => b.w - a.w).slice(0, 3), s = n.reduce((a, b) => a + b.w, 0), d = FR.map((_, i) => n.reduce((a, b) => a + b.w / s * of(b.q.p)[i], 0));
  st.by = false; st.mix = { x, y, d, near: n.map(z => [z.q, z.w / s]), n: n.map(z => `«${z.q.p.n}» ${Math.round(z.w / s * 100)} %`).join(' · '), f: [['ls', 90, 0, .7], ['pk', 300, 0, 1], ['pk', 1000, 0, 1], ['pk', 3000, 0, 1], ['pk', 6000, 0, 1.2], ['hs', 10000, 0, .7]].map(([k, f, , q]) => [k, f, Math.round(val(d, k === 'ls' ? 40 : k === 'hs' ? 15000 : f) * 2) / 2, q]) };
}
V[4] = () => {
  const cw = big() ? 384 : 336, x = R() - cw, lw = x - 20 - X, y = T + 62, my = y + 92, mw = lw - 8, mh = Bt() - my - 26, ih = mic() ? 128 : 160, hit = new Set(list().map(p => p.id)); MAP = places(mw, mh, all()); const cur = MAP.find(q => q.p.id === st.cur[st.tab]);
  const pin = q => `<button class="pin ${on(q.p) && !st.mix ? 'on' : ''} ${hit.has(q.p.id) ? '' : 'off'}" data-do="pick:${q.p.id}" title="${esc(q.p.n + '. ' + q.p.d)}" style="left:${q.x}px;top:${q.y}px;width:${q.w}px">${st.fav.includes(q.p.id) && !mic() ? `<svg width="11" height="11" viewBox="0 0 24 24">${IC['star-fill']}</svg>` : ''}${cut(q.p.n)}</button>`;
  const lines = st.mix ? st.mix.near.map(([q, w]) => `<line x1="${st.mix.x}" y1="${st.mix.y}" x2="${q.x}" y2="${q.y}" stroke="var(--on)" stroke-width="${1.5 + w * 7}" stroke-linecap="round" opacity=".6"/>`).join('') : '';
  return `<div style="left:100px;top:43px;width:${lw - 20}px"><h1>Мапа звуку</h1><p class="mu">Натисніть порожнє місце — вийде суміш сусідніх пресетів</p></div>
<div class="ln" style="left:${X}px;top:${y}px;width:${lw}px">${tabs()}${search('style="flex:1"')}${adds()}</div><div style="left:${X}px;top:${y + 44}px">${cats()}</div>
<div class="map" id="map" style="left:${X + 2}px;top:${my}px;width:${mw}px;height:${mh}px"><svg width="${mw}" height="${mh}" style="inset:0;overflow:visible;pointer-events:none"><g fill="none" stroke="currentColor">${[.96, .64, .32].map((r, i) => `<ellipse cx="${mw / 2}" cy="${mh / 2}" rx="${mw / 2 * r}" ry="${mh / 2 * r}" opacity="${.1 + i * .05}"/>`).join('')}<path d="M0 ${mh / 2}H${mw}M${mw / 2} 0V${mh}" opacity=".12"/></g>${lines}</svg>${MAP.map(pin).join('')}${st.mix ? `<i class="me" id="me" style="left:${st.mix.x}px;top:${st.mix.y}px"></i>` : ''}</div>
<span class="ax" style="left:${X + 4}px;top:${Bt() - 19}px">← більше басу</span><span class="ax" style="left:${X + mw / 2}px;top:${Bt() - 19}px;translate:-50% 0">${big() ? 'вище — голос ближче' : 'вище — голос'}</span><span class="ax" style="left:${X + mw}px;top:${Bt() - 19}px;translate:-100% 0">більше верху →</span>
${st.ed ? card(x, T, cw, Bt() - T - ih - 12, edTall(cw - 36, big() ? 200 : 134).replace(/<p class="mu sm">.*?<\/p>/, big() ? '$&' : '')) : card(x, T, cw, Bt() - T - ih - 12, `<div>${head()}</div>${cv(cw - 36, Bt() - T - ih - (big() ? 240 : 226), { ax: 1 })}<i class="w"></i><div class="ln">${st.mix ? `<span class="tag">Запас гучності ${room(goal())}</span>` : big() ? tags() : tags().replace(/^.*?<\/span>/, '')}</div><div class="ln" style="justify-content:flex-end">${mic() || st.mix ? '' : bypass('', 'style="flex:1;padding:0 6px" ').replace('Обхід — послухати без обробки', big() ? 'Без обробки' : 'Без обробки')}${acts()}</div>`)}
${card(x, Bt() - ih, cw, ih, mic() ? mic3() : small3(), '13px 16px', 'justify-content:space-between;gap:5px')}`;
};
V[4].after = () => { const m = $('#map'), c = MAP.find(q => q.p.id === st.cur[st.tab]); if (st.mix) { delete WAS.map; return; } drop('map', m, $('.pin.on', m)); const d = $('.dr', m); if (d) d.remove(); const o = $('.pin.on', m); if (!o) return; const e = document.createElement('i'), was = V[4].was; e.style.cssText = `border-radius:15px;height:30px;background:var(--on);width:${c.w}px;left:${c.x - c.w / 2}px;top:${c.y - 15}px`; m.insertBefore(e, $('.pin', m)); if (was && !still() && (was.x !== c.x || was.y !== c.y)) e.animate([{ width: was.w + 'px', left: was.x - was.w / 2 + 'px', top: was.y - 15 + 'px' }, { width: c.w + 'px', left: c.x - c.w / 2 + 'px', top: c.y - 15 + 'px' }], { duration: 320, easing: 'cubic-bezier(.2,.7,.2,1)' }); V[4].was = { x: c.x, y: c.y, w: c.w }; };

// ——— жести варіантів ———
let hold = null;
$('#win').addEventListener('pointerdown', e => {
  const f = e.target.closest('[data-fd]'), d = e.target.closest('[data-dr]'), m = e.target.closest('#map'), z = $('#win').getBoundingClientRect().width / W;
  if (f) hold = { fc: F10[+f.dataset.fd], k: 'pk', q: 1.4, y: e.clientY, px: z * 5.15 * (R() - (big() ? 332 : 304) - 12 - X) / 40 / 9 }; else if (d) { const i = +d.dataset.dr; hold = { fc: [100, 1200, 8000][i], k: ['ls', 'pk', 'hs'][i], q: [.7, .8, .7][i], y: e.clientY, px: z * 12 }; }
  else if (m && !e.target.closest('.pin') && !st.ed) { hold = { m }; put(e); } if (hold) e.preventDefault();
});
const put = e => { const r = $('#map').getBoundingClientRect(), z = r.width / $('#map').offsetWidth; blend(clamp((e.clientX - r.left) / z, 0, r.width / z), clamp((e.clientY - r.top) / z, 0, r.height / z)); draw(); };
addEventListener('pointermove', e => { if (!hold) return; if (hold.m) return put(e); const s = Math.round((hold.y - e.clientY) / hold.px * 2) / 2; if (!s) return; hold.y -= s * hold.px; band(hold.fc, hold.k, hold.q, s); draw(); }); addEventListener('pointerup', () => { hold = null; });

// ——— вікно ———
const SEC = [['home', 'Головна'], ['sliders', 'Звук', 1], ['gamepad', 'Ігри й сцени'], ['trash', 'Очищення'], ['cpu', 'Оптимізація'], ['power', 'Автозапуск'], ['heart', 'Стан ПК'], ['package', 'Програми'], ['settings', 'Налаштування']], CAPS = ['<path d="M1 5h8"/>', '<rect x="1" y="1" width="8" height="8" rx="2"/>', '<path d="M1 1l8 8M9 1L1 9"/>'];
let sig = '', curId = '';
function draw() {
  const w = $('#win'), l = look(); [W, H] = st.small ? [980, 600] : [1120, 751]; w.classList.toggle('sml', st.small); w.classList.toggle('edt', !!st.ed); w.style.width = W + 'px'; w.style.height = H + 'px'; w.style.margin = `${-H / 2}px 0 0 ${-W / 2}px`; for (const k in l) w.style.setProperty(k, l[k]);
  const s = [st.v, st.set, st.dark, st.small].join(), k = big() ? 48 : 44, y = i => i === 8 ? H - 52 - 96 : 62 + i * k + (i > 5 ? 16 : i > 2 ? 8 : 0);
  if (s !== sig) { sig = s; $$('.sky,.nav,.caps,#page', w).forEach(n => n.remove()); w.insertAdjacentHTML('afterbegin', `${SKY(SETS[st.set].sky[+st.dark])}<div id="page"></div><nav class="nav" aria-label="Розділи"><button style="top:8px" data-do="cap" aria-label="Меню">${eye(24)}</button>${SEC.map(([g, n, a], i) => `<button class="${a ? 'on' : ''}" style="top:${y(i)}px" data-do="nav:${a ? 'sound' : g}" title="${n}" aria-label="${n}">${ic(g)}</button>`).join('')}<button style="top:${H - 52 - 48}px" data-do="theme" title="${st.dark ? 'День' : 'Ніч'}" aria-label="${st.dark ? 'День' : 'Ніч'}">${ic(st.dark ? 'sun' : 'moon')}</button></nav><div class="caps">${CAPS.map((d, i) => `<button aria-label="${['Згорнути', 'Розгорнути', 'Закрити'][i]}" data-bad="${+(i > 1)}" style="left:${5 + i * 40}px"><svg viewBox="0 0 10 10">${d}</svg></button>`).join('')}</div>`); }
  else $$('.nav>.lt,.caps>.lt', w).forEach(n => n.remove());
  PAINT.length = 0; $$('.dim,.dlg', w).forEach(n => n.remove()); G = goal(); D ||= G.slice(); $('#page').innerHTML = V[st.v]();
  if (st.dlg) { const [t, b, f] = DLG[st.dlg](); w.insertAdjacentHTML('beforeend', `<div class="dim" data-do="close"></div><div class="gl dlg" role="dialog" aria-label="${t}"><div class="ln"><h3 style="flex:1;font-size:18px">${t}</h3><div class="g">${I('close', 'x', 'Закрити', 's')}</div></div>${b}<div class="ln g" style="justify-content:flex-end">${f}</div></div>`); }
  after(); V[st.v].after?.(); paint(); run(); const id = st.cur[st.tab]; if (curId && curId !== id) V[st.v].pick?.(); curId = id;
}
function bar() {
  $('#vars').innerHTML = VARS.map((v, i) => `<button data-k="v" data-v="${i}">${i + 1}. ${v[0]}</button>`).join(''); $('#sets').innerHTML = Object.entries(SETS).map(([k, s]) => `<button data-k="set" data-v="${k}"><i style="background:linear-gradient(135deg,${s.lit})"></i>${s.n}</button>`).join('');
  $$('.mock [data-k]').forEach(b => b.setAttribute('aria-pressed', String(typeof st[b.dataset.k] === 'boolean' ? +st[b.dataset.k] || '' : st[b.dataset.k]) === b.dataset.v)); $('#about').textContent = VARS[st.v][1];
}
$('.mock').onclick = e => { const b = e.target.closest('[data-k]'); if (!b) return; const { k, v } = b.dataset; st[k] = k === 'v' ? +v : k === 'set' ? v : !!v; st.mix = null; bar(); draw(); fit(); $(`.mock [data-k="${k}"][data-v="${v}"]`).focus(); };
const fit = () => { const f = $('#fit').getBoundingClientRect(); $('#win').style.scale = Math.min(1, (f.width - 24) / W, (f.height - 24) / H); }; addEventListener('resize', fit);
for (const h of location.hash.slice(1).split('-')) { if (/^[1-5]$/.test(h)) st.v = h - 1; else if (h in SETS) st.set = h; else if (h === 'night') st.dark = true; else if (h === 'small') st.small = true; else if (h === 'mic') st.tab = 'input'; else if (h === 'edit') st.ed = 1; else if (h === 'off') st.by = true; else if (h === 'order' || h === 'devs' || h === 'keys') st.dlg = h; else if (h === 'mix') st.mix = 1; else if (h === 'still') document.documentElement.classList.add('still'); else if (h && get(h)) st.cur[st.tab] = h; }
if (st.ed) { st.ed = null; start(); } if (st.mix) { st.mix = null; bar(); draw(); blend(big() ? 534 : 440, big() ? 349 : 250); }
bar(); draw(); fit();
