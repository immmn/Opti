// П'ять варіантів. Кожен: html — розмітка, mount — полотна, step — власний рух, draw — кадр, order — черга очищення.
const rgb = h => [1, 3, 5].map(i => parseInt(h.slice(i, i + 2), 16)), tone = (a, b, t, o = 1) => { const x = typeof a === 'string' ? rgb(a) : a, y = typeof b === 'string' ? rgb(b) : b; return `rgba(${x.map((v, i) => Math.round(mix(v, y[i], t)))},${o})`; };
const LED = () => SETS[st.set].dark.on, noise = n => { const x = Math.sin(n * 127.1) * 43758.5453; return x - Math.floor(x); };
const spring = (o, to, dt, w, z) => { for (let k = 0; k < 4; k++) { const h = dt / 4; o.v += ((to - o.x) * w * w - 2 * z * w * o.v) * h; o.x += o.v * h; } if (Math.abs(to - o.x) < 1e-3 && Math.abs(o.v) < 1e-2) { o.x = to; o.v = 0; return false; } return true; };
const V = [];

// ——— 1. Чипи: зайве світиться клітинками в пам'яті справжнього SSD ———
{
  const CELL = 10 * MB, own = []; C.forEach(c => { for (let k = 0, n = c.full ? Math.max(1, Math.round(c.full / CELL)) : 0; k < n; k++) own.push([c, noise(own.length + 7)]); });
  let g, U;
  V.push({
    name: 'Чипи', about: 'З чипів вашого SSD знято кришки. Кожна клітинка — 10 МБ зайвого: позначене світиться, під час очищення клітинки гаснуть. Усі 15 категорій видно без прокрутки.',
    hint: 'Одна клітинка — 10 МБ зайвого. Світяться ті, що зникнуть',
    html(W, H) {
      const th = st.small ? 48 : 62, top = H - 12 - 72 - 10 - 3 * th - 16, room = top - 26 - 98, sw = Math.min(W - 112, room / 5.6 * 20.8), x = 84 + (W - 96 - sw) / 2, y = 98 + (room - sw * 5.5 / 20.8) / 2 - .4 * sw / 20.8; this.at = [x, y, sw];
      return `${head()}${img('ssd', x - sw * .04, y - sw * .04, sw * 1.08)}<p class="hint el" data-t="hint" style="top:${top - 27}px"></p><div class="tiles rows" data-in="3" style="left:84px;right:12px;top:${top}px;height:${3 * th + 16}px;grid-auto-rows:${th}px">${C.map(c => pick(c, `${box}<b class="el">${c.name}</b><s><span data-s="${c.i}"></span>${lockIc(c)}</s>`)).join('')}</div>${bar()}`;
    },
    mount(pg) { const [x, y, sw] = this.at; U = sw / 20.8; g = canvas(x + 6.36 * U, y + 1.11 * U, 12.96 * U, 4.08 * U); pg.querySelector('img').after(g.canvas); },
    draw() {
      g.clearRect(0, 0, g.w, g.h); const p = .27 * U, s = p * .74, on = rgb(LED());
      for (let i = 0; i < 600; i++) {
        const die = Math.floor(i / 150), k = i % 150, x = die * 3.42 * U + Math.floor(k / 15) * p + (p - s) / 2, y = k % 15 * p * 1.007 + (p - s) / 2, [c, n] = own[i] || [];
        let f = 'rgba(150,175,205,.10)';
        if (c && c.left > n) { const near = st.now === c.i && c.left - n < .12, lit = tone(on, '#ffffff', near ? .85 : c.hot * .5, 1); f = c.s > .98 ? lit : tone([96, 112, 134], on, c.s, 1); if (c.s <= .98 && c.hot) f = tone([96, 112, 134], '#ffffff', c.hot * .35); g.globalAlpha = c.s > .5 ? .78 + .22 * noise(i + 99) : .62; }
        g.fillStyle = f; g.fillRect(x, y, s, s); g.globalAlpha = 1;
      }
    },
  });
}

