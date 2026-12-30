// Сторінка «Ігри й сцени»: п'ять варіантів. #1…#5, далі через дефіс: night, play, назва сцени (game, work, movie, night2), предмет (pc, pad…), still.
const $ = (q, r = document) => r.querySelector(q), $$ = (q, r = document) => [...r.querySelectorAll(q)];
const ic = (n, s = 20) => `<svg class="ic" width="${s}" height="${s}" viewBox="0 0 24 24" aria-hidden="true">${IC[n]}</svg>`;
const SOUNDS = ['Не змінювати', 'Збалансований', 'Кроки', 'Кіно', 'Нічний режим', 'Музика', 'Дзвінки'];
const POWER = { keep: 'Не змінювати', saver: 'Економія', balanced: 'Збалансована', high: 'Висока' };
const SC = {
  game: { n: 'Гра', i: 'gamepad', s: 'Кроки', p: 'high', k: ['Ctrl', 'Alt', '1'], a: [], c: '#3f9bff', halo: '#1f7dff' },
  work: { n: 'Робота', i: 'briefcase', s: 'Збалансований', p: 'balanced', k: ['Ctrl', 'Alt', '2'], a: ['Blender'], c: '#ffffff', halo: '#ffffff' },
  movie: { n: 'Фільм', i: 'film', s: 'Кіно', p: 'balanced', k: [], a: ['VLC'], c: '#ffab5e', halo: '#ff9a50' },
  night: { n: 'Ніч', i: 'moon', s: 'Нічний режим', p: 'saver', k: [], a: [], c: '#ffc27d', halo: '#17265c' },
};
const IDLE = { n: 'Без сцени', s: 'Музика', p: 'balanced', a: [], c: '#dfeaf5' };
const GAMES = [
  ['Cyberpunk 2077', 48, '2 год тому', '64 год'], ['Hades II', 12, 'учора', '31 год'], ['Forza Horizon 5', 205, '3 дні тому', '22 год'], ['Valorant', 352, '5 днів тому', '118 год'],
  ['Stardew Valley', 128, 'тиждень тому', '87 год'], ['The Witcher 3', 20, '2 тижні тому', '140 год'], ['Minecraft', 95, 'місяць тому', '56 год'],
].map(([n, h, w, t]) => ({ n, h, w, t }));
const OPTS = [
  ['priority', 'Вищий пріоритет грі', 'Процесор віддає грі перевагу перед іншими програмами.'],
  ['background', 'Фонові програми тихіше', 'Браузери, хмарні диски, лаунчери отримують нижчий пріоритет. Нічого не закривається.'],
  ['power', 'Висока продуктивність', 'Схема живлення на час гри, потім ваша.'],
  ['osd', 'Підказка на екрані', 'Коротко каже, що ігровий режим увімкнувся.'],
];
const st = { v: 0, dark: false, scene: '', now: false, mode: true, pin: true, auto: true, over: false, sel: 'pc', game: 0, tab: '', opt: { priority: true, background: true, power: true, osd: true }, rules: [['Valorant', 'Кроки', false], ['Discord', 'Дзвінки', false], ['Spotify', 'Музика', true]] };
const VARS = [
  ['1. Стіл', 'Кожна сцена змінює світло в кімнаті й картинку на моніторі. Натисніть предмет: справа відкриються його налаштування.'],
  ['2. ПК у світлі сцени', 'Той самий ПК, що на Головній, але його підсвітка міняється разом зі сценою. Ігровий режим, ігри й програми завжди на виду.'],
  ['3. Екран', 'Сцена показана на широкому моніторі. Виберіть іншу внизу, щоб роздивитися; увімкне її кнопка на екрані.'],
  ['4. Ручка', 'Поверніть ручку мишею, колесом чи стрілками. Праворуч видно, що саме змінить сцена.'],
  ['5. Полиця ігор', 'Спершу ігри: виберіть коробку, і праворуч буде її звук та що Opti робить під час гри. Сцени одним рядком угорі.'],
];
const cur = () => SC[st.scene] || IDLE;

