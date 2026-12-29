// Комбінації «Рідкого скла», «Макета ПК» і «Трьох панелей»: спільний макет ПК, стан і частини екранів.
const M = {};

// Деталі, які вміє показати Opti. lv — заповнення; у відеокарти в цих макетах його не показано, хоча Opti її навантаження знає
const PART = {
  cpu: { n: 'Процесор', v: '32%', s: 'пік 71%', m: 'Intel Core i5-12400F', lv: 32, i: 'cpu', kv: [['Зараз', '32%'], ['Пік за хвилину', '71%'], ['Живлення', 'Висока продуктивність']] },
  ram: { n: "Пам'ять", v: '30%', s: '9,7 з 31,8 ГБ', m: '31,8 ГБ', lv: 30, i: 'zap', kv: [['Зайнято', '9,7 ГБ'], ['Вільно', '22,1 ГБ'], ['Без перезапуску', '3 год 50 хв']] },
  gpu: { n: 'Відеокарта', v: 'RTX 4060', s: 'NVIDIA GeForce', m: 'NVIDIA GeForce RTX 4060', lv: 0, i: 'gamepad', kv: [['Драйвер', '32.0.15.6094'], ['Пристрій', 'справний']] },
  c: { n: 'Диск C:', v: '330 ГБ', s: 'вільно з 476 ГБ', m: 'SSD, 476 ГБ', lv: 31, i: 'package', kv: [['Вільно', '330 ГБ'], ['Знос', '3 %'], ['Температура', '41 °C'], ['Тимчасові файли', '2,4 ГБ']] },
  d: { n: 'Диск D:', v: '830 ГБ', s: 'вільно з 954 ГБ', m: 'SSD, 954 ГБ', lv: 13, i: 'package', kv: [['Вільно', '830 ГБ'], ['Знос', '3 %'], ['Температура', '38 °C']] },
};
const TP = ['cpu', 'c', 'cpu', 'c', 'gpu', 'gpu', 'gpu', 'cpu']; // на яку деталь діє кожна оптимізація
const many = (n, a, b, c) => `${n} ${n % 10 === 1 && n % 100 !== 11 ? a : n % 10 > 1 && n % 10 < 5 && (n % 100 < 10 || n % 100 > 20) ? b : c}`;

const PAL = {
  std: { board: ['#2c5a55', '#153531', '#1e4641'], trace: '#4a817a', ext: ['#35504f', '#1c3130', '#274140'], cpu: ['#e9f0ee', '#a9bab6', '#c5d3cf'], ram: ['#a6ecd2', '#4fa78a', '#75c9ac'], gpu: ['#ff9b57', '#c95a17', '#e8762f'], c: ['#ffd96b', '#c99a1c', '#e6b93d'], hub: '#35504f', blade: '#ff9b57', off: ['#456f6a', '#26504a', '#356059'] },
  blue: { board: ['#2f4f9e', '#142a63', '#1f3b80'], trace: '#6f8fdc', ext: ['#3a4f86', '#1b2b57', '#28396d'], cpu: ['#f2f5ff', '#a9b6da', '#ccd5ee'], ram: ['#9be8ff', '#2f93c4', '#5cbfe6'], gpu: ['#ff9f6b', '#cc4a3a', '#ec6d4a'], c: ['#ffdf7d', '#cc9a24', '#ecc04b'], hub: '#23356b', blade: '#ff9f6b', off: ['#5470b8', '#2b4388', '#3f5aa0'] },
  ash: { well: '#1d1f4a99', board: ['#34373d', '#1b1d21', '#272a2f'], trace: '#565b66', ext: ['#3f434b', '#23262b', '#30343a'], cpu: ['#eceef4', '#a3a8b6', '#c6cad6'], ram: ['#aab1ff', '#5a63c9', '#7f88ea'], gpu: ['#8d96f8', '#464fb0', '#666fd8'], c: ['#dfe2f0', '#8c91a4', '#b3b8c9'], hub: '#34373d', blade: '#98a0fa', off: ['#4b4f59', '#2c2f36', '#3b3f47'] },
  day: { pad: '#1b45681f', board: ['#ffffff', '#b3c4d6', '#d3deea'], trace: '#b9cbdd', ext: ['#e4ebf2', '#a9bbcd', '#c8d5e2'], cpu: ['#f7fafc', '#a5b7c9', '#cad6e2'], ram: ['#7fd9ee', '#1f8fae', '#48b4d2'], gpu: ['#ff9b6b', '#cf4f2c', '#f0724a'], c: ['#ffd76a', '#d09a1a', '#eeba3c'], hub: '#3c556d', blade: '#ff9b6b', off: ['#e6edf4', '#b4c4d4', '#cfdbe6'] },
};