// ——— 2. Пластина: відкритий жорсткий диск, категорії лежать секторами, голівка їх стирає ———
{
  let g, a, U, sp = { x: 0, v: 0 }, goal = 0, hd = { x: 5.35, v: 0 }, last = -1; const D = 6.566, L = 6, TH = Math.atan2(-5.75, -3.17), sect = [];
  const arm = r => TH - Math.acos(clamp((D * D + L * L - r * r) / (2 * D * L), -1, 1)), tip = r => { const t = arm(r); return Math.atan2(5.75 + L * Math.sin(t), 3.17 + L * Math.cos(t)); };
  { const n = C.filter(c => c.full), gap = .02, min = .07, sum = n.reduce((s, c) => s + c.full ** .5, 0), free = Math.PI * 2 - n.length * (gap + min); let t = 0; for (const c of n) { const w = min + free * c.full ** .5 / sum; sect[c.i] = [t, t + w]; t += w + gap; } }
  V.push({
    name: 'Пластина', about: 'Відкритий жорсткий диск. Кожна категорія — сектор на пластині. Наведіть на рядок, і пластина підкрутить його сектор під голівку; під час очищення голівка стирає сектори один за одним.',
    slow: .25,
    html(W, H) {
      const h = H - 12 - 102, w = h * 10.6 / 15.14, x = 88, lx = x + w + 14; this.at = [x, 102, w];
      return `${head()}${img('hdd', x - w * .079, 102 - w * .079, w * 1.158)}<div class="card panel" style="left:${lx}px;right:12px;top:94px;bottom:12px"><div class="top"><div><p class="dim" data-t="what" style="font-size:13px"></p><p class="num" data-t="total"></p><p class="dim el" data-t="files" style="font-size:13px"></p></div>${goBtn}</div><div class="list"><div class="rows">${C.map(c => pick(c, `${box}<b class="el">${c.name}</b><span class="el">${c.desc}</span><s><span data-s="${c.i}"></span>${lockIc(c)}</s>`, '', `height:32px`)).join('')}</div></div><div class="disk"><div><b style="font-weight:600">Диск C:</b><span class="dim" data-t="disk"></span></div>${track}</div></div>`;
    },
    mount(pg) { const [x, y, w] = this.at; U = w / 10.6; g = canvas(x + (.22 + 5.08 - 4.8) * U, y + (.22 + 5.1 - 4.8) * U, 9.6 * U, 9.6 * U); const im = pg.querySelector('img'); im.after(g.canvas); const s = 13.2 * U; g.canvas.insertAdjacentHTML('afterend', img('arm', x + (.22 + 8.25) * U - s / 2, y + (.22 + 10.85) * U - s / 2, s)); a = g.canvas.nextElementSibling; texts(); const l = $('.list', pg), rh = Math.max(29, Math.floor(l.clientHeight / 15)); $$('button', l).forEach(b => { b.style.height = rh + 'px'; }); },
    step(dt, off) {
      const c = C[st.now >= 0 ? st.now : st.hot], s = c && sect[c.i], run = st.phase === 'clean';
      if (s && c.i !== last) { const to = tip(run ? 3.6 : 4.1) - (s[0] + s[1]) / 2, n = Math.PI * 2; goal = sp.x + ((to - sp.x) % n + n * 1.5) % n - Math.PI; }
      last = s ? c.i : run ? last : -1;
      const r = run ? (s ? mix(4.62, 1.75, c.left > 0 ? 1 - c.left : 1) : 4.7) : s ? 4.1 : 5.35;
      if (off) { sp.x = goal; hd.x = r; return false; }
      const m1 = spring(sp, goal, dt, run ? 26 : 14, 1), m2 = run && s ? (hd.x += (r - hd.x) * (1 - Math.exp(-dt * 30)), true) : spring(hd, r, dt, 13, 1); return m1 || m2;
    },
    draw() {
      const p = colors(), on = rgb(st.dark ? SETS[st.set].light.on : p.on), hi = rgb(LED()), m = 4.8 * U; g.clearRect(0, 0, g.w, g.h); g.save(); g.translate(m, m); g.rotate(sp.x);
      for (const c of C) { const s = sect[c.i]; if (!s || c.left <= 0) continue; const R = c.i === st.now ? mix(1.62, 4.62, c.left) : 4.62;
        g.beginPath(); g.arc(0, 0, R * U, s[0], s[1]); g.arc(0, 0, 1.62 * U, s[1], s[0], true); g.closePath(); g.fillStyle = tone(tone([52, 66, 84], on, c.s).match(/[\d.]+/g).slice(0, 3).map(Number), hi, c.hot * .35, mix(.3, .8, c.s)); g.fill();
        g.strokeStyle = 'rgba(255,255,255,.16)'; g.lineWidth = 1; for (let r = 2.1; r < R - .1; r += .5) { g.beginPath(); g.arc(0, 0, r * U, s[0], s[1]); g.stroke(); } }
      g.restore(); const sh = g.createConicGradient(-1.9, m, m); [[0, .34], [.07, .06], [.16, 0], [.3, .1], [.42, .02], [.52, .3], [.6, .05], [.74, 0], [.86, .12], [.94, .04], [1, .34]].forEach(([o, v]) => sh.addColorStop(o, `rgba(255,255,255,${v})`));   // відблиск металу стоїть на місці, поки пластина крутиться
      g.fillStyle = sh; g.beginPath(); g.arc(m, m, 4.62 * U, 0, 7); g.arc(m, m, 1.62 * U, 7, 0, true); g.fill();
      a.style.transform = `rotate(${arm(hd.x) + Math.PI}rad)`;
    },
  });
}