// ——— спільне ———
const sw = on => `<span class="sw" aria-hidden="true"></span>`;
const tog = (id, on, name, desc = '', off) => `<button class="op" role="switch" data-tog="${id}" aria-checked="${on}"${off ? ' aria-disabled="true"' : ''}><div><b>${name}</b>${desc ? `<small>${desc}</small>` : ''}</div>${sw()}</button>`;
const topTog = (id, on, name) => `<button class="top" role="switch" data-tog="${id}" aria-checked="${on}"><h3>${name}</h3>${sw()}</button>`;
const keys = k => k.length ? `<span class="kb">${k.map(x => `<i>${x}</i>`).join('')}</span>` : '<span class="mu">Немає</span>';
const status = () => { const [c, t] = !st.mode ? ['', 'Вимкнено'] : st.now ? ['on', `Зараз грає: ${GAMES[0].n}`] : ['wait', 'Чекає на гру']; return `<div class="stat"><span class="dot ${c}"></span>${t}</div>`; };
const statusHint = () => !st.mode ? 'Opti не стежить за іграми й нічого не змінює.' : st.now ? '1 год 12 хв · вищий пріоритет · 14 фонових тихіше · висока продуктивність' : 'Вмикається сам, щойно гра на екрані, і вимикається, коли ви її закриєте.';
const opts = small => OPTS.map(([k, n, d]) => tog('o-' + k, st.opt[k], n, small ? '' : d, !st.mode)).join('');
const cover = (g, cls = '') => `<span class="cv ${cls}" style="--h:${g.h}">${g.n[0]}</span>`;
const gameRow = (g, i) => `<div class="gm">${cover(g)}<b>${g.n}</b><small>${st.now && !i ? 'зараз' : g.w} · разом ${g.t}</small><button class="ib" aria-label="Прибрати ${g.n}" title="Прибрати зі списку">${ic('x', 16)}</button></div>`;
const rule = ([n, s, run], i) => `<div class="gm">${cover({ n, h: 40 + i * 110 })}<b>${n}</b><small>${s} · ${run ? 'поки працює' : 'на екрані'}</small><button class="ib" aria-label="Прибрати ${n}">${ic('x', 16)}</button></div>`;
const facts = s => `<div class="facts">${ic('music', 17)}<span>${s.s}</span>${ic('zap', 17)}<span>${POWER[s.p]}</span></div>`;
const scBtn = (id, small) => { const s = SC[id], on = st.scene === id; return `<button class="sc${small ? '' : ' gl'}" data-scene="${id}" aria-pressed="${on}">${ic(s.i, 22)}<span><b>${s.n}</b><small>${on ? 'Увімкнено' : st.v ? `${s.s} · ${POWER[s.p]}` : s.s}</small></span></button>`; };
const hd = sub => `<div class="hd"><h1>Ігри й сцени</h1><p class="mu">${sub}</p></div>`;
const line = () => st.scene ? `Увімкнено «${cur().n}». Натисніть її ще раз, і все повернеться` : 'Сцена міняє звук і живлення одним натиском';
const editor = id => { const s = SC[id]; return `<div class="fl"><span>Звук</span><div class="pick">${SOUNDS.slice(0, 6).map(x => `<button data-snd="${x}" aria-pressed="${s.s === x}">${x}</button>`).join('')}</div></div>
<div class="fl"><span>Живлення</span><div class="pick">${Object.entries(POWER).map(([k, n]) => `<button data-pow="${k}" aria-pressed="${s.p === k}">${n}</button>`).join('')}</div></div>
<div class="fl"><span>Клавіша</span>${keys(s.k)}</div>
<div class="fl"><span>Вмикати разом із програмами</span><div class="pick">${s.a.map(a => `<button>${a}</button>`).join('')}<button>Додати програму</button></div></div>`; };

