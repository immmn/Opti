// H. Вежа: деталі підняті одна над одною високо, підписи стоять на рівні свого шару.
{
  const Z = { c: 3, d: 3, gpu: 7, ram: 10.5, cpu: 14 };
  const side = { cpu: 1, ram: 1, c: 1, gpu: 0, d: 0 };
  const cards = (st, top, L, R) => { const at = Object.keys(PART).map(k => { const [a, b] = top[k].split(' ').map(Number); return [k, a, b, side[k] ? R : L, b - 31]; }); return `<svg class="full ld" width="1120" height="752" aria-hidden="true">${at.map(([k, a, b, x]) => `<path d="M${a} ${b}H${side[k] ? x : x + 172}"/><circle cx="${a}" cy="${b}" r="4.5"/>`).join('')}</svg>${at.map(([k, , , x, y]) => `<button class="tag${st.part === k ? ' on' : ''}" data-part="${k}" style="left:${x}px;top:${y}px"><span>${PART[k].n}</span><b>${PART[k].v}</b></button>`).join('')}`; };
  M.H = {
    css: () => `${DAYCSS()}.tag{width:172px;height:62px;border-radius:20px}.tag b{font-size:22px}.tk{display:grid;grid-template-columns:1fr 1fr;align-items:center;padding:0 10px 0 20px;gap:22px}.pr{padding-top:22px}.pm{padding:20px 24px}.q{height:62px}.ft{margin-top:12px}.ft{display:flex;gap:8px}.ft .pf{flex:1;grid-template-columns:repeat(4,1fr)}.ft .b{padding:0 22px}.tw2{padding:22px 20px 20px}`,
    home: st => { const m = scene({ s: 15.2, x: 424, y: 350, sel: st.part, lift: Z }); return `${m.html}${tabs('Головна')}<div class="hi" style="left:36px;top:96px"><b>92</b><span>Стан: відмінно</span></div>${cards(st, m.top, 28, 634)}${gp(16, 654, 790, 82, 'tk', todo(st))}${gp(822, 84, 282, 0, 'pr', info(st))}<div class="wr">${wc()}</div>`; },
    tweaks: st => { const m = scene({ s: 9.4, x: 934, y: 196, sel: st.part, dim: 1, lift: Z }); return `${m.html}${tabs('Оптимізація')}${gp(16, 84, 640, 652, 'pm', `<div class="hd"><h1>Оптимізації</h1><span>${done(st)} із 16 рекомендованих</span></div>${T.map((t, i) => row(st, i)).join('')}<div class="ft">${profs()}<button class="b">Застосувати</button></div>`)}${gp(790, 360, 314, 0, 'tw2', right(st))}<div class="wr">${wc()}</div>`; },
  };
}
