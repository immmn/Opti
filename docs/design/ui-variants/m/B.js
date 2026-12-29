// B. ПК під склом: макет — це все тло, панелі плавають над ним, і крізь них видно деталі.
{
  const p = (x, y, w, h, c, b) => `<section class="gl ${c}" style="left:${x}px;top:${y}px;width:${w}px;height:${h}px">${b}</section>`;
  const bg = `<defs><radialGradient id="b1" cx=".45" cy=".42" r=".75"><stop offset="0" stop-color="#2b746b"/><stop offset=".55" stop-color="#123c3c"/><stop offset="1" stop-color="#082122"/></radialGradient></defs><rect width="1120" height="752" fill="url(#b1)"/>`;
  const shell = (a, m, b) => `${m}${p(16, 16, 196, 720, 'pa', `<div class="br">${eye(26)}Opti</div>${menu(a)}`)}${b}<div class="wr">${wc()}</div>`;
  M.B = {
    css: `.w{${DARK};--inv:#0f2b2c;--act:#0f2b2c;--selt:#0f2b2c;--ac:#ffb27d;--sel:#ffb27d;--mu:#dcebe7;--on:#ff9b57;--bf:blur(20px) saturate(1.3) brightness(.5);--sh:inset 1.5px 1.5px 1px #ffffff70,inset -1px -1px 1px #ffffff38,0 14px 34px #02151640;--r:28px;background:#0f2b2c}
.pa{padding:14px 12px}.wr{position:absolute;right:30px;top:26px;z-index:3}.pr{padding:56px 20px 20px}.sc{padding:12px 22px 12px 16px;display:flex;align-items:center;gap:14px}.sc b{font-size:50px;font-weight:650;letter-spacing:-.06em;line-height:1}.sc span{line-height:1.3}.sc small{display:block;font-size:14px;color:var(--mu)}
.tk{padding:10px 14px 10px 20px;display:grid;grid-template-columns:1fr;align-content:center}.pm{padding:20px 22px}.q{height:66px;padding:0 12px;margin:0 -12px}.hd{display:flex;align-items:baseline;justify-content:space-between;margin-bottom:8px}.hd span{color:var(--mu)}.ft{display:flex;gap:8px;margin-top:12px}.ft .pf{flex:1;grid-template-columns:repeat(4,1fr)}`,
    home: st => { const m = full({ s: 24.5, x: 486, y: 196, sel: st.part, pal: 'std' }, bg); return shell('Головна', m.html, `${p(230, 16, 236, 84, 'sc', `<b>92</b><span>Відмінно<small>стан комп'ютера</small></span>`)}${tags(m.top, [['cpu', 560, 40], ['ram', 660, 112], ['gpu', 232, 470], ['c', 662, 468], ['d', 632, 534]], st)}${p(822, 16, 282, 720, 'pr', partInfo(st))}${p(230, 604, 576, 132, 'tk', todo(st))}`); },
    tweaks: st => { const m = full({ s: 27, x: 560, y: 190, sel: st.part, dim: 1, pal: 'std' }, bg); return shell('Оптимізація', m.html, `${p(230, 16, 576, 720, 'pm', `<div class="hd"><h1>Оптимізації</h1><span>${done(st)} із 16</span></div>${T.map((t, i) => row(st, i)).join('')}<div class="ft">${profs()}</div><button class="b wide" style="margin-top:10px">Застосувати</button>`)}${p(822, 16, 282, 720, 'pr', mini(242, { pal: 'std', sel: st.part, dim: 1 }) + twInfo(st))}`); },
  };
}