const PANEL = {
  pc: () => ['Ігровий режим', 'Працює сам, поки ви граєте', `${tog('mode', st.mode, 'Стежити за іграми')}<div style="padding:6px 10px 12px">${status()}<p class="mu sm" style="margin-top:4px">${statusHint()}</p></div>${opts()}<div class="fl"><span>Звук у грі</span><div class="pick"><button aria-pressed="true">Не змінювати</button><button>Кроки</button><button>Музика</button></div></div>`],
  pad: () => ['Ігри', 'Нещодавні, найновіша вгорі', GAMES.map(gameRow).join('') + '<div style="padding:10px"><button class="b">Додати гру</button></div>'],
  speakers: () => ['Звук за програмами', "Перейшли на вікно — ввімкнувся його пресет", tog('auto', st.auto, 'Перемикати звук за програмами') + st.rules.map(rule).join('') + `<div style="padding:10px"><button class="b">Додати програму</button></div>${tog('over', st.over, 'Важливіше за сцени й ігровий режим', '', !st.auto)}`],
  note: () => ['Вікно поверх усіх', 'Закріплює активне вікно над іншими', `${tog('pin', st.pin, 'Закріплювати клавішею', 'Натисніть ще раз, щоб зняти. Закріплені вікна є в меню трею.')}<div class="fl"><span>Клавіша</span>${keys(['Ctrl', 'Alt', 'T'])}</div>`],
  monitor: () => { const id = st.scene || st.edit || 'game', s = SC[id]; return [`Сцена «${s.n}»`, st.scene ? 'Увімкнена зараз' : 'Вимкнена', `<div class="fl" style="margin-top:0"><span>Що налаштувати</span><div class="pick">${Object.entries(SC).map(([k, x]) => `<button data-edit="${k}" aria-pressed="${k === id}">${x.n}</button>`).join('')}</div></div>` + editor(id)]; },
};
const TAGS = { monitor: ['Сцена', 'sliders'], speakers: ['Звук за програмами', 'music'], pc: ['Ігровий режим', 'zap'], pad: ['Ігри', 'gamepad'], note: ['Поверх усіх', 'package'] };
const AT = { monitor: [430, 138], speakers: [782, 436], pc: [838, 742], pad: [462, 772], note: [880, 322] };   // тисячні ширини картинки
const side = k => { const [t, d, b] = PANEL[k](); return `<header><h2>${t}</h2><p class="mu">${d}</p></header><div class="scr"><div>${b}</div></div>`; };

// ——— живий екран ———
const im = (n, c, w) => `<img class="${c}" src="img/tv-${n}.webp" alt=""${w ? ` style="${w}"` : ''}>`;
const star = (x, y, r, d) => `<circle class="tw" cx="${x}" cy="${y}" r="${r}" fill="#fff" style="animation-delay:-${d}s"/>`;
const TV = {
  '': im('idle', 'slow'),
  game: im('game0', 'k0') + im('game1', 'k1') + im('game2', 'k2') + im('game3', 'k3') + `<svg viewBox="0 0 960 540" preserveAspectRatio="xMidYMid slice"><path d="M480 227v14M480 259v14M457 250h14M489 250h14" stroke="#fff" stroke-width="3" stroke-linecap="round"/><g class="hud"><rect x="35" y="480" width="245" height="15" rx="7.5" fill="#0a0a24"/><rect x="35" y="480" width="180" height="15" rx="7.5" fill="#46ebbe"/><rect x="35" y="503" width="165" height="10" rx="5" fill="#0a0a24"/><rect x="35" y="503" width="135" height="10" rx="5" fill="#50b4ff"/><circle cx="880" cy="80" r="50" fill="#0e103c" stroke="#b4c8ff" stroke-width="3"/><path d="M880 60l-13 35 13-8 13 8z" fill="#50e6ff"/></g></svg>`,
  work: im('work', 'k0', 'left:0;top:0;width:100%;height:100%') + '<svg viewBox="0 0 960 540" preserveAspectRatio="xMidYMid slice"><rect class="car" x="326" y="409" width="3" height="16" fill="#1c4a82"/></svg>',
  movie: im('movie', 'k0', 'left:0;top:0;width:100%;height:100%') + `<svg viewBox="0 0 960 540" preserveAspectRatio="xMidYMid slice">${[[470, 366, 60], [440, 384, 95], [490, 402, 70], [452, 424, 120], [476, 446, 90]].map(([x, y, w], i) => `<rect class="tw" x="${x - w / 2}" y="${y}" width="${w}" height="2.5" rx="1.2" fill="#ffd9a0" style="animation-delay:-${i * .9}s;animation-duration:${2.2 + i * .4}s"/>`).join('')}</svg>`,
  night: im('night', 'k0', 'left:0;top:0;width:100%;height:100%') + `<svg viewBox="0 0 960 540" preserveAspectRatio="xMidYMid slice">${[[120, 80, 2.4, 0], [260, 160, 1.8, 1.2], [390, 60, 2.6, 2], [520, 190, 1.8, .6], [610, 90, 2.2, 1.7], [830, 70, 2, 2.6], [200, 260, 1.8, .3]].map(a => star(...a)).join('')}</svg>`,
};
const tv = () => `<div class="tv" data-tv>${Object.entries(TV).map(([k, h]) => `<div data-s="${k}" class="${k === shown() ? 'on' : ''}">${h}</div>`).join('')}</div>`;
const shown = () => st.v === 2 ? st.look ?? st.scene : st.scene;
const fade = p => `<div class="fade">${['', ...Object.keys(SC)].map(k => `<img data-s="${k}" class="${k === st.scene ? 'on' : ''}" src="img/${p}-${k || 'idle'}.webp" alt="" draggable="false">`).join('')}</div>`;

