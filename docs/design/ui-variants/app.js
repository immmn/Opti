// Інтерфейс живого макета: «Піднята деталь» на Головній, «Список деталей» в «Оптимізації».
const st = { pc: 'my', screen: 'home', part: 'cpu', tw: 0, on: T.map(t => t[3]) };
let sim, rig, root, sel = 'cpu';
const uk = (v, d = 0) => v.toFixed(d).replace('.', ',');
const devs = () => PCS[st.pc][1], byId = id => devs().find(d => d.id === id);
const kit = () => PCS[st.pc][2] || 'desk';
const THUMB = d => kit() === 'lap' ? { cpu: 'ccpu', gpu: 'cgpu', ram: 'lram', disk: 'lnvme', bat: 'lbat' }[d.kind] : d.igpu ? 'cgpu' : d.kind === 'disk' ? d.bus : d.kind;
const pic = (n, w, h) => `<img src="${SPRD[!isDay() && SPR['n_' + n] ? 'n_' + n : n]}" width="${w}" height="${h}" alt="">`;
// Картки внизу: по одній на пристрій. Коли їх понад шість, найчисленніший вид стає однією карткою.
function cards() {
  let c = devs().map(d => ({ k: d.kind, l: [d] }));
  while (c.length > 6) { const n = {}; c.forEach(x => n[x.k] = (n[x.k] || 0) + 1); const k = Object.keys(n).sort((a, b) => n[b] - n[a])[0]; if (n[k] < 2) break; const l = c.filter(x => x.k === k).flatMap(x => x.l), i = c.findIndex(x => x.k === k); c = c.filter(x => x.k !== k); c.splice(i, 0, { k, l }); }
  return c;
}
const short = d => d.kind === 'disk' ? d.v : d.kind === 'gpu' ? d.s : d.n;
// Усі живі тексти пристрою
function live(d) {
  const q = sim.v[d.id], h = sim.h[d.id], p = uk(Math.round(q.lv)) + '%';
  if (d.kind === 'cpu') return { big: p, peak: uk(Math.round(Math.max(...h))) + '%', card: p };
  if (d.kind === 'ram') return { big: p, used: `${uk(d.total * q.lv / 100, 1)} з ${d.total} ГБ`, card: p };
  if (d.kind === 'gpu') return { big: p, card: p, temp: Math.round(q.t) + ' °C', rpm: q.rpm ? q.rpm + ' об/хв' : 'стоять' };
  if (d.kind === 'disk') return { big: uk(q.mb, q.mb < 10 ? 1 : 0) + ' МБ/с', card: d.free > 999 ? uk(d.free / 1024, 1) + ' ТБ' : d.free + ' ГБ' };
  return { big: '74%', card: '74%' };
}
const L = (d, k) => `<span data-l="${d.id}.${k}">${live(d)[k]}</span>`;
const tb = n => n > 999 ? uk(n / 1024, 1) + ' ТБ' : n + ' ГБ';
const facts = d => ({
  cpu: () => [['Пік за хвилину', L(d, 'peak')], ['Ядер', d.cores], ['Живлення', 'висока швидкодія']],
  ram: () => [['Зайнято', L(d, 'used')], ['Планки', `${d.sticks} × ${d.gb} ГБ`]],
  gpu: () => d.igpu ? [['Де вона', 'у процесорі'], ["Пам'ять", 'спільна з ПК'], ['Стан', 'справна']] : [['Температура', L(d, 'temp')], ['Вентилятори', kit() === 'lap' ? 'спільні з процесором' : L(d, 'rpm')], ['Стан', 'справна']],
  disk: () => [['Вільно', `${tb(d.free)} з ${tb(d.size)}`], ['Тип', { nvme: 'SSD, NVMe', ssd: 'SSD, SATA', hdd: 'жорсткий диск' }[d.bus]], ["Здоров'я", 'добре']],
  bat: () => [['Ємність', `${d.health}% від нової`], ['Живлення', 'від мережі']],
}[d.kind]());
const KT = { cpu: 'cpu', gpu: 'gpu', disk: 'c' };
const twsOf = d => d.kind === 'disk' && !d.v.startsWith('C:') ? [] : twOf(KT[d.kind] || '-');
const plot = d => { const h = sim.h[d.id], m = d.kind === 'disk' ? Math.max(20, ...h) : 100, p = h.map((v, i) => `${(i * 242 / 59).toFixed(1)} ${(56 - v / m * 52).toFixed(1)}`).join('L'); return [`M${p}`, `M${p}L242 58L0 58Z`]; };
function panel(d) {
  const card = cards().find(c => c.l.includes(d)), tw = twsOf(d), [a, b] = plot(d), off = d.kind === 'disk' && !place(devs(), kit()).some(i => i.d === d);
  return `${card.l.length > 1 ? `<div class="chips">${card.l.map(x => `<button data-dev="${x.id}" aria-pressed="${x === d}">${short(x)}</button>`).join('')}</div>` : ''}
<h2>${d.kind === 'gpu' && devs().filter(x => x.kind === 'gpu').length > 1 ? short(d) : d.n}</h2><div class="pv">${L(d, 'big')}</div><p class="mu">${d.m}</p>
<svg class="gr" width="242" height="58" viewBox="0 0 242 58" aria-hidden="true"><path class="f" d="${b}"/><path class="l" d="${a}"/></svg>${kv(facts(d))}
${off ? '<p class="nt">Цього диска на макеті не видно: там є місце лише для двох.</p>' : ''}${tw.length ? `<h3>Оптимізації деталі</h3>${tw.map(i => `<div class="mt"><span>${T[i][0].replace('Схема живлення «Висока продуктивність»', 'Схема «Висока продуктивність»')}</span>${tsw(st, i)}</div>`).join('')}` : ''}`;
}
const strip = () => { const c = cards(); return `<div class="strip" style="grid-template-columns:repeat(${c.length},1fr)">${c.map(({ k, l }) => { const d = l[0], on = l.some(x => x.id === sel), many = l.length > 1; return `<button class="gl card${on ? ' on' : ''}${c.length > 5 ? ' nar' : ''}" data-dev="${on ? sel : d.id}" data-ids="${l.map(x => x.id).join(' ')}">${pic(THUMB(d), c.length > 5 ? 54 : 70, 60)}<span><small>${many ? KINDS[k] : d.kind === 'gpu' && devs().filter(x => x.kind === 'gpu').length > 1 ? d.s : d.n}</small><b>${many ? l.length + ' шт.' : L(d, 'card')}</b></span></button>`; }).join('')}</div>`; };
// «Оптимізація»: деталі одним рядком на вид, бо самі оптимізації діють на вид, а не на окрему карту
function groups() { const D = devs(), g = D.filter(d => d.kind === 'gpu'), k = D.filter(d => d.kind === 'disk'), sys = k.find(d => d.v.startsWith('C:')), rest = k.filter(d => d !== sys); return [['cpu', 'Процесор', [D[0]]], ['ram', "Пам'ять", [D.find(d => d.kind === 'ram')]], ['gpu', g.length > 1 ? `Відеокарти, ${g.length}` : 'Відеокарта', g], ['c', 'Диск C:', [sys]], rest.length ? ['d', rest.length > 1 ? `Інші диски, ${rest.length}` : rest[0].n, rest] : null].filter(Boolean); }
const SHELL = b => `${scene().html}${b}<div class="wr">${wc()}</div>`;
const SCREENS = {
  home: () => { const n = 16 - done(st); return SHELL(`${rail2('Головна')}<canvas id="rig" class="rig" style="left:84px;top:62px;width:732px;height:564px"></canvas><div class="hi" style="left:112px;top:28px"><b>92</b><span>Стан: відмінно</span></div>${gp(326, 16, 248, 54, 'do', `2,4 ГБ зайвого<button class="b">Очистити</button>`)}${gp(584, 16, 226, 54, 'do', n > 0 ? `Ще ${many(n, 'оптимізація', 'оптимізації', 'оптимізацій')}<button class="b o" data-go="tweaks" aria-label="Показати оптимізації">${ic('right', 18, 2.2)}</button>` : 'Усе увімкнено')}${gp(822, 16, 282, 600, 'pr', panel(byId(sel)))}${strip()}`); },
  tweaks: () => { const G = groups(), g = G.find(x => x[0] === st.part) || G[0], has = twOf(g[0]).length; return SHELL(`${rail2('Оптимізація')}${gp(92, 16, 252, 720, 'pl', `<h1>Оптимізації</h1><p class="mu">${done(st)} із 16 рекомендованих</p><div class="ps">${G.map(([k, n, l]) => `<button class="p2${k === g[0] ? ' on' : ''}" data-kind="${k}" data-ids="${l.map(x => x.id).join(' ')}">${pic(THUMB(l[0]), 50, 44)}<span><b>${n}</b><small>${cnt(st, k)}</small></span></button>`).join('')}</div><hr><h3 style="margin:4px 10px 0">Профілі</h3>${apply()}`)}${gp(356, 16, 454, 720, 'pm', ['cpu', 'gpu', 'c'].map(k => `<div class="grp${has && k !== g[0] ? ' dimm' : ''}"><h3>${G.find(x => x[0] === k)[1]}</h3>${twOf(k).map(i => row(st, i, 0)).join('')}</div>`).join(''))}${gp(822, 16, 282, 0, 'pr', `<canvas id="rig" class="rig in" style="width:250px;height:196px"></canvas>${has ? twInfo(st) : `<h2>${g[1]}</h2><p class="ds">Тут нічого змінювати: Windows сама добре дає цьому раду.</p>${kv(facts(g[2][0]))}`}`)}`); },
};
const CSS = () => `${DAYCSS()}.rig{position:absolute;z-index:0}.rig.in{position:static;display:block;margin:-6px 0 8px -4px}.rig.hot{cursor:pointer}.hi,.gl,.strip{z-index:1}.hi{pointer-events:none}
.strip{position:absolute;left:96px;right:16px;bottom:16px;display:grid;gap:10px}.card{position:relative;height:104px;border-radius:26px;display:flex;align-items:center;gap:10px;padding:0 12px;min-width:0}.card img,.p2 img{object-fit:contain;flex:none}.card span{min-width:0}.card small{display:block;font-size:13px;color:var(--mu);white-space:nowrap}.card b{font-size:21px;font-weight:650;letter-spacing:-.035em;white-space:nowrap}.card.nar{gap:6px;padding:0 9px}.card.nar b{font-size:18px}.card,.p2{transition:background-color .15s,box-shadow .15s}.card.lit{box-shadow:var(--sh),0 0 0 2.5px var(--on)}.p2.lit{box-shadow:0 0 0 2px var(--on)}.card.on{outline:3px solid var(--ink);outline-offset:-1px}
.do{display:flex;align-items:center;gap:12px;padding:0 8px 0 18px;font-weight:550;white-space:nowrap}.do .b{margin-left:auto}.pr{padding-top:50px}.pr h3{margin-top:14px}.gr{display:block;margin:8px 0 4px}.gr .f{fill:color-mix(in srgb,var(--on) 20%,transparent)}.gr .l{fill:none;stroke:var(--on);stroke-width:2.2;stroke-linejoin:round}.pv,.kv b,.card b{font-variant-numeric:tabular-nums}.kv b span{color:inherit}.nt{margin-top:12px;color:var(--mu);line-height:1.4}
.chips{display:flex;gap:6px;flex-wrap:wrap;margin:0 0 12px}.chips button{height:32px;padding:0 12px;border-radius:16px;background:var(--tr);font-weight:600;font-size:13.5px}.chips [aria-pressed=true]{background:var(--ink);color:var(--inv)}
.pl{padding:20px 12px}.pl h1{padding:0 10px}.pl>.mu{padding:4px 10px 14px}.ps{display:grid;gap:4px}.p2{display:flex;align-items:center;gap:12px;height:66px;border-radius:20px;padding:0 12px}.p2 b{display:block;font-weight:600;font-size:15px;white-space:nowrap}.p2 small{font-size:13px;color:var(--mu);white-space:nowrap}.p2.on{background:var(--row);box-shadow:0 0 0 2px var(--ink)}.pl hr{border:0;border-top:1px solid var(--ln);margin:14px 10px 8px}.pl .pf{padding:0 6px;margin-top:10px}.pl .b.wide{margin:10px 6px 0;width:calc(100% - 12px)}
.pm{padding:18px 24px}.pm h3{margin:12px 0 2px;color:var(--mu)}.q{height:60px}.grp{transition:opacity .2s}.dimm{opacity:.45}.dimm:hover,.dimm:focus-within{opacity:1}`;
let seenPc, seenScreen, dirty = true;
function paint() {
  const f = root.activeElement, key = f && 'button' + ['dev', 'kind', 'tw', 'sw', 'go'].map(k => f.dataset[k] != null ? `[data-${k}="${f.dataset[k]}"]` : '').join(''), nth = f && [...root.querySelectorAll(key)].indexOf(f); dirty = true;
  root.innerHTML = `<style>${MIXCSS}${CSS()}</style><div class="w">${SCREENS[st.screen]()}</div>`;
  const cv = root.getElementById('rig'), home = st.screen === 'home', same = rig && seenPc === st.pc, old = rig, lit = same && seenScreen === st.screen && rig.hov;
  if (same && seenScreen === st.screen) rig.move(cv);
  else { rig = new Rig(cv, home ? 732 : 250, home ? 564 : 196, sim, home ? { room: 1, max: 26 } : { room: 1 }); if (same) { rig.born = -9; rig.ph = old.ph; rig.z = Object.fromEntries(Object.keys(old.z).map(k => [k, 0])); rig.show = { ...old.show }; } }
  seenPc = st.pc; seenScreen = st.screen; aim(); rig.draw();
  const w = root.querySelector('.w'), xy = e => { const r = cv.getBoundingClientRect(); return [(e.clientX - r.left) * rig.w / r.width, (e.clientY - r.top) * rig.h / r.height]; };
  // Підсвітка спільна: деталь на макеті й картка (або рядок списку) з тим самим пристроєм
  const known = id => home || groups().some(g => g[2].some(d => d.id === id)), glow = id => { if (id && !known(id)) id = null; if (rig.hov === id) return; rig.hov = id; dirty = true; cv.classList.toggle('hot', !!id); const ids = id === 'cpu' ? [id, ...devs().filter(d => d.igpu).map(d => d.id)] : [id]; root.querySelectorAll('[data-ids]').forEach(b => b.classList.toggle('lit', !!id && b.dataset.ids.split(' ').some(x => ids.includes(x)))); };
  const over = t => { const b = t?.closest?.('[data-dev],[data-kind]'); return b ? b.dataset.dev || b.dataset.ids.split(' ')[0] : null; };
  cv.onmousemove = e => glow(rig.hit(...xy(e))); w.onmouseover = e => { if (e.target !== cv) glow(over(e.target)); }; w.onfocusin = e => glow(over(e.target)); w.onmouseleave = () => glow(over(root.activeElement)); w.onfocusout = e => { if (!e.relatedTarget) glow(null); };
  if (lit) glow(lit);
  if (key && nth >= 0) root.querySelectorAll(key)[nth]?.focus({ preventScroll: true });
  w.onclick = e => {
    if (e.target === cv) { const id = rig.hit(...xy(e)); if (id && known(id)) home ? pick(id) : kind(groups().find(g => g[2].some(d => d.id === id))[0]); return; }
    const b = e.target.closest('[data-dev],[data-kind],[data-go],[data-sw],[data-tw]'); if (!b) return; const s = b.dataset;
    if (s.dev) pick(s.dev); else if (s.kind) kind(s.kind); else if (s.go) goTo(s.go); else if (s.sw != null) { st.on[s.sw] = st.on[s.sw] ? 0 : 1; if (!home) { st.tw = +s.sw; st.part = TP[st.tw]; } paint(); } else { st.tw = +s.tw; st.part = TP[st.tw]; paint(); }
  };
}
const aim = () => rig.sel = st.screen === 'home' ? [sel] : (groups().find(g => g[0] === st.part) || groups()[0])[2].map(d => d.id);
// Між екранами вибір зберігається: з відеокарти на Головній — до її оптимізацій, і назад
function goTo(s) { if (s === st.screen) return; if (s === 'tweaks') st.part = groups().find(g => g[2].some(d => d.id === sel))?.[0] || 'cpu'; else { const g = groups().find(g => g[0] === st.part)[2]; if (!g.some(d => d.id === sel)) sel = g[0].id; } st.screen = s; window.onScreen?.(); if (s === 'tweaks') kind(st.part); else paint(); }
const pick = id => { sel = id; paint(); };
const kind = k => { st.part = k; const l = twOf(k); if (l.length && !l.includes(st.tw)) st.tw = l[0]; paint(); };
function setPc(k) { const m = sim?.mode; st.pc = k; sel = 'cpu'; st.part = groups().some(g => g[0] === st.part) ? st.part : 'cpu'; sim = new Sim(devs(), kit()); if (m) sim.mode = m; seenPc = null; paint(); }
function refresh() { root.querySelectorAll('[data-l]').forEach(e => { const [id, k] = e.dataset.l.split('.'), t = live(byId(id))[k]; if (e.textContent !== t) e.textContent = t; }); const g = root.querySelector('.gr'); if (g && st.screen === 'home') { const [a, b] = plot(byId(sel)); g.children[0].setAttribute('d', b); g.children[1].setAttribute('d', a); } }
// 30 кадрів на секунду, як планується в програмі; показники — раз на секунду
async function start(host) { root = host.attachShadow({ mode: 'open' }); await load3d(); setPc('my'); let last = 0, tick = 0, vis = true; new IntersectionObserver(e => vis = e[0].isIntersecting).observe(host); const loop = t => { requestAnimationFrame(loop); if (!vis || t - last < 31) return; const dt = Math.min(.1, (t - last) / 1000); last = t; if ((tick += dt) >= 1) { tick = 0; sim.tick(); refresh(); dirty = true; } if (RM.matches && !dirty) return; dirty = false; rig.step(dt); rig.draw(); }; requestAnimationFrame(loop); }