// Макет ПК. o: s — масштаб, x/y — початок, sel — вибрана деталь, dim — згасити решту, glass — скляні деталі з рівнем, lift — розібраний вигляд
function model(o) {
  const { s, x: X, y: Y, sel, dim, glass, lift = 0 } = o, p = PAL[o.pal || 'std'];
  const P = (x, y, z) => `${(X + (x - y) * .866 * s).toFixed(1)} ${(Y + (x + y) * .5 * s - z * s).toFixed(1)}`;
  const poly = (a, f, e = '') => `<path d="M${a.join('L')}Z" fill="${f}"${e}/>`;
  const box = (x, y, z, w, d, h, [t, l, r], e) => poly([P(x, y, z + h), P(x + w, y, z + h), P(x + w, y + d, z + h), P(x, y + d, z + h)], t, e) + poly([P(x, y + d, z + h), P(x + w, y + d, z + h), P(x + w, y + d, z), P(x, y + d, z)], l, e) + poly([P(x + w, y, z + h), P(x + w, y + d, z + h), P(x + w, y + d, z), P(x + w, y, z)], r, e);
  const fan = (x, y, z, R, c1, c2) => { let d = ''; const e = r => { d = ''; for (let i = 0; i <= 32; i++) { const a = i / 16 * Math.PI; d += (i ? 'L' : 'M') + P(x + r * Math.cos(a), y + r * Math.sin(a), z); } return d; }; return `<path d="${e(R)}Z" fill="${c1}"/>` + rng(7, i => { const a = i * 2 * Math.PI / 7; return poly([P(x, y, z), P(x + R * .92 * Math.cos(a), y + R * .92 * Math.sin(a), z), P(x + R * .92 * Math.cos(a + .5), y + R * .92 * Math.sin(a + .5), z)], c2); }) + `<path d="${e(R * .28)}Z" fill="${c1}"/>`; };
  const Z = typeof lift === 'object' ? { cpu: 0, ram: 0, gpu: 0, c: 0, d: 0, ...lift } : { cpu: lift * 1.5, ram: lift, gpu: lift * .62, c: lift * .5, d: lift * .5 };
  const FOOT = { cpu: [4.4, 3.2, 5.6, 5.6], ram: [12.2, .8, 4, 7.4], gpu: [1.2, 10, 13.4, 3.4], c: [15.6, 9.4, 1.7, 2], d: [15.6, 12, 1.7, 2] };
  const shell = ['#ffffff3d', '#ffffff1c', '#ffffff2e'], edge = ` stroke="#ffffffb3" stroke-width="${(s * .05).toFixed(1)}" stroke-linejoin="round"`;
  // Скляна коробка з рідиною на lv відсотків
  const jar = (x, y, z, w, d, h, c, lv) => (lv ? box(x + .12, y + .12, z + .08, w - .24, d - .24, (h - .16) * lv / 100, c) : '') + box(x, y, z, w, d, h, shell, edge);
  const draw = {
    ram: c => rng(4, i => glass ? jar(12.4 + i * 1.05, 1, Z.ram, .62, 7, 2.7, c, 30) : box(12.4 + i * 1.05, 1, Z.ram, .5, 7, 2.5, c)),
    cpu: c => glass ? jar(4.4, 3.2, Z.cpu, 5.6, 5.6, 3.6, c, 32) : box(4.4, 3.2, Z.cpu, 5.6, 5.6, .5, c) + box(4.8, 3.6, Z.cpu + .5, 4.8, 4.8, 2.3, c) + rng(6, i => `<path d="M${P(4.8, 8.4, Z.cpu + .9 + i * .32)}L${P(9.6, 8.4, Z.cpu + .9 + i * .32)}L${P(9.6, 3.6, Z.cpu + .9 + i * .32)}" fill="none" stroke="#00000040" stroke-width="${(s * .055).toFixed(1)}"/>`) + fan(7.2, 6, Z.cpu + 2.82, 2.2, p.hub, c === p.off ? '#ffffff40' : p.blade),
    gpu: c => (glass ? box(1.2, 10, Z.gpu + .3, 13.4, 3.4, 1.7, c.map(k => k + '8c'), edge) : box(1.2, 10, Z.gpu + .3, 13.4, 3.4, 1.7, c)) + [4.4, 8, 11.6].map(x => fan(x, 11.7, Z.gpu + 2.02, 1.45, glass ? '#ffffff33' : c === p.off ? '#00000040' : p.well || '#5a1f0c99', glass ? '#ffffff8c' : c === p.off ? '#ffffff30' : '#ffffffa6')).join(''),
    c: c => glass ? jar(15.5, 9.3, Z.c, 1.9, 2.1, 1.2, c, 31) : box(15.6, 9.4, Z.c, 1.7, 2, .5, c) + ssd(9.4, Z.c + .5),
    d: c => glass ? jar(15.5, 12, Z.d, 1.9, 2.1, 1.2, c, 13) : box(15.6, 12, Z.d, 1.7, 2, .5, c) + ssd(12, Z.d + .5),
  };
  // Наклейка й мікросхема на диску
  const ssd = (y, z) => poly([P(15.85, y + .25, z), P(17.05, y + .25, z), P(17.05, y + 1.1, z), P(15.85, y + 1.1, z)], '#ffffff73') + poly([P(15.95, y + 1.3, z), P(16.6, y + 1.3, z), P(16.6, y + 1.75, z), P(15.95, y + 1.75, z)], '#00000038');
  const col = k => dim && sel !== k ? p.off : p[k === 'd' ? 'c' : k];
  const halo = k => { const [x, y, w, d] = FOOT[k], m = .45; return poly([P(x - m, y - m, .02), P(x + w + m, y - m, .02), P(x + w + m, y + d + m, .02), P(x - m, y + d + m, .02)], '#ffffff26', ` stroke="${o.ring || '#fff'}" stroke-width="${Math.max(1.5, s * .08).toFixed(1)}"`); };
  const pin = k => { if (!Z[k]) return ''; const [x, y, w, d] = FOOT[k]; return poly([P(x, y, .02), P(x + w, y, .02), P(x + w, y + d, .02), P(x, y + d, .02)], p.pad || '#00000033') + [[x, y + d], [x + w, y + d], [x + w, y]].map(([a, b]) => `<path d="M${P(a, b, 0)}L${P(a, b, Z[k])}" stroke="${o.ring || '#ffffff'}80" stroke-width="1.4" stroke-dasharray="4 5"/>`).join(''); };
  const part = k => `<g class="pt${o.up === k ? ' up' : ''}" style="--z:${(Z[k] * s).toFixed(0)}px" data-part="${k}">${pin(k)}${sel === k ? halo(k) : ''}<g class="bd">${draw[k](col(k))}</g></g>`;
  if (o.only) return { svg: draw[o.only](col(o.only)) };
  // Куди вести виноску
  const top = { cpu: P(7.2, 6, Z.cpu + (glass ? 3.6 : 2.9)), ram: P(15.8, 3, Z.ram + 2.5), gpu: P(2.2, 13.4, Z.gpu + 1), c: P(17, 10.4, Z.c + .5), d: P(16.4, 13.6, Z.d + .5) };
  const board = glass ? box(0, 0, -.6, 18, 15, .6, ['#ffffff1f', '#ffffff14', '#ffffff24'], edge) : box(0, 0, -.6, 18, 15, .6, p.board);
  const svg = `${board}${rng(8, i => `<path d="M${P(1 + i * .5, 9.6, 0)}L${P(1 + i * .5, 13.6 - i * .3, 0)}L${P(16 - i, 13.6 - i * .3, 0)}" fill="none" stroke="${glass ? '#ffffff40' : p.trace}" stroke-width="${(s * .06).toFixed(1)}"/>`)}${glass ? box(.6, .6, 0, 2, 9, 1.6, shell, edge) + box(3.4, .6, 0, 8, 1.6, 1.2, shell, edge) : box(.6, .6, 0, 2, 9, 2, p.ext) + box(3.4, .6, 0, 8, 1.6, 1.4, p.ext)}${o.bare ? ['ram', 'cpu', 'gpu', 'c', 'd'].map(k => `<g class="pt" data-part="${k}">${halo(k)}</g>`).join('') : ['ram', 'cpu', 'gpu', 'c', 'd'].map(part).join('')}`;
  return { svg, top };
}
// Макет на все вікно
const full = (o, more = '') => { const m = model(o); return { ...m, html: `<svg class="full" width="1120" height="752" viewBox="0 0 1120 752">${more}${m.svg}</svg>` }; };
// Маленький макет заданої ширини
const mini = (w, o) => { const s = w / 28.8; return `<svg width="${w}" height="${Math.round(s * 20.4)}" viewBox="0 0 ${w} ${Math.round(s * 20.4)}" role="img" aria-label="Макет ПК">${model({ s, x: s * 13.1, y: s * 3.1, ...o }).svg}</svg>`; };
// Виноски-підписи: [деталь, x, y]
const tags = (top, list, st, cls = '') => `<svg class="full ld" width="1120" height="752" aria-hidden="true">${list.map(([k, x, y]) => { const [a, b] = top[k].split(' ').map(Number), up = b < y || b > y + 58, lim = (v, l, h) => Math.min(h, Math.max(l, v)); return `<path d="M${a} ${b}L${up ? lim(a, x + 18, x + 132) : a < x ? x : x + 150} ${up ? (b < y ? y : y + 58) : lim(b, y + 14, y + 44)}"/><circle cx="${a}" cy="${b}" r="4.5"/>`; }).join('')}</svg>${list.map(([k, x, y]) => `<button class="tag ${cls}${st.part === k ? ' on' : ''}" data-part="${k}" style="left:${x}px;top:${y}px"><span>${PART[k].n}</span><b>${PART[k].v}</b></button>`).join('')}`;