// ——— сторінки ———
const ANG = { '': -122, game: -76, work: -30, movie: 16, night: 62 };
const PAGES = [
  () => {
    const [a, b, c] = GEO.tv, W = 676, H = W * GEO.ratio, X = p => p[0] * W, Y = p => p[1] * H;
    const m = [(X(b) - X(a)) / 960, (Y(b) - Y(a)) / 960, (X(c) - X(a)) / 540, (Y(c) - Y(a)) / 540, X(a), Y(a)];
    return `${hd(line())}<div class="room"><div class="shade"></div>${fade('r')}<div class="tvm"><div style="position:absolute;inset:0;transform-origin:0 0"><div class="tv" data-tv style="transform:matrix(${m})">${tv().replace(/^<div[^>]*>|<\/div>$/g, '')}</div></div></div>${Object.keys(TAGS).map(k => `<div class="o" data-o="${k}" style="mask:url(img/o-${k}.webp) 0 0/100% 100%"></div>`).join('')}<svg class="hots" viewBox="0 0 1000 ${Math.round(1000 * GEO.ratio)}" aria-hidden="true">${Object.entries(GEO.hot).filter(([k]) => TAGS[k]).map(([k, l]) => l.map(p => `<polygon data-sel="${k}" points="${p.join(' ')}"/>`).join('')).join('')}</svg>${Object.entries(TAGS).map(([k, [n, i]]) => `<button class="tag" data-sel="${k}" style="left:${AT[k][0] / 10}%;top:${AT[k][1] / 10 / GEO.ratio}%">${ic(i, 15)}${n}</button>`).join('')}</div><div class="scs">${Object.keys(SC).map(k => scBtn(k)).join('')}</div><div class="gl side" data-side>${side(st.sel)}</div>`;
  },
  () => `${hd(line())}<div class="pcv"><div class="halo" style="--halo:${st.scene ? SC[st.scene].halo + '66' : '#fff0'}"></div>${fade('p')}</div><div class="gl lst">${Object.keys(SC).map(k => scBtn(k, 1)).join('')}<div class="more">${st.scene ? `${facts(cur())}${cur().k.length ? keys(cur().k) : ''}` : '<p class="mu sm">Виберіть сцену: ПК і вентилятори світитимуть по-іншому, а звук і живлення перемкнуться.</p>'}</div></div>
  <div class="cells"><div class="gl">${topTog('mode', st.mode, 'Ігровий режим')}<div style="padding:0 10px 6px">${status()}</div><div class="scr">${opts(1)}</div></div><div class="gl"><div class="top"><h3>Ігри</h3><button class="b s">Додати</button></div><div class="scr">${GAMES.map(gameRow).join('')}</div></div><div class="gl">${topTog('auto', st.auto, 'Звук за програмами')}<div class="scr">${st.rules.map(rule).join('')}${tog('pin', st.pin, 'Вікно поверх усіх: Ctrl Alt T')}</div></div></div>`,
  () => { const k = shown(), s = SC[k] || IDLE, on = k === st.scene && k; return `<div class="big">${tv()}<div class="ov"><div class="swap"><h2>${k ? s.n : 'Без сцени'}</h2>${facts(s)}<div class="two">${k ? `<button class="b p" data-scene="${k}">${on ? 'Вимкнути' : 'Увімкнути'}</button><button class="b">Налаштувати</button>${s.k.length ? keys(s.k).replace(/<i>/g, '<i style="background:#ffffff2b">') : ''}` : '<span>Виберіть сцену внизу</span>'}</div></div></div></div>
  <div class="film">${Object.entries(SC).map(([id, x]) => `<button data-look="${id}" aria-pressed="${k === id}"><img src="img/${id === 'game' ? 'th-game' : 'tv-' + id}.webp" alt=""><span>${ic(x.i, 17)}${x.n}${st.scene === id ? '<i class="dot on" style="margin-left:auto"></i>' : ''}</span></button>`).join('')}</div>
  <div class="cells"><div class="gl">${topTog('mode', st.mode, 'Ігровий режим')}<div style="padding:0 10px">${status()}<p class="mu sm" style="margin-top:4px">${statusHint()}</p></div></div><div class="gl"><div class="top"><h3>Ігри</h3><button class="b s">Усі ${GAMES.length}</button></div>${GAMES.slice(0, 2).map(gameRow).join('')}</div><div class="gl">${topTog('auto', st.auto, 'Звук за програмами')}${st.rules.slice(0, 1).map(rule).join('')}${tog('pin', st.pin, 'Вікно поверх усіх')}</div></div>`; },
  () => { const s = cur(), c = 235, pt = (a, r) => { const q = (a - 90) * Math.PI / 180; return [c + r * Math.cos(q), c + r * Math.sin(q)]; }, arc = [pt(-122, 176), pt(62, 176)]; return `${hd(st.scene ? `Увімкнено «${s.n}». Поверніть на «Як було», і все повернеться` : line())}<div class="knb" style="--lamp:${s.c}"><svg class="arc" viewBox="0 0 470 470"><path d="M${arc[0]}A176 176 0 1 1 ${arc[1]}" fill="none" stroke="var(--wire)" stroke-width="3" stroke-linecap="round"/>${Object.values(ANG).map(a => { const p = pt(a, 176); return `<circle cx="${p[0]}" cy="${p[1]}" r="6" fill="var(--bgt)"/>`; }).join('')}</svg><div class="k" role="slider" tabindex="0" aria-label="Сцена" aria-valuemin="0" aria-valuemax="4" aria-valuenow="${ORDER.indexOf(st.scene)}" aria-valuetext="${s.n}" style="--a:${ANG[st.scene]}deg"><img src="img/knob.webp" alt="" draggable="false"><i></i></div>${ORDER.map(k => { const p = pt(ANG[k], 216); return `<button class="pos" data-set="${k}" aria-pressed="${k === st.scene}" style="left:${p[0]}px;top:${p[1]}px">${ic(k ? SC[k].i : 'power', 22)}${k ? SC[k].n : 'Як було'}</button>`; }).join('')}</div>
  <svg class="wires" viewBox="0 0 200 420" style="--lamp:${s.c}">${[52, 209, 366].map((y, i) => { const d = `M0 222C110 222 90 ${y} 197 ${y}`; return `<path class="wb" d="${d}"/><path class="wl${st.scene && !(i === 2 && !s.a.length) ? ' on' : ''}" pathLength="1" d="${d}"/>`; }).join('')}</svg>
  <div class="outs" style="--lamp:${s.c}"><div class="gl out${st.scene ? ' on' : ''}"><span class="icn">${ic('music', 21)}</span><div><small>Звук</small><b>${s.s}</b><small>${st.scene ? `було «${IDLE.s}»` : 'ваш звичайний пресет'}</small></div></div><div class="gl out${st.scene ? ' on' : ''}"><span class="icn">${ic('zap', 21)}</span><div><small>Живлення</small><b>${POWER[s.p]}</b><small>${st.scene ? `було «${POWER[IDLE.p]}»` : 'ваша звичайна схема'}</small></div></div><div class="gl out${st.scene && s.a.length ? ' on' : ''}"><span class="icn">${ic('package', 21)}</span><div><small>Вмикається сама</small><b>${s.a.length ? `Разом із ${s.a[0]}` : 'Лише вручну'}</b>${st.scene ? keys(s.k).replace('Немає', 'Без клавіші') : '<small>поверніть ручку, щоб вибрати сцену</small>'}</div></div></div>
  <div class="strip"><div class="gl">${topTog('mode', st.mode, 'Ігровий режим')}${status()}<div class="ft"><button class="b s">Що він робить</button></div></div><div class="gl"><div class="top"><h3>Ігри</h3><span class="mu">${GAMES.length}</span></div><p class="mu sm">Остання: ${GAMES[0].n}</p><div class="ft"><button class="b s">Список</button><button class="b s">Додати</button></div></div><div class="gl">${topTog('auto', st.auto, 'Звук за програмами')}<p class="mu sm">${st.rules.map(r => r[0]).join(', ')}</p><div class="ft"><button class="b s">Налаштувати</button></div></div><div class="gl">${topTog('pin', st.pin, 'Вікно поверх усіх')}<p class="mu sm">Закріплює активне вікно</p><div class="ft">${keys(['Ctrl', 'Alt', 'T'])}</div></div></div>`; },
  () => { const g = GAMES[st.game], live = st.now && !st.game; return `${hd(st.mode ? 'Ігровий режим увімкнено, ігри додаються самі' : 'Ігровий режим вимкнено, нові ігри не додаються')}<div class="row5">${Object.keys(SC).map(k => scBtn(k)).join('')}</div>
  <div class="gl shelf"><div class="top"><h2>Ігри</h2>${status()}</div><div class="scr boxes">${GAMES.map((x, i) => `<button class="bx" data-game="${i}" aria-current="${i === st.game}"><span class="cv" style="--h:${x.h}">${coverArt(i)}<em>${x.n}</em></span><small>${st.now && !i ? 'зараз' : x.w} · ${x.t}</small>${st.now && !i ? '<span class="live">Грає</span>' : ''}</button>`).join('')}<button class="bx add"><span class="cv">${ic('plus', 26)}</span><small>Додати гру</small></button></div></div>
  <div class="gl side"><header><h2>${g.n}</h2><p class="mu">${live ? 'Грає 1 год 12 хв' : g.w} · разом ${g.t}</p></header><div class="scr"><div class="fl" style="margin-top:0"><span>Звук у цій грі</span><div class="pick">${['Не змінювати', 'Кроки', 'Кіно', 'Музика'].map(x => `<button data-gsnd="${x}" aria-pressed="${(g.s || 'Не змінювати') === x}">${x}</button>`).join('')}</div></div><div style="margin-top:14px">${tog('mode', st.mode, 'Ігровий режим', 'Для всіх ігор. Після гри все повертається.')}${opts(1)}</div><div style="margin-top:14px">${tog('auto', st.auto, 'Звук за програмами', st.rules.map(r => r[0]).join(', '))}${tog('pin', st.pin, 'Вікно поверх усіх', 'Ctrl Alt T')}</div></div></div>`; },
];
const ORDER = ['', 'game', 'work', 'movie', 'night'];
// Обкладинка: вигаданий краєвид, у кожної гри свій
const coverArt = i => { const r = n => { const x = Math.sin((i + 1) * 91.7 + n * 47.3) * 9999; return x - Math.floor(x); }, hill = (y, a, n) => `M0 172V${y}` + [1, 2, 3, 4, 5].map(k => `L${k * 32} ${y - a * r(n + k)}`).join('') + 'V172Z'; return `<svg viewBox="0 0 160 172" preserveAspectRatio="xMidYMid slice" aria-hidden="true"><circle cx="${40 + 80 * r(1)}" cy="${40 + 26 * r(2)}" r="${15 + 12 * r(3)}" fill="#fff" opacity=".5"/><path d="${hill(104, 44, 4)}" fill="#fff" opacity=".18"/><path d="${hill(134, 50, 9)}" fill="#000" opacity=".24"/><path d="${hill(160, 38, 15)}" fill="#000" opacity=".34"/></svg>`; };

