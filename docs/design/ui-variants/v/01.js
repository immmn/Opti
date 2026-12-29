// Бенто: різні за розміром кольорові плитки, кожна відповідає на одне питання.
{
  const shell = (a, body) => `<div class="w"><header class="row"><span class="lg">${eye(34)}</span><nav class="row">${nav(a, (i, n, on) => ic(i, 19) + (on ? `<b>${n}</b>` : ''))}</nav><span class="sp"></span>${wc()}</header>${body}</div>`;
  V['01'] = {
    css: `.w{background:#efeef4;color:#17132a;font-family:Onest,sans-serif;padding:16px}
header{height:52px;margin-bottom:14px;gap:16px;padding-right:12px}.lg{width:52px;height:52px;border-radius:18px;background:#17132a;color:#fff;display:grid;place-items:center}
nav{gap:4px;background:#fff;border-radius:18px;padding:6px;height:52px}.n{height:40px;min-width:44px;border-radius:13px;display:flex;align-items:center;justify-content:center;gap:9px;color:#5d5873}.n.on{background:#17132a;color:#fff;padding:0 16px}.n b{font-weight:600;font-size:14px}
.g{display:grid;grid-template-columns:repeat(12,1fr);grid-template-rows:repeat(6,1fr);gap:14px;height:654px}
.c{border-radius:28px;padding:22px 24px;background:#fff;display:flex;flex-direction:column;position:relative;overflow:hidden}
.t{font-size:15px;font-weight:600}.big{font-size:62px;font-weight:700;letter-spacing:-.05em;line-height:1}.s{font-size:14px;color:#5d5873}
.sc{grid-area:1/1/5/5;background:#17132a;color:#fff}.sc .big{font-size:150px;letter-spacing:-.07em;margin:auto 0 0 -8px}.sc .s{color:#c3bdd8;font-size:15px}
.cp{grid-area:1/5/4/10;background:#c8b8ff}.cp svg{position:absolute;left:0;bottom:0}.cp .s{color:#3d3163}
.rm{grid-area:1/10/4/13;background:#ffd84a}.rm .s{color:#5b4700}.bars{display:grid;grid-template-columns:repeat(5,1fr);gap:6px;margin-top:auto}.bars i{height:26px;border-radius:8px;background:#e9bd1c}.bars .f{background:#17132a}
.ad{grid-area:4/5/7/10}.ad .r{flex:1;display:flex;align-items:center;gap:12px;background:#efeef4;border-radius:18px;padding:12px 12px 12px 18px;margin-top:12px;font-size:18px;line-height:1.25;font-weight:600}.ad .r span{flex:1}.bt{background:#17132a;color:#fff;border-radius:12px;padding:10px 16px;font-size:14px;font-weight:600}
.dk{grid-area:4/10/7/13;background:#8fe0c0}.dk .d{margin-top:auto}.dk .s{color:#124534;display:flex;justify-content:space-between}.dk b{font-size:30px;letter-spacing:-.03em}.pb{height:12px;border-radius:6px;background:#66c4a0;margin-top:6px}.pb i{display:block;height:100%;border-radius:6px;background:#17132a}
.sy{grid-area:5/1/7/5}.sy .r{display:flex;justify-content:space-between;gap:12px;font-size:14px;margin-top:9px;color:#5d5873}.sy .r b{color:#17132a;font-weight:600}
.ls{grid-area:1/1/7/9;padding:22px 14px 0 24px}.ls .hd{display:flex;align-items:center;justify-content:space-between;padding-right:10px;margin-bottom:10px;font-size:24px;font-weight:700;letter-spacing:-.02em}
.tg{display:grid;grid-template-columns:1fr 1fr;gap:10px;padding-right:10px}.tw{background:#efeef4;border-radius:20px;padding:15px 16px;height:132px;display:flex;flex-direction:column;gap:5px}.tw.o{background:#e2d9ff}.tw .h{display:flex;gap:10px;justify-content:space-between}.tw b{font-size:15px;line-height:1.25;font-weight:600}.tw p{font-size:13px;color:#4f4a66;line-height:1.35}
.sw{width:46px;height:28px;border-radius:14px;background:#bab6c9;flex:none;padding:3px;transition:.2s}.sw i{display:block;width:22px;height:22px;border-radius:11px;background:#fff;transition:.2s}.sw[aria-checked=true]{background:#17132a}.sw[aria-checked=true] i{transform:translateX(18px)}
.ap{grid-area:1/9/4/13;background:#17132a;color:#fff}.ap .big{font-size:104px;margin-top:auto}.ap .s{color:#c3bdd8;margin:6px 0 14px}.ap .bt{background:#ffd84a;color:#17132a;font-size:16px;padding:14px;text-align:center;border-radius:16px}
.pr{grid-area:4/9/7/13;background:none;padding:0;display:grid;grid-template-columns:1fr 1fr;gap:14px;border-radius:0}.pr button{border-radius:24px;padding:18px;display:flex;flex-direction:column;justify-content:space-between}.pr b{font-size:18px}.pr span{font-size:13px;line-height:1.35}`,
    home: () => shell('Головна', `<div class="g">
<section class="c sc"><h2 class="t">Стан комп'ютера</h2><div class="big">${D.score}</div><p class="s">Відмінно. Ще 8 балів дадуть дві дрібниці.</p></section>
<section class="c cp"><h2 class="t">Процесор</h2><div class="big">${D.cpu}%</div><p class="s">пік за хвилину — 71%</p><svg width="100%" height="130" viewBox="0 0 440 130" preserveAspectRatio="none"><path d="${curve(440, 120)}L440 130L0 130Z" fill="#9c83f5"/></svg></section>
<section class="c rm"><h2 class="t">Пам'ять</h2><div class="big">${D.ram}%</div><p class="s">${D.ramText}</p><div class="bars">${rng(15, i => `<i class="${i > 9 && i < 15 ? 'f' : ''}"></i>`)}</div></section>
<section class="c ad"><h2 class="t">Що покращити</h2>${D.advice.map(([a, b]) => `<div class="r"><span>${a}</span><button class="bt">${b}</button></div>`).join('')}</section>
<section class="c dk"><h2 class="t">Диски</h2>${D.disks.map(d => `<div class="d"><b>${d[1]}</b><div class="s"><span>вільно на ${d[0]}</span><span>з ${d[2]}</span></div><div class="pb"><i style="width:${d[3]}%"></i></div></div>`).join('')}</section>
<section class="c sy"><h2 class="t">Система</h2>${D.sys.map(([a, b]) => `<div class="r"><span>${a}</span><b>${b}</b></div>`).join('')}</section></div>`),
    tweaks: () => shell('Оптимізація', `<div class="g"><section class="c ls"><div class="hd">Оптимізації Windows</div><div class="tg">${T.map(t => `<div class="tw${t[3] ? ' o' : ''}"><div class="h"><b>${t[0]}</b>${sw(t[3], t[0])}</div><p>${t[1]}</p></div>`).join('')}</div></section>
<section class="c ap"><h2 class="t">Застосовано</h2><div class="big">14</div><p class="s">із 16 рекомендованих</p><button class="bt">Застосувати</button></section>
<section class="c pr">${D.profiles.map(([a, b], i) => `<button style="background:${['#c8b8ff', '#ffd84a', '#8fe0c0', '#ffb3a1'][i]}"><b>${a}</b><span>${b}</span></button>`).join('')}</section></div>`),
  };
}
