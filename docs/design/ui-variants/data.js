// Спільне для всіх варіантів: дані Opti, значки, помічники.
// Кожен варіант (v/NN.js) додає себе в V: { name, css, home(), tweaks() }.
const V = {};

const NAV = [
  ['home', 'Головна'], ['sliders', 'Звук'], ['gamepad', 'Ігри й сцени'], ['trash', 'Очищення'], ['cpu', 'Оптимізація'],
  ['power', 'Автозапуск'], ['heart', 'Стан ПК'], ['package', 'Програми'], ['palette', 'Вигляд'],
];
// Які пункти меню ведуть на намальовані екрани.
const GO = { 'Головна': 'home', 'Оптимізація': 'tweaks' };

const D = {
  score: 92, cpu: 32, ram: 30, ramText: '9,7 ГБ з 31,8 ГБ',
  checks: [
    ['Місце на диску', '330 ГБ', 100], ['Автозапуск', '5', 100], ['Час без перезавантаження', '3 год 50 хв', 100],
    ["Пам'ять", '30%', 100], ['Оптимізації', '14 / 16', 84], ['Тимчасові файли', '2,4 ГБ', 62],
  ],
  advice: [['Прибрати 2,4 ГБ тимчасових файлів', 'Очистити'], ['Увімкнути 2 рекомендовані оптимізації', 'Показати']],
  disks: [['C:', '330 ГБ', '476 ГБ', 31], ['D:', '830 ГБ', '954 ГБ', 13]],
  sys: [['Процесор', 'Intel Core i5-12400F'], ['Відеокарта', 'NVIDIA GeForce RTX 4060'], ["Пам'ять", '31,8 ГБ'], ['Працює', '3 год 50 хв']],
  hist: [22, 24, 21, 28, 35, 31, 26, 24, 29, 44, 58, 49, 37, 33, 30, 27, 25, 29, 34, 41, 38, 32, 28, 26, 31, 47, 62, 71, 55, 42, 36, 33, 29, 27, 30, 35, 33, 31, 34, 32],
  profiles: [['Ігровий', 'Максимум FPS і мінімум відволікань'], ['Робочий', 'Швидкий інтерфейс без реклами та підказок'], ['Ноутбук', 'Довше від батареї, без зайвого у фоні'], ['Максимум', 'Усе рекомендоване одразу']],
};

// Назва, опис, рекомендовано, увімкнено, потрібні права, група
const T = [
  ['Схема живлення «Висока продуктивність»', 'Процесор не скидає частоту так агресивно, тож програми відгукуються швидше.', 1, 1, 1, 'Швидкодія'],
  ['Прибрати затримку автозапуску', 'Windows чекає близько 10 секунд після входу, перш ніж запускати програми.', 1, 1, 0, 'Швидкодія'],
  ['Пришвидшити появу меню', 'Підменю відкриваються через 100 мс замість 400 мс.', 1, 1, 0, 'Швидкодія'],
  ['Пошук у «Пуску» без Bing', "Пошук шукає лише на комп'ютері: швидше, без реклами.", 1, 0, 1, 'Швидкодія'],
  ['Вимкнути анімації вікон', 'Вікна згортаються й розгортаються миттєво. Справа смаку.', 0, 0, 0, 'Швидкодія'],
  ['Вимкнути ефекти прозорості', 'Панель завдань і меню стають непрозорими.', 0, 1, 0, 'Швидкодія'],
  ['Вимкнути фоновий запис ігор', 'Xbox Game Bar перестає записувати геймплей у фоні.', 1, 1, 0, 'Ігри'],
  ['Увімкнути ігровий режим', 'Windows віддає грі пріоритет і не ставить оновлення під час гри.', 1, 0, 0, 'Ігри'],
];