// ——— вікно ———
const RAIL = ['home', 'sliders', 'gamepad', 'trash', 'cpu', 'power', 'heart', 'package'];
function sky(c) {
  const stop = (o, h) => `<stop offset="${o}" stop-color="#${h}"/>`;
  return `<svg class="sky" viewBox="0 0 1120 752" preserveAspectRatio="none" aria-hidden="true"><defs><linearGradient id="k1" x1="0" y1="0" x2="1" y2="1">${stop(0, c[0]) + stop(.55, c[1]) + stop(1, c[2])}</linearGradient><linearGradient id="k2">${stop(0, c[3]) + stop(1, c[4])}</linearGradient><linearGradient id="k3" x1="0" y1="1" x2="1" y2="0">${stop(0, c[5]) + stop(1, c[6])}</linearGradient></defs><rect width="1120" height="752" fill="url(#k1)"/><path d="M0 60C200 0 260 230 470 190S760 0 1120 40V0H0Z" fill="url(#k2)"/><path d="M0 640C220 560 420 740 700 620S1000 360 1120 330V752H0Z" fill="url(#k3)"/></svg>`;
}
function paint(keep) {
  const s = EYE[st.dark ? 'dark' : 'light'], p = s.p, w = $('#win'), scr = keep ? $$('.scr', w).map(x => x.scrollTop) : [], f = document.activeElement, id = keep && w.contains(f) && Object.entries(f.dataset)[0];
  const vars = { ink: p.text, mu: p['text-2'], raised: p.raised, hover: p.hover, inv: p.invert, 'inv-t': p['invert-text'], on: '#' + s.accent, off: `color-mix(in srgb,${p['text-3']} ${st.dark ? 45 : 55}%,transparent)`, 'off-l': p['text-3'], bgt: p['bg-text'], bgm: p['bg-text-2'], ok: p.ok, knob: st.dark ? '#10202c' : '#fff', dim: st.dark ? .62 : 1, sky0: '#' + s.sky[1],
    wire: `color-mix(in srgb,${p['bg-text']} 24%,transparent)`, edge: st.dark ? '#ffffff' : '#0f6fd6', tagb: st.dark ? '#13283ee6' : '#fffffff0', tagt: st.dark ? '#fff' : '#12263c',
    gl: st.dark ? 'linear-gradient(150deg,#ffffff33,#ffffff12 45%,#ffffff21)' : 'linear-gradient(150deg,#ffffffd1,#ffffff8f 50%,#ffffffb8)', sh: st.dark ? 'inset 1.5px 1.5px 1px #ffffff78,inset -1px -1px 1px #ffffff3d,0 14px 34px #020c2459' : 'inset 1.5px 1.5px 1px #fff,inset -1px -1px 1px #ffffffb3,0 0 0 1px #1b45681a,0 12px 30px #1b456829' };
  for (const [k, v] of Object.entries(vars)) w.style.setProperty('--' + k, v);
  w.className = `win v${st.v + 1}`;
  const X = d => `<svg viewBox="0 0 12 12"><path d="${d}"/></svg>`;
  w.innerHTML = `${sky(s.sky)}<div class="gl rail" aria-hidden="true">${RAIL.map(n => `<span${n === 'gamepad' ? ' class="on"' : ''}>${ic(n)}</span>`).join('')}<span class="gap">${ic('settings')}</span><span>${ic(st.dark ? 'sun' : 'moon')}</span></div>${PAGES[st.v]()}<div class="gl caps" aria-hidden="true">${X('M1 6h10') + X('M1.5 1.5h9v9h-9z') + X('M1.5 1.5l9 9M10.5 1.5l-9 9')}</div>`;
  $$('.scr', w).forEach((x, i) => { x.scrollTop = scr[i] || 0; }); if (id) $(`#win [data-${id[0]}="${id[1]}"]`)?.focus();
  $$('#vars button').forEach((b, i) => b.setAttribute('aria-pressed', i === st.v)); $$('#mode button').forEach(b => b.setAttribute('aria-pressed', !!b.dataset.dark === st.dark)); $$('#play button').forEach(b => b.setAttribute('aria-pressed', !!b.dataset.now === st.now));
  $('#about').textContent = VARS[st.v][1]; mark();
}
const mark = h => $$('#win [data-o]').forEach(x => { x.classList.toggle('sel', x.dataset.o === st.sel); x.classList.toggle('hov', x.dataset.o === h); }) || $$('#win .tag').forEach(x => x.setAttribute('aria-current', x.dataset.sel === st.sel));
// Те саме вікно з новим станом: картинки не перемальовуються, а переходять одна в одну
function change() {
  const was = {}; $$('#win [data-tv],#win .fade').forEach((x, i) => { was[i] = x; }); const halo = $('.halo'), wires = $$('.wl'), k = $('.k');
  paint(true);
  $$('#win [data-tv],#win .fade').forEach((x, i) => { if (was[i]) { x.replaceWith(was[i]); getComputedStyle(was[i].querySelector('.on') || was[i]).opacity; const s = was[i].matches('.fade') ? st.scene : shown(); requestAnimationFrame(() => $$(':scope>[data-s]', was[i]).forEach(q => q.classList.toggle('on', q.dataset.s === s))); } });
  if (halo) { const h = $('.halo'), to = h.style.getPropertyValue('--halo'); h.replaceWith(halo); getComputedStyle(halo).opacity; requestAnimationFrame(() => halo.style.setProperty('--halo', to)); }
  $$('.wl').forEach((x, i) => { const on = x.classList.contains('on'); x.classList.toggle('on', wires[i]?.classList.contains('on') || false); x.getBoundingClientRect(); requestAnimationFrame(() => x.classList.toggle('on', on)); });
  if (k) { const n = $('.k'), to = n.style.getPropertyValue('--a'); n.style.setProperty('--a', k.style.getPropertyValue('--a')); n.getBoundingClientRect(); requestAnimationFrame(() => n.style.setProperty('--a', to)); }
}
$('#win').addEventListener('click', e => {
  const b = e.target.closest('button,[data-sel]'); if (!b) return; const d = b.dataset;
  if (d.scene) { st.scene = st.scene === d.scene ? '' : d.scene; st.look = undefined; if (st.v === 0 && st.scene) st.sel = 'monitor'; }
  else if ('set' in d) st.scene = d.set; else if (d.look) st.look = d.look; else if (d.sel) st.sel = d.sel; else if (d.edit) { if (st.scene) st.scene = d.edit; st.edit = d.edit; } else if (d.game) st.game = +d.game;
  else if (d.snd) SC[st.scene || st.edit || 'game'].s = d.snd; else if (d.pow) SC[st.scene || st.edit || 'game'].p = d.pow; else if (d.gsnd) GAMES[st.game].s = d.gsnd;
  else if (d.tog) { if (b.getAttribute('aria-disabled')) return; if (d.tog.startsWith('o-')) st.opt[d.tog.slice(2)] = !st.opt[d.tog.slice(2)]; else st[d.tog] = !st[d.tog]; b.setAttribute('aria-checked', b.getAttribute('aria-checked') !== 'true'); return setTimeout(change, 230); }
  else return; change();
});
$('#win').addEventListener('pointerover', e => mark(e.target.closest('[data-sel]')?.dataset.sel));
// Ручка: тягнути, крутити колесом, стрілки
const step = n => { const i = Math.max(0, Math.min(4, ORDER.indexOf(st.scene) + n)); if (ORDER[i] !== st.scene) { st.scene = ORDER[i]; change(); $('.k').focus({ preventScroll: true }); } };
$('#win').addEventListener('keydown', e => { if (e.target.matches('.k') && /^Arrow/.test(e.key)) { e.preventDefault(); step(/Right|Up/.test(e.key) ? 1 : -1); } });
let wheel = 0; $('#win').addEventListener('wheel', e => { if (e.target.closest('.knb') && e.timeStamp - wheel > 180) { wheel = e.timeStamp; step(Math.sign(e.deltaY)); } }, { passive: true });
$('#win').addEventListener('pointerdown', e => {
  const k = e.target.closest('.k'); if (!k) return; const r = k.getBoundingClientRect(), ang = q => Math.atan2(q.clientX - r.x - r.width / 2, -(q.clientY - r.y - r.height / 2)) * 180 / Math.PI; let a = ANG[st.scene], last = ang(e), moved = 0; k.setPointerCapture(e.pointerId);
  k.onpointermove = q => { let d = ang(q) - last; last += d; d = (d + 540) % 360 - 180; moved += Math.abs(d); a = Math.max(-134, Math.min(74, a + d)); k.parentNode.classList.add('drag'); k.style.setProperty('--a', a + 'deg'); };
  k.onpointerup = k.onpointercancel = () => { k.onpointermove = k.onpointerup = k.onpointercancel = null; k.parentNode.classList.remove('drag'); if (moved < 4) return; st.scene = ORDER.reduce((x, y) => Math.abs(ANG[y] - a) < Math.abs(ANG[x] - a) ? y : x); change(); };
});
$('#vars').innerHTML = VARS.map(([n], i) => `<button data-v="${i}">${n}</button>`).join('');
$('.mock').addEventListener('click', e => { const d = e.target.closest('button')?.dataset; if (!d) return; if (d.v) { st.v = +d.v; st.look = undefined; paint(); } else { if ('dark' in d) st.dark = !!d.dark; if ('now' in d) st.now = !!d.now; change(); } });
const fit = () => { const f = $('#fit'), k = Math.min((f.clientWidth - 24) / 1120, (f.clientHeight - 24) / 752, 1.25); $('#win').style.transform = `scale(${k})`; };
for (const w of location.hash.slice(1).split('-')) { if (/^[1-5]$/.test(w)) st.v = w - 1; if (w === 'night') st.dark = true; if (w === 'play') st.now = true; if (w === 'night2') st.scene = 'night'; else if (SC[w] && w !== 'night') st.scene = w; if (TAGS[w]) st.sel = w; if (w === 'still') document.documentElement.classList.add('still'); }
new ResizeObserver(fit).observe($('#fit')); paint();