// ——— 3. Шредер: категорії — аркуші в черзі до щілини ———
{
  let el, U, P, top, slot, pile, fx, sc, seq = 0; const S = C.map(() => ({ x: 0, y: null }));
  V.push({
    name: 'Шредер', about: 'Кожна категорія — аркуш у черзі до шредера. Зняли позначку — аркуш відсунувся з черги й лишиться. «Очистити» пропускає решту крізь ножі, смужки падають у кошик.',
    hint: 'Наведіть на аркуш, щоб прочитати, що в ньому', slow: .12, order: l => [...l].reverse(),
    html(W, H) {
      const sw = st.small ? 500 : 620; U = sw / 35; const vis = (st.small ? 10.9 : 12.7) * U, sx = W - 20 - sw, pw = 25.6 * U; slot = H - vis; top = 94; P = (slot - top - 16) / 15; this.at = [sx, pw];
      const lw = sx - 100 - 44;
      return `${head()}<div class="feed" id="feed" style="left:${sx + 4.7 * U - 44}px;top:${top - 8}px;width:${pw + 88}px;height:${slot - top + 8}px">${C.map(c => pick(c, `${box}<b class="el">${c.name}</b><span class="el">${c.desc}</span><s><span data-s="${c.i}"></span>${lockIc(c)}</s>`, '', `width:${pw}px;height:${slot}px;--m:${(P - 21) / 2}px`)).join('')}</div>
${img('shred', sx - sw * .06, slot + .3 * U - sw * .06 - .55 * U, sw * 1.12)}<div id="pile" style="left:${sx + 4.95 * U}px;top:${slot + 8.75 * U}px;width:${25.1 * U}px;height:${10.4 * U}px;border-radius:${.8 * U}px;overflow:hidden"><img src="img/strips.webp" alt="" draggable="false" style="position:absolute;left:0;width:100%"></div>
<div class="left3" style="left:100px;width:${lw}px;top:${st.small ? 112 : 136}px;bottom:28px"><p class="bdim" data-t="what"></p><p class="num big" data-t="total"></p><p class="bdim" data-t="files"></p><p class="bdim" data-t="hint" style="font-size:13px;margin-top:18px;min-height:76px"></p><div style="flex:1"></div><b style="font-weight:600">Диск C:</b>${track}<p class="bdim" data-t="disk" style="font-size:13px;margin-bottom:18px"></p>${goBtn}</div>`;
    },
    mount(pg) { el = $$('#feed button', pg); pile = $('#pile', pg); pile.style.setProperty('--n', 0); fx = canvas(0, 0, 25.1 * U, 10.4 * U); fx.canvas.style.position = 'absolute'; pile.append(fx.canvas); sc = pile.firstChild; S.forEach(s => { s.y = null; }); },
    step(dt, off) {
      const run = st.phase === 'clean' || st.phase === 'done', k = off ? 1 : 1 - Math.exp(-dt * 14); let below = 0, m = false; const list = run ? [...C.filter(c => !c.sel), ...C.filter(c => c.sel)] : C;
      for (let i = 14; i >= 0; i--) {
        const c = list[i], s = S[c.i], e = el[c.i], h = slot - top + 8, base = h - 16 - P * (1 + (run && !c.sel ? 14 - i : below)), y = run && c.sel ? h - (16 + P * (1 + below)) * (c.left > 0 ? 1 : 0) * c.left ** .9 : base; below += c.left;
        if (s.y === null || run && c.sel) s.y = y; else { s.y += (y - s.y) * k; if (Math.abs(y - s.y) > .2) m = true; } const x = 44 + (1 - c.s) * 34 - 3 * noise(c.i + 3);
        e.style.zIndex = i; e.style.height = (c.s > .5 ? slot : P + 9) + 'px'; e.style.transform = `translate(${x}px,${s.y}px)`;
      }
      if (st.phase === 'clean') seq += dt; return m;
    },
    draw() {
      const n = st.phase === 'idle' || st.phase === 'scan' ? 0 : st.phase === 'done' ? 1 : st.freed / plan.sum, vis = (st.small ? 2.1 : 3.9) * U; sc.style.top = mix(vis + 6, vis * .3, n) + 'px'; fx.clearRect(0, 0, fx.w, fx.h);
      if (st.phase === 'clean' && st.now >= 0) for (let i = 0; i < 42; i++) { const x = (i + .5) / 42 * fx.w, d = (seq * 210 + noise(i) * 90) % 90, l = 26 + noise(i + 50) * 22; fx.strokeStyle = i % 3 ? '#f1f4f7' : '#d5dde6'; fx.lineWidth = 3.4; fx.beginPath(); fx.moveTo(x, d - l); fx.quadraticCurveTo(x + 6 * Math.sin(seq * 9 + i), d - l / 2, x + 3 * Math.sin(seq * 7 + i * 2), d); fx.stroke(); }
    },
  });
}