const menu = (a, only) => nav(a, (i, n) => ic(i, 18, 1.9) + (only ? '' : `<span>${n}</span>`));
const kv = l => l.map(([a, b]) => `<div class="kv"><span>${a}</span><b>${b}</b></div>`).join('');
const done = st => 14 + st.on.filter((v, i) => v && T[i][2]).length - 4;
const todo = st => { const n = 16 - done(st); return [['trash', 'Прибрати 2,4 ГБ тимчасових файлів', '<button class="b">Очистити</button>'], n > 0 ? ['cpu', `Увімкнути ${many(n, 'оптимізацію', 'оптимізації', 'оптимізацій')}`, '<button class="b o" data-go="tweaks">Показати</button>'] : null].filter(Boolean).map(([i, t, b]) => `<div class="td">${ic(i, 19)}<span>${t}</span>${b}</div>`).join(''); };
// Подробиці вибраної деталі
const partInfo = st => { const p = PART[st.part], tw = TP.map((k, i) => k === st.part ? i : -1).filter(i => i >= 0); return `<h2>${p.n}</h2><div class="pv">${p.v}</div><p class="mu">${p.m}</p>${p.lv ? `<div class="pb"><i style="width:${p.lv}%"></i></div>` : '<div style="height:14px"></div>'}${kv(p.kv)}${tw.length ? `<h3>Оптимізації деталі</h3>${tw.map(i => `<div class="mt"><span>${T[i][0]}</span>${tsw(st, i)}</div>`).join('')}` : ''}`; };
const tsw = (st, i) => `<button class="sw" role="switch" data-sw="${i}" aria-checked="${!!st.on[i]}" aria-label="${T[i][0]}"><i></i></button>`;
// Подробиці вибраної оптимізації
const twInfo = st => { const t = T[st.tw], on = st.on[st.tw]; return `<h2>${t[0]}</h2><p class="ds">${t[1]}</p>${kv([['Стан', on ? 'увімкнено' : 'вимкнено'], ['Рекомендовано', t[2] ? 'так' : 'справа смаку'], ['Діє на', { cpu: 'процесор', gpu: 'відеокарту', c: 'диск C' }[TP[st.tw]]], ['Права', t[4] ? 'адміністратор' : 'звичайні']])}<button class="b wide" data-sw="${st.tw}">${on ? 'Вимкнути' : 'Увімкнути'}</button>`; };
const row = (st, i, desc = 1) => `<div class="q${st.tw === i ? ' s' : ''}" data-tw="${i}"><button class="qt" data-tw="${i}"><b>${T[i][0]}</b>${desc ? `<p>${T[i][1]}</p>` : ''}</button>${tsw(st, i)}</div>`;
const profs = () => `<div class="pf">${D.profiles.map(p => `<button>${p[0]}</button>`).join('')}</div>`;
const graph = (w, h, c, f) => `<svg width="${w}" height="${h}" viewBox="0 0 ${w} ${h}" preserveAspectRatio="none" aria-hidden="true"><path d="${curve(w, h - 4)}L${w} ${h}L0 ${h}Z" fill="${f}"/><path d="${curve(w, h - 4)}" fill="none" stroke="${c}" stroke-width="2.5"/></svg>`;

