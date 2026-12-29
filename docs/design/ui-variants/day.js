// Спільне для другого кола: «Розібраний ПК» + «Денне скло», режими «День» і «Ніч».
let TH = 'day';
const isDay = () => TH === 'day', pal = () => isDay() ? 'day' : 'blue', ring = () => isDay() ? '#0f2740' : '#ffffff';
const VARS = () => isDay()
  ? `--ink:#0f2740;--inv:#fff;--mu:#3d5872;--ln:#0f274026;--tr:#0f274021;--off:#8499ad;--on:#0f7ad1;--ac:#0f2740;--act:#fff;--wn:#b4480f;--sel:#0f2740;--selt:#fff;--row:#ffffffc7;--pan:#ffffff;--pan2:#eef4f9;--gl:linear-gradient(150deg,#ffffffd1,#ffffff8f 50%,#ffffffb8);--bf:blur(22px) saturate(1.5);--sh:inset 1.5px 1.5px 1px #fff,inset -1px -1px 1px #ffffffb3,0 0 0 1px #1b45681a,0 12px 30px #1b456829;background:#e9f3f8`
  : `--ink:#fff;--inv:#0b2450;--mu:#d9e4f7;--ln:#ffffff2e;--tr:#ffffff33;--off:#ffffff4d;--on:#3aa3ff;--ac:#ffb891;--act:#3a1505;--wn:#ffd08a;--sel:#fff;--selt:#0b2450;--row:#ffffff29;--pan:#14264a;--pan2:#0f1e3d;--gl:linear-gradient(150deg,#ffffff33,#ffffff12 45%,#ffffff21);--bf:blur(22px) saturate(1.4) brightness(.62);--sh:inset 1.5px 1.5px 1px #ffffff78,inset -1px -1px 1px #ffffff3d,0 14px 34px #020c2459;background:#0b1c40`;
// Тло: ті самі хвилі, вдень — ранок, уночі — сутінки
const sky = () => { const c = isDay() ? ['#bfe3f7', '#e9f3f8', '#ffd9c2', '#7cc6ee', '#d9eefa', '#ffe0c9', '#ffab86'] : ['#143a80', '#0d2454', '#1a1c48', '#2a68bd', '#123371', '#2b2450', '#a04a52']; return `<defs><linearGradient id="k1" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="${c[0]}"/><stop offset=".55" stop-color="${c[1]}"/><stop offset="1" stop-color="${c[2]}"/></linearGradient><linearGradient id="k2" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stop-color="${c[3]}"/><stop offset="1" stop-color="${c[4]}"/></linearGradient><linearGradient id="k3" x1="0" y1="1" x2="1" y2="0"><stop offset="0" stop-color="${c[5]}"/><stop offset="1" stop-color="${c[6]}"/></linearGradient></defs><rect width="1120" height="752" fill="url(#k1)"/><path d="M0 60C200 0 260 230 470 190S760 0 1120 40V0H0Z" fill="url(#k2)"/><path d="M0 640C220 560 420 740 700 620S1000 360 1120 330V752H0Z" fill="url(#k3)"/>`; };
const scene = o => { const m = o ? model({ pal: pal(), ring: ring(), ...o }) : { svg: '', top: {} }; return { top: m.top, html: `<svg class="full" width="1120" height="752" viewBox="0 0 1120 752">${sky()}${m.svg}</svg>` }; };
// h = 0 — висота за вмістом
const gp = (x, y, w, h, c, b) => `<section class="gl ${c}" style="left:${x}px;top:${y}px;width:${w}px;${h ? `height:${h}px` : ''}">${b}</section>`;
// Одна деталь окремо, вписана в w × h
const BOX = { cpu: [4.4, 3.2, 5.6, 5.6, 2.9], ram: [12.4, 1, 3.65, 7, 2.5], gpu: [1.2, 10, 13.4, 3.4, 2.1], c: [15.6, 9.4, 1.7, 2, .5], d: [15.6, 12, 1.7, 2, .5] };
const solo = (k, w, h, max = 99) => { const [x, y, a, b, z] = BOX[k], s = Math.min(k === 'c' || k === 'd' ? max * 1.7 : max, (w - 4) / ((a + b) * .866), (h - 4) / ((a + b) * .5 + z)); return `<svg width="${w}" height="${h}" viewBox="0 0 ${w} ${h}" aria-hidden="true">${model({ s, x: w / 2 - ((x + a / 2) - (y + b / 2)) * .866 * s, y: h / 2 - ((x + a / 2) + (y + b / 2)) * .5 * s + z * s / 2, only: k, pal: pal() }).svg}</svg>`; };
const small = (w, o, up = 0) => { const s = w / 28.8, h = Math.round(s * (20.4 + up)); return `<svg class="mo" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}" role="img" aria-label="Макет ПК">${model({ s, x: s * 13.1, y: s * (3.1 + up), pal: pal(), ring: ring(), ...o }).svg}</svg>`; };
const rail2 = a => gp(16, 16, 64, 720, 'rl', `<span class="lg">${eye(28)}</span>${menu(a, 1)}`);
const tabs = a => `<div class="gl tb"><span class="lg">${eye(26)}</span>${nav(a, (i, n, on) => ic(i, 19, 1.9) + (on ? `<b>${n}</b>` : ''))}</div>`;
const twOf = k => TP.map((x, i) => x === k ? i : -1).filter(i => i >= 0);
const cnt = (st, k) => { const l = twOf(k); return l.length ? `${l.filter(i => st.on[i]).length} з ${l.length} увімкнено` : 'нічого змінювати'; };
// Подробиці: у процесора ще й графік
const info = st => partInfo(st).replace('<div class="kv">', (st.part === 'cpu' ? graph(242, 58, 'var(--on)', 'color-mix(in srgb,var(--on) 22%,transparent)') : '') + '<div class="kv">');
const right = st => twOf(st.part).length ? twInfo(st) : info(st);
const apply = () => `${profs()}<button class="b wide">Застосувати</button>`;
const DAYCSS = () => `.w{${VARS()};--r:28px}.wr{position:absolute;right:34px;top:32px;z-index:3}
.rl{padding:12px 8px;display:flex;flex-direction:column;gap:4px;border-radius:32px}.rl .lg{height:52px;display:grid;place-items:center}.rl .n{height:48px;padding:0;justify-content:center;border-radius:24px}.rl .n:last-child{margin-top:auto}
.tb{left:16px;top:16px;height:56px;border-radius:28px;display:flex;align-items:center;gap:2px;padding:0 7px}.tb .lg{width:56px;display:grid;place-items:center}.tb .n{width:auto;min-width:48px;height:42px;border-radius:21px;justify-content:center}.tb .n.on{padding:0 18px}
.pr{padding:52px 20px 20px}.pr .mo,.pr>svg{margin:0 auto 12px}.hi{position:absolute}.hi b{font-size:88px;font-weight:650;letter-spacing:-.07em;line-height:.95;display:block;margin-left:-5px}.hi span{font-size:16px;font-weight:550}
.q{padding:0 12px;margin:0 -12px}.hd{display:flex;align-items:baseline;justify-content:space-between;gap:12px;margin-bottom:8px}.hd span,.c2{color:var(--mu)}
.up .bd{animation:up .45s cubic-bezier(.2,.9,.3,1)}@keyframes up{from{transform:translateY(var(--z))}}@media(prefers-reduced-motion:reduce){.up .bd{animation:none}}`;