// ——— 4. Ваги: категорії — гирі, стрілка показує, скільки звільниться ———
{
  const all = C.reduce((s, c) => s + c.full, 0) / GB, MAX = [1, 2, 3, 4, 6, 8, 10, 15, 20, 30, 50, 100].find(m => m >= all) || 200, A = 2.356;
  const wide = c => c.full ? 1.5 + 4.4 * clamp((Math.log10(c.full) - 3.6) / 5.95, 0, 1) : 0, BACK = [14, 2, 0, 11, 13], FRONT = [8, 3, 10, 5, 1, 4], X = [];
  for (const [row, s] of [[BACK, 27.6], [FRONT, 20.5]]) { const sum = row.reduce((a, i) => a + wide(C[i]), 0), gap = (s - sum) / (row.length - 1); let x = -s / 2; for (const i of row) { X[i] = x + wide(C[i]) / 2; x += wide(C[i]) + gap; } }
  const nd = { x: 0, v: 0 }; let g, U, W0, cx, y0, w, pan;
  V.push({
    name: 'Ваги', about: 'Кожна категорія — латунна гиря: більше файлів, більша гиря. Стрілка показує, скільки звільниться. Натисніть назву, і гиря зійде з платформи.',
    html(W, H) {
      const ch = st.small ? 86 : 104, sh = ch * 2 + 22, sy = H - 12 - sh; U = Math.min(12.4, (sy - 100) / 36); cx = 84 + (W - 96) / 2; y0 = sy - 9 - 27.2 * U; W0 = U; const l = cx - 16 * U - 24, r = cx + 16 * U + 24, t = y0 - 2 * U, h = sy - 10 - t;
      return `${head()}${img('scale', cx - 16 * U - 32 * U * .0714, y0 + 2.4 * U - 32 * U * .0714, 32 * U * 1.1429)}<img id="pan" src="img/pan.webp" alt="" style="left:${cx - 16 * U}px;top:${y0 - .8 * U}px;width:${32 * U}px">${[...BACK, ...FRONT].map(i => `<img class="wt" data-w="${i}" src="img/weight.webp" alt="" draggable="false">`).join('')}
<div class="side4" style="left:100px;width:${l - 100}px;top:${t}px;height:${h}px"><p class="bdim" data-t="what"></p><p class="num" data-t="total" style="font-size:${st.small ? 40 : 48}px"></p><p class="bdim" data-t="files"></p></div>
<div class="side4" style="left:${r}px;right:28px;top:${t}px;height:${h}px"><b style="font-weight:600;margin-bottom:8px">Диск C:</b>${track}<p class="bdim" data-t="disk" style="font-size:13px;margin:8px 0 18px"></p>${goBtn}</div>
<div class="shelf rows card${st.small ? ' sm' : ''}" data-in="0" style="left:84px;right:12px;top:${sy}px;height:${sh}px;grid-auto-rows:${ch}px">${C.map(c => pick(c, `<b>${c.name}</b><s><span data-s="${c.i}"></span>${lockIc(c)}</s>${box}`, 'c')).join('')}<p class="none">Знята гиря стоїть тут і лишиться на диску</p></div>`;
    },
    mount(pg) { pan = $('#pan', pg); g = canvas(cx - 8.8 * U, y0 + 6.4 * U, 17.6 * U, 17.6 * U); $('img', pg).after(g.canvas); $$('.shelf .bx', pg).forEach(b => { b.style.cssText = 'position:absolute;left:9px;top:9px;width:18px;height:18px'; b.firstChild.style.cssText = 'inset:3px;width:12px;height:12px'; });
      w = $$('.wt', pg).map(e => { const c = C[e.dataset.w], b = $(`.shelf [data-c="${c.i}"]`, pg), s = $('.shelf', pg), k = Math.min(1, (st.small ? 27 : 42) / (wide(c) * U * 1.375)); e.style.width = '200px'; pg.append(e); return { e, c, sx: s.offsetLeft + b.offsetLeft + b.offsetWidth / 2, sy: s.offsetTop + b.offsetTop + (st.small ? 31 : 48), k: wide(c) * U / 200 * k, K: wide(c) * U / 200 * 1.04, x: cx + X[c.i] * U, front: FRONT.includes(c.i) }; }); },
    step(dt, off) { const to = total() / GB; if (off) { nd.x = to; return false; } return spring(nd, to, dt, 11, .42); },
    draw() {
      const sink = clamp(nd.x / MAX, 0, 1.1) * .8 * U; pan.style.transform = `translateY(${sink}px)`;
      for (const o of w) { const { c } = o, t = ease(c.s), up = c.sel ? (1 - c.left) : 0, k = mix(o.k, o.K, t), x = mix(o.sx, o.x, t), y = mix(o.sy, y0 - .12 * U + sink + (o.front ? .32 * U : 0), t) - Math.sin(Math.PI * c.s) * 26 - up * 46; o.e.style.zIndex = o.front ? 3 : 2; o.e.style.opacity = c.sel ? clamp(c.left * 1.6, 0, 1) : 1; o.e.style.filter = c.hot > .02 ? `brightness(${1 + c.hot * .22})` : ''; o.e.style.left = o.e.style.top = 0; o.e.style.transformOrigin = '0 0'; o.e.style.transform = `translate(${x - 100 * k}px,${y - 269.8 * k}px) scale(${k})`; }
      const m = 8.8 * U, R = 8.72 * U, ink = '#1c2836', on = SETS[st.set].light.on, at = v => -A + 2 * A * v / MAX - Math.PI / 2; g.clearRect(0, 0, g.w, g.h); g.save(); g.translate(m, m); g.lineCap = 'butt';
      g.strokeStyle = 'rgba(28,40,54,.10)'; g.lineWidth = .62 * U; g.beginPath(); g.arc(0, 0, .9 * R, at(0), at(MAX)); g.stroke(); if (nd.x > .001) { g.strokeStyle = on; g.beginPath(); g.arc(0, 0, .9 * R, at(0), at(clamp(nd.x, 0, MAX * 1.03))); g.stroke(); }
      const big = MAX <= 10 ? 1 : MAX / 5; g.fillStyle = ink; g.textAlign = 'center'; g.textBaseline = 'middle'; g.font = `600 ${1.55 * U}px 'Segoe UI Variable Text','Segoe UI'`;
      for (let i = 0, n = Math.round(MAX / big * 10); i <= n; i++) { const v = i * big / 10, t = at(v), l = i % 10 ? i % 5 ? .045 : .075 : .12; g.strokeStyle = ink; g.lineWidth = i % 10 ? 1 : 2; g.beginPath(); g.moveTo(Math.cos(t) * R * .845, Math.sin(t) * R * .845); g.lineTo(Math.cos(t) * R * (.845 - l), Math.sin(t) * R * (.845 - l)); g.stroke(); if (i % 10 === 0) g.fillText(v, Math.cos(t) * R * .62, Math.sin(t) * R * .62); }
      g.font = `600 ${1.2 * U}px 'Segoe UI Variable Text','Segoe UI'`; g.fillStyle = '#5a6675'; g.fillText('ГБ', 0, R * .5);
      g.rotate(at(nd.x)); g.fillStyle = 'rgba(20,30,44,.18)'; g.beginPath(); g.moveTo(-.18 * R, 3); g.lineTo(.8 * R, 4); g.lineTo(-.18 * R, 10); g.fill(); g.fillStyle = on; g.beginPath(); g.moveTo(-.2 * R, -.045 * R); g.lineTo(.8 * R, -1); g.lineTo(.8 * R, 1); g.lineTo(-.2 * R, .045 * R); g.fill(); g.fillStyle = ink; g.beginPath(); g.arc(0, 0, .1 * R, 0, 7); g.fill(); g.fillStyle = '#c3ccd6'; g.beginPath(); g.arc(0, 0, .045 * R, 0, 7); g.fill(); g.restore();
    },
  });
}