const PATHS = {
  home: '<path d="M3 9l9-7 9 7v11a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/><path d="M9 22V12h6v10"/>',
  sliders: '<path d="M4 21v-7M4 10V3M12 21v-9M12 8V3M20 21v-5M20 12V3M1 14h6M9 8h6M17 16h6"/>',
  gamepad: '<path d="M6 11h4M8 9v4M15 12h.01M18 10h.01"/><path d="M17.32 5H6.68a4 4 0 0 0-3.978 3.59l-.9 8.01A2.5 2.5 0 0 0 4.29 19.4c.86 0 1.67-.43 2.15-1.15L8 16h8l1.56 2.25c.48.72 1.29 1.15 2.15 1.15a2.5 2.5 0 0 0 2.49-2.8l-.9-8.01A4 4 0 0 0 17.32 5z"/>',
  trash: '<path d="M3 6h18M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6M10 11v6M14 11v6M9 6V4a1 1 0 0 1 1-1h4a1 1 0 0 1 1 1v2"/>',
  cpu: '<rect x="4" y="4" width="16" height="16" rx="2"/><path d="M9 9h6v6H9zM9 1v3M15 1v3M9 20v3M15 20v3M20 9h3M20 14h3M1 9h3M1 14h3"/>',
  power: '<path d="M18.36 6.64a9 9 0 1 1-12.73 0M12 2v10"/>',
  heart: '<path d="M20.84 4.61a5.5 5.5 0 0 0-7.78 0L12 5.67l-1.06-1.06a5.5 5.5 0 0 0-7.78 7.78l1.06 1.06L12 21.23l7.78-7.78 1.06-1.06a5.5 5.5 0 0 0 0-7.78z"/>',
  package: '<path d="M16.5 9.4l-9-5.19M21 16V8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73l7 4a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16zM3.27 6.96L12 12.01l8.73-5.05M12 22.08V12"/>',
  palette: '<path d="M13.5 6.5h.01M17.5 10.5h.01M8.5 7.5h.01M6.5 12.5h.01"/><path d="M12 2C6.5 2 2 6.5 2 12s4.5 10 10 10c.926 0 1.648-.746 1.648-1.688 0-.437-.18-.835-.437-1.125-.29-.289-.438-.652-.438-1.125a1.64 1.64 0 0 1 1.668-1.668h1.996c3.051 0 5.555-2.503 5.555-5.554C21.965 6.012 17.461 2 12 2z"/>',
  lock: '<rect x="3" y="11" width="18" height="11" rx="2"/><path d="M7 11V7a5 5 0 0 1 10 0v4"/>',
  search: '<circle cx="11" cy="11" r="8"/><path d="M21 21l-4.35-4.35"/>',
  zap: '<path d="M13 2L3 14h9l-1 8 10-12h-9l1-8z"/>',
  music: '<path d="M9 18V5l12-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="18" cy="16" r="3"/>',
  check: '<path d="M20 6L9 17l-5-5"/>', right: '<path d="M9 18l6-6-6-6"/>', x: '<path d="M18 6L6 18M6 6l12 12"/>',
};
const ic = (n, s = 20, w = 2) => `<svg class="ic" width="${s}" height="${s}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="${w}" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${PATHS[n]}</svg>`;

const EYE = 'M6 33C16 21 48 21 58 33C48 49 16 49 6 33Z';
const eye = (s = 30, ink = 'currentColor', w = 5.5) => `<svg width="${s}" height="${s}" viewBox="0 6 64 56" role="img" aria-label="Opti"><clipPath id="oe"><path d="${EYE}"/></clipPath><circle cx="32" cy="37" r="11" fill="${ink}" clip-path="url(#oe)"/><path d="${EYE}" fill="none" stroke="${ink}" stroke-width="${w}" stroke-linejoin="round"/></svg>`;

// Перемикач: вигляд задає CSS варіанта.
const sw = (on, label) => `<button class="sw" role="switch" aria-checked="${!!on}" aria-label="${label}"><i></i></button>`;
// Кнопки вікна
const wc = () => `<div class="wc" aria-hidden="true"><svg viewBox="0 0 12 12"><path d="M1 6h10"/></svg><svg viewBox="0 0 12 12"><path d="M1.5 1.5h9v9h-9z"/></svg><svg viewBox="0 0 12 12"><path d="M1.5 1.5l9 9M10.5 1.5l-9 9"/></svg></div>`;
// Меню: fn(значок, назва, активний, номер) дає вміст кнопки
const nav = (active, fn, items = NAV) => items.map(([i, n], k) => `<button class="n${n === active ? ' on' : ''}" ${GO[n] ? `data-go="${GO[n]}"` : ''} aria-label="${n}"${n === active ? ' aria-current="page"' : ''}>${fn(i, n, n === active, k)}</button>`).join('');
// Лінія графіка
const line = (w, h, max = 100, v = D.hist) => v.map((y, i) => `${i ? 'L' : 'M'}${(i * w / (v.length - 1)).toFixed(1)} ${(h - y * h / max).toFixed(1)}`).join('');
const curve = (w, h, max = 100, v = D.hist) => {
  const p = v.map((y, i) => [i * w / (v.length - 1), h - y * h / max]);
  return p.reduce((s, [x, y], i) => { if (!i) return `M${x} ${y.toFixed(1)}`; const [a, b] = p[i - 1], m = ((a + x) / 2).toFixed(1); return `${s}C${m} ${b.toFixed(1)} ${m} ${y.toFixed(1)} ${x.toFixed(1)} ${y.toFixed(1)}`; }, '');
};
const pol = (cx, cy, r, deg) => { const a = (deg - 90) * Math.PI / 180; return [(cx + r * Math.cos(a)).toFixed(1), (cy + r * Math.sin(a)).toFixed(1)]; };
const arc = (cx, cy, r, a, b) => `M${pol(cx, cy, r, a)}A${r} ${r} 0 ${b - a > 180 ? 1 : 0} 1 ${pol(cx, cy, r, b)}`;
const rng = (n, f) => Array.from({ length: n }, (_, i) => f(i)).join('');

const BASE = `:host{display:block}*{box-sizing:border-box;margin:0;min-width:0}
.w{width:1120px;height:752px;overflow:hidden;position:relative;-webkit-font-smoothing:antialiased;text-align:left;line-height:1.35}
button{font:inherit;color:inherit;border:0;background:none;padding:0;cursor:pointer;text-align:inherit;letter-spacing:inherit}
button:focus-visible{outline:2px solid currentColor;outline-offset:2px}
svg{display:block;flex:none}h1,h2,h3{font-size:inherit;font-weight:inherit}
.wc{display:flex;gap:26px;align-items:center}.wc svg{width:11px;height:11px;fill:none;stroke:currentColor;stroke-width:1.1}
.row{display:flex;align-items:center}.sp{flex:1}`;