const MIXCSS = `${BASE}.w{font-family:Inter,sans-serif;font-size:14.5px;font-weight:450;color:var(--ink)}
.full{position:absolute;left:0;top:0}.pt{cursor:pointer}.ld{pointer-events:none}.ld path{fill:none;stroke:var(--ink);stroke-width:1.5;opacity:.75}.ld circle{fill:var(--ink)}
.gl{background:var(--gl);backdrop-filter:var(--bf);box-shadow:var(--sh);border-radius:var(--r,26px);position:absolute}
.tag{position:absolute;z-index:1;width:150px;height:58px;border-radius:18px;padding:0 16px;background:var(--gl);backdrop-filter:var(--bf);box-shadow:var(--sh);display:flex;flex-direction:column;justify-content:center}.tag span{font-size:13px;line-height:1.2}.tag b{font-size:20px;font-weight:650;letter-spacing:-.03em;line-height:1.15}.tag.on{background:var(--ink);color:var(--inv);backdrop-filter:none}
.br{display:flex;align-items:center;gap:10px;font-size:17px;font-weight:650;height:44px;padding:0 10px;margin-bottom:8px}
.n{display:flex;align-items:center;gap:12px;height:40px;padding:0 12px;border-radius:14px;width:100%;white-space:nowrap}.n.on{background:var(--sel);color:var(--selt);font-weight:600}
h1{font-size:27px;font-weight:650;letter-spacing:-.035em;line-height:1.1}h2{font-size:19px;font-weight:650;letter-spacing:-.02em;line-height:1.2}h3{font-size:14px;font-weight:600;margin:16px 0 4px}
.mu,.kv span,.q p,.ds{color:var(--mu)}.pv{font-size:44px;font-weight:650;letter-spacing:-.05em;line-height:1.1;margin-top:2px}.ds{line-height:1.45;margin:8px 0 10px}
.kv{display:flex;justify-content:space-between;gap:12px;padding:8px 0;border-bottom:1px solid var(--ln)}.kv b{font-weight:600;text-align:right}.kv span{flex:none}
.pb{height:10px;border-radius:5px;background:var(--tr);margin:12px 0 8px}.pb i{display:block;height:100%;border-radius:5px;background:var(--ac)}
.b{height:38px;border-radius:19px;padding:0 18px;background:var(--ac);color:var(--act);font-weight:600;text-align:center;flex:none}.b.o{background:var(--tr);color:var(--ink)}.b.wide{width:100%;height:46px;border-radius:23px;margin-top:16px;font-size:16px}
.td{display:flex;align-items:center;gap:12px;min-height:52px;line-height:1.25;font-weight:500}.td span{flex:1}.td svg{color:var(--wn)}
.sw{width:46px;height:26px;border-radius:13px;background:var(--off);padding:3px;flex:none}.sw i{display:block;width:26px;height:20px;border-radius:10px;background:#fff}.sw[aria-checked=true]{background:var(--on)}.sw[aria-checked=true] i{transform:translateX(14px)}
.mt{display:flex;align-items:center;gap:12px;min-height:44px;line-height:1.25}.mt span{flex:1}
.q{display:flex;align-items:center;gap:16px;border-bottom:1px solid var(--ln);cursor:pointer}.q:last-child{border-bottom-color:transparent}.q.s{background:var(--row);border-radius:14px;border-color:transparent}.qt{flex:1}.q b{font-weight:600;font-size:15px}.q p{font-size:13.5px;line-height:1.35}
.pf{display:grid;grid-template-columns:1fr 1fr;gap:8px}.pf button{height:38px;border-radius:19px;background:var(--tr);text-align:center;font-weight:550}`;