// ——— 5. Стос: зайве лежить шарами поверх ваших файлів ———
{
  let g, K, cx, cy, T, rows, rh, ry, rx;
  V.push({
    name: 'Стос', about: 'Унизу диск, на ньому плитами лежить зайве: товща плита, більше місця. Зняли позначку — плита висунулася. Очищення знімає решту згори.',
    slow: .1,
    html(W, H) {
      const bt = H - 84, cw = st.small ? 470 : 520; rh = Math.floor((bt - 10 - 90) / 15); ry = 90; rx = W - 12 - cw; K = st.small ? 26.5 : 35; cx = 84 + (rx - 84) / 2 - 6; const bottom = bt - 12; cy = bottom - 3.47 * K; T = cy - 3.47 * K - .78 * K - (st.small ? 96 : 104);
      const w = 1000 / 65.79 * K;
      return `${head()}${img('slab', cx - w * .56, cy - w * .3815, w * 1.12)}<div class="calls rows" data-in="0" style="left:${rx}px;right:12px;top:${ry}px;height:${rh * 15}px">${C.map((c, i) => pick(c, `${box}<b class="el">${c.name}</b><span class="el">${c.desc}</span><s><span data-s="${c.i}"></span>${lockIc(c)}</s>`, '', `left:0;top:${i * rh}px;height:${rh}px`)).join('')}</div>${bar()}`;
    },
    mount(pg, W, H) { g = canvas(84, 84, rx - 84, H - 84 - 84); pg.querySelector('img').after(g.canvas); },
    draw() {
      const p = colors(), on = rgb(p.on), ink = rgb(p['bg-text']); g.clearRect(0, 0, g.w, g.h); g.save(); g.translate(cx - 84, cy - 84 - .78 * K);
      const P = (x, y, z) => [(x - y) * .7071 * K, (x + y) * .4082 * K - z];
      g.save(); g.transform(.7071 * K, .4082 * K, -.7071 * K, .4082 * K, 0, 0); g.textAlign = 'center'; g.textBaseline = 'middle'; g.fillStyle = '#dfe7f0'; g.font = "600 2px 'Segoe UI Variable Text','Segoe UI'"; g.fillText('C:', 0, -.7); g.font = "600 .78px 'Segoe UI Variable Text','Segoe UI'"; g.fillStyle = 'rgba(223,231,240,.8)'; g.fillText(`вільно ${Math.round(DISK.free + st.freed / GB)} ГБ`, 0, 1.2); g.restore();
      const l = C.filter(c => c.full), sum = l.reduce((a, c) => a + c.full ** .42, 0), a = 4.45, b = 2.95, sh = 1.1; let z = 0, order = [...l].reverse(), lines = [];
      order.forEach((c, n) => {
        const t = (5 + (T - 5 * l.length - 2 * l.length) * c.full ** .42 / sum) * Math.min(1, c.left * 1.5), out = (1 - c.s) * sh, lift = c.left < 1 ? (1 - c.left) * 46 : 0, o = clamp(c.left * 1.3, 0, 1); if (c.left <= 0) return;
        const Z = z + lift, base = tone(st.dark ? [96, 108, 126] : [150, 162, 178], on, c.s).match(/[\d.]+/g).slice(0, 3).map(Number), alt = n % 2 ? .1 : 0, q = (pts, f) => { g.beginPath(); pts.forEach((v, i) => i ? g.lineTo(...v) : g.moveTo(...v)); g.closePath(); g.fillStyle = f; g.fill(); };
        const v = [[-a, b], [a, b], [a, -b], [-a, -b]].map(([x, y]) => [x, y + out]), at = (i, d) => P(...v[i], d);
        q([at(0, Z), at(1, Z), at(1, Z + t), at(0, Z + t)], tone(base, '#0a1424', .3 + alt - c.hot * .18, o)); q([at(1, Z), at(2, Z), at(2, Z + t), at(1, Z + t)], tone(base, '#0a1424', .5 + alt - c.hot * .2, o)); q([at(0, Z + t), at(1, Z + t), at(2, Z + t), at(3, Z + t)], tone(base, '#ffffff', .16 + alt * .6 + c.hot * .3, o));
        g.strokeStyle = `rgba(255,255,255,${.55 * o})`; g.lineWidth = 1; g.beginPath(); g.moveTo(...at(0, Z + t)); g.lineTo(...at(1, Z + t)); g.lineTo(...at(2, Z + t)); g.stroke();
        lines.push([at(2, Z + t / 2), c]); z += (t + 2) ;
      });
      for (const [[x, y], c] of lines) { const ex = rx - cx, ey = ry + c.i * rh + rh / 2 - cy + .78 * K, m = ex - 26 - (c.i % 2 ? 0 : 0); g.strokeStyle = tone(ink, on, c.hot, (c.hot ? .9 : .3) * (c.left < 1 ? c.left : 1)); g.lineWidth = 1 + c.hot * .6; g.beginPath(); g.moveTo(x + 2, y); g.lineTo(m, ey); g.lineTo(ex - 2, ey); g.stroke(); }
      g.restore();
    },
  });
}
boot();