// Темне скло за замовчуванням
const DARK = `--ink:#fff;--inv:#0c1f3d;--mu:#e3eaf6;--ln:#ffffff30;--tr:#ffffff38;--off:#ffffff4a;--on:#2fc274;--ac:#fff;--act:#0c1f3d;--wn:#ffd36b;--sel:#fff;--selt:#0c1f3d;--row:#ffffff2b;--gl:linear-gradient(150deg,#ffffff33,#ffffff12 45%,#ffffff20);--bf:blur(24px) saturate(1.45) brightness(.56);--sh:inset 1.5px 1.5px 1px #ffffff80,inset -1px -1px 1px #ffffff40,0 14px 34px #02103a4d`;

function mountMix(host, id, screen, onGo) {
  const v = M[id], st = v.st ||= { part: 'cpu', tw: 3, on: T.map(t => t[3]) };
  if (screen === 'tweaks') st.part = TP[st.tw];
  const root = host.shadowRoot || host.attachShadow({ mode: 'open' });
  const paint = () => {
    root.innerHTML = `<style>${MIXCSS}${typeof v.css === 'function' ? v.css() : v.css}</style><div class="w">${v[screen](st)}</div>`;
    root.querySelector('.w').onclick = e => {
      const f = s => e.target.closest(s), k = [...root.querySelectorAll('button')].indexOf(f('button'));
      const s = f('[data-sw]'), g = f('[data-go]'), p = f('[data-part]'), t = f('[data-tw]');
      if (g) { if (g.dataset.go !== screen) onGo && onGo(g.dataset.go); return; }
      if (s) { const i = +s.dataset.sw; st.on[i] = st.on[i] ? 0 : 1; st.tw = i; st.part = screen === 'tweaks' ? TP[i] : st.part; } else if (t) { st.tw = +t.dataset.tw; st.part = TP[st.tw]; } else if (p) { st.part = p.dataset.part; const i = TP.indexOf(st.part); if (screen === 'tweaks' && i >= 0) st.tw = i; } else return;
      paint(); if (k >= 0) root.querySelectorAll('button')[k]?.focus({ preventScroll: true });
    };
  };
  paint();
}
