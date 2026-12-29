'use strict';

const canvas = document.querySelector('canvas');
let c = canvas.getContext('2d', {alpha:false});
const {PI, sin, cos} = Math;
const tau = 2*PI;
const mix = (a,b,t) => a+(b-a)*t;
function smooth(t) {
  t = Math.min(1,Math.max(0,t));
  return t*t*(3-2*t);
}

function stops(g, colors) {
  colors.forEach((color,i) => g.addColorStop(i/(colors.length-1),color));
  return g;
}
function linear(x,y,u,v,...colors) {
  return stops(c.createLinearGradient(x,y,u,v),colors);
}
function radial(x,y,r,...colors) {
  return stops(c.createRadialGradient(x,y,0,0,0,r),colors);
}
// Колір під напівпрозорими частинами, коли елемент готуємо до польоту.
let backing;
function fill(path, color, opacity=1, rule='nonzero') {
  if (backing && opacity<1) {
    c.fillStyle = backing;
    c.fill(path,rule);
  }
  const alpha = c.globalAlpha;
  c.globalAlpha *= opacity;
  c.fillStyle = color;
  c.fill(path,rule);
  c.globalAlpha = alpha;
}
function stroke(path, color, width, opacity=1) {
  const alpha = c.globalAlpha;
  c.globalAlpha *= opacity;
  c.strokeStyle = color;
  c.lineWidth = width;
  c.stroke(path);
  c.globalAlpha = alpha;
}
function circle(r,x=0,y=0) {
  const p = new Path2D();
  p.arc(x,y,r,0,tau);
  return p;
}
function rect(x,y,w,h,color,r=0) {
  c.fillStyle = color;
  if (r) {
    c.beginPath();
    c.roundRect(x,y,w,h,r);
    c.fill();
  } else c.fillRect(x,y,w,h);
}
function label(text,x,y,size,color,weight=600) {
  c.fillStyle = color;
  c.font = weight+' '+size+'px "Segoe UI", sans-serif';
  c.fillText(text,x,y);
}

const svg = () => document.createElementNS('http://www.w3.org/2000/svg','svg');
const attr = (node,key) => node.getAttribute(key);
const layer = (node,key) => node.querySelector('[data-layer="'+key+'"]');

// Дві пози повік дають контрольні точки для будь-якого моменту між ними.
function tweenPath(closed,open) {
  const number = /-?[\d.]+/g;
  const from = closed.match(number).map(Number);
  const to = open.match(number).map(Number);
  const parts = open.split(number);
  const end = new Path2D(open);
  return t => {
    if (t === 1) return end;
    let d = parts[0];
    for (let i=0; i<to.length; i++) d += mix(from[i],to[i],t)+parts[i+1];
    return new Path2D(d);
  };
}

// На темному фоні темне чорнило повік світлішає, інакше контур ока зникає.
function lift(color) {
  const v = [1,3,5].map(i=>parseInt(color.slice(i,i+2),16));
  const part = Math.max(0,.5-(.3*v[0]+.59*v[1]+.11*v[2])/255)*1.2;
  const to = [1,3,5].map(i=>parseInt(palette[6].slice(i,i+2),16));
  return '#'+v.map((x,i)=>Math.round(mix(x,to[i],part)).toString(16).padStart(2,'0')).join('');
}

function artwork(eye,dark) {
  const source = svg(), icon = svg();
  eye.draw(icon,{size:40});
  eye.draw(source,{open:0,dark});
  const moving = [...source.querySelectorAll('[data-layer=lid] path, [data-layer=edge] path, [data-layer=shadow] path')];
  const shut = moving.map(node => attr(node,'d'));
  eye.draw(source,{open:1,dark});
  const contours = new Map(moving.map((node,i) => [node,tweenPath(shut[i],attr(node,'d'))]));
  const paints = {};
  for (const def of source.querySelectorAll('defs > *')) {
    const g = def.localName === 'radialGradient'
      ? c.createRadialGradient(0,0,0,0,0,+attr(def,'r'))
      : c.createLinearGradient(...['x1','y1','x2','y2'].map(k=>+attr(def,k)));
    for (const stop of def.children) {
      const alpha = Math.round(255*attr(stop,'stop-opacity')).toString(16).padStart(2,'0');
      const color = attr(stop,'stop-color');
      g.addColorStop(parseFloat(attr(stop,'offset'))/100,(palette[6] && def.id.endsWith('ink') ? lift(color) : color)+alpha);
    }
    paints['url(#'+def.id+')'] = g;
  }
  const paint = key => paints[key] || key;
  const gradient = key => paint('url(#'+source.querySelector('[id$="'+key+'"]').id+')');

  // Зберігаємо статичні контури й матриці. Зоря та промені мають різну глибину.
  function read(node,matrix=new DOMMatrix()) {
    const transform = node.transform.baseVal.consolidate();
    if (transform) matrix = matrix.multiply(transform.matrix);
    if (node.localName === 'g') return [...node.children].flatMap(child => read(child,matrix));
    const width = +attr(node,'stroke-width');
    const color = paint(attr(node,width?'stroke':'fill'));
    const d = new Path2D(attr(node,'d'));
    const path = new Path2D();
    path.addPath(d,matrix);
    return [{path,width,color,opacity:+attr(node,'opacity'),matrix,rule:attr(node,'fill-rule') || 'nonzero', animate:contours.get(node)}];
  }
  const get = key => read(layer(source,key));
  const iris = layer(source,'iris');
  const rim = attr(layer(source,'edge').querySelector('path'),'d').match(/-?[\d.]+/g).map(Number);
  const edges = get('edge');
  const back = source.querySelector('defs + path');
  return {
    id:eye.id, corners:[rim.slice(0,2),rim.slice(-2)], icon:read(layer(icon,'icon')), edges,
    white:paint(attr(back,'fill')), bg:gradient('bg'), ink:gradient('ink'),
    rim:[...iris.children].slice(0,2).flatMap(node=>read(node)),
    rays:get('rays'), star:get('star'),
    glints:[...iris.children].slice(3,-1).flatMap(node=>read(node)),
    lid:get('lid'), shadow:get('shadow'), ribbons:get('ribbons'),
    front:[...source.children].slice(4).flatMap(node=>read(node))
  };
}

function draw(paths,t=1) {
  for (const p of paths) {
    let path = p.path;
    if (p.animate && t!==1) {
      path = p.animate(t);
      if (!p.matrix.isIdentity) {
        const transformed = new Path2D();
        transformed.addPath(path,p.matrix);
        path = transformed;
      }
    }
    if (p.width) stroke(path,p.color,p.width,p.opacity);
    else fill(path,p.color,p.opacity,p.rule);
  }
}

// Тло, дальній край, пігмент, світлий край, акцент, напис, світле чорнило для темного фону.
const colors = {
  tide:    ['#e9f6fc','#092447','#1079b7','#9eddfb','#ff956d','#102c4c'],
  flower:  ['#230d1b','#200617','#be1735','#ff9c91','#ff4c56','#fff0df'],
  dawn:    ['#fff2df','#432234','#dd5338','#ffcd88','#ffad6e','#442435'],
  eclipse: ['#17102f','#180c35','#7040af','#cea8ff','#ffda96','#f8edff'],
  wings:   ['#06282b','#03232e','#098876','#7ff3c0','#ffdb84','#e8fff0'],
  shutter: ['#efefed','#101115','#585a61','#e7e8ec','#fff','#14151a'],
  // Ті самі світлі очі на темному фоні
  'tide-night': ['#0c1b33','#040b18','#1580c4','#aee2fb','#ff956d','#eaf6ff','#aee2fb'],
  'dawn-night': ['#2a1722','#14090f','#dd5338','#ffcd88','#ffad6e','#fff0de','#8fc0f5'],
  dark:    ['#141519','#08090c','#60636a','#e0e2e7','#fff','#f5f5f5','#e0e2e7']
};

let art, palette, night = false, selection;
function eyeFace(open,turn,depth) {
  const [,deep,pigment,light] = palette;
  const [upper,lower] = art.edges.map(edge=>edge.animate(open));
  if (open>0) {
    const hole = new Path2D(upper);
    hole.addPath(lower);
    c.save();
    c.clip(hole,'evenodd');
    rect(-225,-130,450,260,art.white);
    c.save();
    c.translate(0,(1-open)*10);
    fill(circle(96,4,6),deep,.28);
    draw(art.rim);
    c.save();
    c.rotate(turn);
    draw(art.rays);
    c.restore();
    draw(art.glints);
    const size = .46+.54*smooth(open)+.045*sin(3*turn);
    c.scale(size,size);
    c.rotate(-turn*.19);
    draw(art.star);
    c.restore();
    draw(art.shadow,open);
    c.restore();
  }
  // Нижня грань вирізу видима навіть тоді, коли повіки зімкнуті.
  c.save();
  c.translate(0,depth*.7);
  stroke(lower,deep,depth+3,.88);
  c.restore();
  draw(art.lid,open);
  const bevel = linear(-185,0,178,36,pigment,light,'#fff',light,pigment);
  stroke(upper,bevel,2.3);
  stroke(lower,art.ink,3);
  draw(art.front);
}

// Рух, поки програма вантажиться. Періоди не кратні один одному, тож картина не повторюється.
function sway(t,seed) {
  return .5*sin(t*.00071+seed)+.32*sin(t*.00113+seed*2.7)+.18*sin(t*.00197+seed*4.1);
}
// Кліпання з нерівними паузами 3–6 с. Повертає, наскільки повіки розплющені.
function blink(t) {
  let at = 3300;
  for (let n=1; at<=t; n++) {
    const p = t-at;
    if (p<130) return 1-smooth(p/130);
    if (p<400) return smooth((p-150)/250);
    at += 3000+3000*Math.abs(sin(n*12.9898)*43758.5453%1);
  }
  return 1;
}

// Далекі стрічки за оком.
function farRibbons(t) {
  const [,,ink] = palette, idle = smooth((t-900)/1600), near = smooth(t/1420);
  const pan = 1-smooth(t/1500)+.5*idle*sway(t,1);
  c.save();
  c.translate(-pan*48,-9*pan+9*idle*sway(t,5));
  c.scale(2.2-.06*near,1.17+.11*near+.05*idle*sway(t,2));
  c.transform(1,.045*pan,0,1,0,0);
  // Зріз паперу, пофарбований зісподу.
  c.save();
  c.translate(-pan*6,7);
  fill(art.ribbons.find(p=>!p.width).path,ink,.62);
  c.restore();
  draw(art.ribbons);
  c.restore();
}
// Ближня стрічка: 0 — ліва, 1 — права. Хвиля біжить від краю вікна до ока.
function nearRibbon(t,i) {
  const [,deep,ink,light,accent] = palette, idle = smooth((t-900)/1600), near = smooth(t/1420);
  const pan = 1-smooth(t/1500)+.5*idle*sway(t,1);
  const wave = [0,1,2].map(k=>Math.round(10*idle*[34,30,9][k]*sin(t*.00105-k*1.15+i*2.4))/10);
  const top = `M-698 122C-458 ${-232+wave[0]} -367 ${105+wave[1]} -155 ${28+wave[2]}`;
  const ribbon = new Path2D(`${top}C-354 ${159+wave[1]} -470 ${-138+wave[0]} -698 218Z`);
  const shine = 95*idle*sway(t,3+i);
  c.save();
  c.translate(70*pan,12*pan);
  c.scale(1+.07*near,1+.1*near);
  if (i) c.rotate(PI);
  c.translate(0,27*(1-near));
  c.save();
  c.translate(pan*20,18);
  fill(ribbon,deep,.19);
  c.translate(-pan*13,-10);
  fill(ribbon,deep);
  c.restore();
  fill(ribbon,linear(-570+shine,0,-165+shine,0,ink,light,'#fff',light,ink));
  stroke(new Path2D(top.replace('122','117')),accent,2.4);
  c.restore();
}
const eyeSize = t => .68+.23*smooth(t/1420)+.02*sin(t*.0017);
const eyeTurn = t => .85*smooth(t/1420)+.00055*t;

function paper(t,open) {
  const [,,,light,accent] = palette;
  farRibbons(t);
  c.save();
  c.scale(eyeSize(t),eyeSize(t));
  eyeFace(open,eyeTurn(t),7);
  c.restore();
  nearRibbon(t,0);
  nearRibbon(t,1);
  const idle = smooth((t-900)/1600);

  // Іскри спалахують кожна у своєму ритмі.
  c.save();
  for (let i=0;i<9;i++) {
    const glow = Math.max(0,sin(t*(.0008+.00013*i)+i*2.1))**6*idle;
    if (glow<.02) continue;
    const a = i*2.4+.6, d = 9*glow;
    const u = 430*cos(a)*(.75+.25*sin(i*5)), v = 205*sin(a);
    fill(new Path2D(`M${u} ${v-d*1.6}L${u+d} ${v}L${u} ${v+d*1.6}L${u-d} ${v}Z`),i%3?light:accent,glow*c.globalAlpha);
  }
  c.restore();
}

// «Від екрана до ПК»: два рендери сцени й живе око на екрані помпи.
const iso = (x,y,z) => [(x-y)*.70710678,(x+y)*.40824829-z*.81649658];
const [pumpAt,sceneAt] = [iso(7.625,5.5,2.7),iso(9.8,7.2,2.3)];
const screen = (()=>{
  const tilt = Math.hypot(2.3,2.65), up = [-2.65/tilt,0,2.3/tilt], out = [2.3/tilt,0,2.65/tilt];
  const corner = (a,b) => iso(...[7.625,5.5,2.7].map((m,i)=>m+out[i]*.154+[0,-1,0][i]*a*2.375+up[i]*b*1.388));
  return [corner(-1,1),corner(1,1),corner(-1,-1)];
})();
const shots = {};
// Знімки лише поточної теми. Лежать розпаковані, щоб повтор не смикався.
function load() {
  for (const n of ['near',...Array.from({length:8},(_,i)=>'spin-'+i)]) {
    const name = n+(night?'-night':'');
    if (name in shots) continue;
    shots[name] = undefined;
    const im = new Image();
    im.onload = async ()=>{ shots[name] = await createImageBitmap(im); };
    im.src = name+'.webp';
  }
}
function shot(name,units,center,k,at) {
  const im = shots[name+(night?'-night':'')];
  if (!im) return;
  const w = units*k, h = w*im.height/im.width;
  c.drawImage(im,560+(center[0]-at[0])*k-w/2,375.5+(center[1]-at[1])*k-h/2,w,h);
}
function zoom(t,ready) {
  const idle = smooth((t-900)/1600);
  const away = smoother((t-ready-250)/1350);
  // Камера ледь дихає, поки чекає.
  const k0 = 1120/(5.4+.32*idle*(1-away)*sway(t,2)), k1 = 1120/36;
  const k = k0*(k1/k0)**away;
  const pass = away ? (1-(k1/k0)**away)/(1-k1/k0) : 0;
  const drift = [.16*idle*(1-away)*sway(t,4),.1*idle*(1-away)*sway(t,7)];
  const at = [0,1].map(i=>pumpAt[i]+drift[i]+(sceneAt[i]-pumpAt[i])*pass);
  const far = smoother((1120/k-9.5)/3);
  rect(0,0,1120,751,night?'#0a1022':'#dde6f3');
  c.imageSmoothingQuality = 'high';
  if (far<1) shot('near',13,pumpAt,k,at);
  if (far) {
    c.globalAlpha = far;
    // Вентилятори: вісім кадрів по 5° — це крок між сусідніми лопатями.
    shot('spin-'+(Math.floor(t*.045)%8),36,sceneAt,k,at);
    c.globalAlpha = 1;
  }

  const [p,q,b] = screen.map(v=>[560+(v[0]-at[0])*k,375.5+(v[1]-at[1])*k]);
  c.save();
  c.transform((q[0]-p[0])/600,(q[1]-p[1])/600,(b[0]-p[0])/350,(b[1]-p[1])/350,(q[0]+b[0])/2,(q[1]+b[1])/2);
  const glass = new Path2D('M-300 -175H300V175H-300Z');
  c.clip(glass);
  fill(glass,art.bg);
  c.save();
  c.translate(12*idle*sway(t,1),7*idle*sway(t,6));
  c.scale(1.05,1.05);
  draw(art.ribbons);
  c.restore();
  eyeFace(smooth((t-150)/950)*blink(t),.85*smooth(t/1420)+.00055*t,0);
  // Відблиск зрідка пробігає склом.
  const run = -520+((t*.16+260)%1500);
  fill(new Path2D(`M${run} -175h70l-120 350h-70Z M${run+95} -175h22l-120 350h-22Z`),'#fff',.2*idle);
  c.restore();

  const sign = 1-smooth((t-ready-150)/350);
  if (sign>0) {
    c.save();
    c.globalAlpha = sign;
    label('Opti',44,690,26,'#fff');
    bar(44,707,140,'#ffffff',t,ready);
    c.restore();
  }
}
const smoother = t => { t = Math.min(1,Math.max(0,t)); return t*t*t*(t*(t*6-15)+10); };
// Смуга сповільнюється, але не доходить до кінця, доки програма не завантажилась.
function bar(x,y,w,color,t,ready) {
  const wait = t => .94*(1-Math.exp(-t/1900));
  const part = t<ready ? wait(t) : mix(wait(ready),1,smooth((t-ready)/250));
  rect(x,y,w,3,color+'38',1.5);
  rect(x,y,w*part,3,color,1.5);
}

function mock() {
  const [ink,muted,page,panel,line,pick,link,good,track] = night
    ? ['#e9eef7','#9aa8bd','#111827','#1a2437','#253149','#223657','#9cc7ff','#5fd6b4','#2a3750']
    : ['#203049','#556579','#f4f6f9','white','#e1e7ee','#e7f1ff','#1259a3','#087b67','#edf1f7'];
  rect(0,0,1120,751,page);
  rect(0,0,218,751,panel);
  rect(217,0,1,751,line);
  rect(14,93,190,42,pick,8);
  ['Головна','Стан ПК','Твіки','Очищення','Автозапуск','Програми','Звук','Ігровий режим','Налаштування']
    .forEach((item,i)=>label(item,30,120+i*48,15,i?muted:link,i?400:600));
  label('Головна',254,65,28,ink);
  label('—      □      ×',995,30,16,muted,400);
  rect(254,100,830,168,panel,14);
  label('Стан ПК',282,141,18,ink);
  label('Усе гаразд',282,204,32,good);
  label('Навантаження',254,329,21,ink);
  rect(254,354,830,341,panel,14);
  ['Процесор','Пам’ять','Диск','Відеокарта'].forEach((name,i)=>{
    const pct = [12,46,3,9][i], y = 397+i*78;
    label(name,282,y,15,ink);
    label(pct+'%',1012,y,15,muted);
    rect(282,y+16,765,5,track,2);
    rect(282,y+16,pct*7.65,5,'#4381c6',2);
  });
}

// ── Перехід: елементи ока й стрічки самі перетікають у знак меню ──
const EYE = {x:560, y:313}, SIGN = {x:42, y:42}, TINY = 42/560;
const clamp = t => Math.min(1,Math.max(0,t));
const shrink = u => mix(1,TINY,smooth(u));

// Елементи в координатах ока. Кожен — окремий малюнок, нічого не ріжемо.
const elements = {
  far:   {x0:-700,x1:700,h:240,draw:t=>farRibbons(t)},
  left:  {x0:-790,x1:-120,h:270,draw:t=>nearRibbon(t,0)},
  right: {x0:120,x1:790,h:270,draw:t=>nearRibbon(t,1)},
  white: {x0:-230,x1:230,h:150,eye:true,draw(){
    const hole = new Path2D(art.edges[0].animate(1));
    hole.addPath(art.edges[1].animate(1));
    c.clip(hole,'evenodd');
    rect(-225,-130,450,260,art.white);
    draw(art.shadow);
  }},
  lower: {x0:-320,x1:320,h:190,eye:true,draw:()=>lid(1)},
  upper: {x0:-320,x1:320,h:190,eye:true,draw:()=>lid(0)},
  iris:  {x0:-115,x1:115,h:115,eye:true,draw(t){
    draw(art.rim);
    c.save();
    c.rotate(eyeTurn(t));
    draw(art.rays);
    c.restore();
    draw(art.glints);
  }},
  star:  {x0:-90,x1:90,h:90,eye:true,draw(t){
    const size = 1+.045*sin(3*eyeTurn(t));
    c.scale(size,size);
    c.rotate(-eyeTurn(t)*.19);
    draw(art.star);
  }}
};
function lid(side) {
  const [,deep,pigment,light] = palette, [[ax,ay],[bx,by]] = art.corners;
  const slope = (by-ay)/(bx-ax), at = x => ay+(x-ax)*slope, end = side?400:-400;
  c.save();
  c.clip(new Path2D(`M-400 ${at(-400)}L400 ${at(400)}V${end}H-400Z`));
  const lower = art.edges[1].animate(1);
  if (side) {
    c.save();
    c.translate(0,5);
    stroke(lower,deep,10,.88);
    c.restore();
  }
  draw(art.lid);
  if (side) stroke(lower,art.ink,3);
  else stroke(art.edges[0].animate(1),linear(-185,0,178,36,pigment,light,'#fff',light,pigment),2.3);
  draw(art.front);
  c.restore();
}
// Малюнки готуємо раз, на початку переходу, далі лише рухаємо.
let packed;
function pack(t) {
  if (packed && packed.t===t && packed.art===art) return packed;
  packed = {t,art};
  const main = c, sharp = 1.5;
  for (const [name,e] of Object.entries(elements)) {
    const image = document.createElement('canvas');
    image.width = (e.x1-e.x0)*sharp;
    image.height = e.h*2*sharp;
    c = image.getContext('2d');
    c.setTransform(sharp,0,0,sharp,-e.x0*sharp,e.h*sharp);
    if (e.eye) c.scale(eyeSize(t),eyeSize(t));
    // Смужки перекриваються, тож напівпрозорий елемент пішов би смугами.
    backing = e.eye ? undefined : palette[0];
    e.draw(t);
    packed[name] = image;
  }
  backing = undefined;
  c = main;
  return packed;
}

// Головна течія: вниз-ліворуч, тоді вгору до знака.
function river(u) {
  const v = 1-u, at = (a,b,d,e) => v*v*v*a+3*v*v*u*b+3*v*u*u*d+u*u*u*e;
  return {x:at(EYE.x,350,190,SIGN.x),y:at(EYE.y,505,40,SIGN.y)};
}
// Рукав, що переплітається з течією: side — з якого боку, turns — скільки разів перетне.
const braid = (side,turns=1) => track(u => {
  const p = river(u), q = river(Math.min(1,u+.01)), o = river(Math.max(0,u-.01));
  const dx = q.x-o.x, dy = q.y-o.y, len = Math.hypot(dx,dy)||1;
  const off = side*sin(PI*u)*cos(PI*turns*u);
  return {x:p.x-dy/len*off,y:p.y+dx/len*off};
});
// Кружляння навколо райдужки, що летить. Починається плавно, з ходу течії.
const orbit = (radius,from,turns) => track(u => {
  const p = river(u), a = from+tau*turns*u, d = radius*sin(PI*u)**2*(1-.35*u);
  return {x:p.x+d*cos(a),y:p.y+d*.75*sin(a)};
});
// Шлях із нахилом у кожній точці. Нахил рахуємо від початку, щоб він не стрибав на повному оберті.
function track(at) {
  const count = 160, lean = [];
  for (let i=0;i<=count;i++) {
    const o = at(Math.max(0,(i-1)/count)), q = at(Math.min(1,(i+1)/count));
    let a = Math.atan2(o.y-q.y,o.x-q.x);
    if (i) a += tau*Math.round((lean[i-1]-a)/tau);
    lean.push(a);
  }
  return u => {
    const v = u*count, i = Math.min(count-1,Math.floor(v));
    return {...at(u),angle:mix(lean[i],lean[i+1],v-i)};
  };
}
const straight = track(river);
// Елемент тече: ближчий до знака край рушає першим, решта тягнеться за ним.
function stream(name,t,{start,stretch,dur,path,neck=.4,fade}) {
  const {x0,x1,h} = elements[name], image = packed[name], count = Math.round((x1-x0)/4), w = (x1-x0)/count;
  const edges = [];
  for (let i=0;i<=count;i++) {
    const u = smoother((t-start-stretch*i/count)/dur), x = x0+i*w, size = shrink(u);
    const p = path(u), lean = sin(PI*u)**.6, angle = p.angle*lean;
    // У русі краї тоншають, як у краплі: обрізаних хвостів не видно.
    const taper = smooth(Math.min(i,count-i)/count/.4), tall = size*(1-neck*lean)*mix(1,taper,Math.min(1,lean*1.3));
    edges.push({x:p.x+x*size*cos(angle),y:p.y+x*size*sin(angle),nx:-sin(angle)*tall,ny:cos(angle)*tall,u});
  }
  const step = image.width/count, alpha = c.globalAlpha;
  for (let i=0;i<count;i++) {
    const a = edges[i], b = edges[i+1];
    if (a.u===1) continue;
    const dx = (b.x-a.x)/w, dy = (b.y-a.y)/w, part = Math.min(6,1+1.6/Math.max(.1,Math.hypot(dx,dy)*w),count-i);
    c.save();
    c.globalAlpha = alpha*(1-smooth((a.u-.88)/.12))*(fade?fade(a.u):1);
    c.transform(dx,dy,(a.nx+b.nx)/2,(a.ny+b.ny)/2,a.x,a.y);
    c.drawImage(image,i*step,0,part*step,image.height,0,-h,w*part,h*2);
    c.restore();
  }
}
// Райдужка й зоря летять цілими, за ними лишається слід.
function fly(name,t,{start,dur,path,roll=0,ghosts=0,grow=0}) {
  const {x0,x1,h} = elements[name];
  for (let g=ghosts;g>=0;g--) {
    const u = smoother((t-start-g*.022)/dur);
    if (u===1 || g && u===0) continue;
    const p = path(u), size = shrink(u)*(1+grow*sin(PI*u));
    c.save();
    c.globalAlpha *= (g?.2*(1-g/(ghosts+1)):1)*(1-smooth((u-.9)/.1));
    c.translate(p.x,p.y);
    c.rotate(roll*u);
    c.scale(size,size);
    c.drawImage(packed[name],x0,-h,x1-x0,h*2);
    c.restore();
  }
}
function sparks(t,{start,dur,path},count) {
  const [,,,light,accent] = palette;
  for (let k=1;k<=count;k++) {
    const u = smoother((t-start-k*.018)/dur);
    if (u<=.01 || u>=.99) continue;
    const p = path(u), a = k*2.4, d = (3+5*noise(k))*(1-k/(count+4)), off = 16*noise(k+9)*(1-u);
    const x = p.x+off*cos(a), y = p.y+off*sin(a);
    fill(new Path2D(`M${x} ${y-d*1.5}L${x+d} ${y}L${x} ${y+d*1.5}L${x-d} ${y}Z`),k%3?light:accent,.9*(1-k/(count+1)));
  }
}
const noise = n => Math.abs(sin(n*12.9898+4.1)*43758.5453%1);
// Поки повіки не відійшли, вони закривають райдужку; далі отвір ширшає.
function iris(t,open,motion) {
  c.save();
  if (t<open) {
    const s = eyeSize(packed.t)*(1+3*smooth(t/open)), hole = new Path2D();
    const edges = new Path2D(art.edges[0].animate(1));
    edges.addPath(art.edges[1].animate(1));
    hole.addPath(edges,new DOMMatrix([s,0,0,s,EYE.x,EYE.y]));
    c.clip(hole,'evenodd');
  }
  fly('iris',t,motion);
  c.restore();
}

// Рукави течії; рахуємо їх раз, а не щокадру.
const ways = [
  braid(-46), // 0
  braid(80), // 1
  braid(-95,2), // 2
  braid(62,2), // 3
  braid(-62,2), // 4
  braid(70), // 5
  braid(-120,0), // 6
  braid(60), // 7
  braid(-110,0), // 8
  braid(100,0), // 9
  braid(24,0), // 10
  braid(-150,0), // 11
  braid(150,0), // 12
  orbit(170,0,1), // 13
  orbit(120,1.6,-1.25), // 14
  orbit(210,0,1.1), // 15
  orbit(120,4.7,-1.25), // 16
  orbit(200,PI,1.1), // 17
];
// Кожен перехід малює елементи й каже, коли прилітають повіки, райдужка та зоря.
const flows = {
  // Стрічки й повіки сплітаються в один струмінь, райдужка котиться ним, зоря — остання.
  'Течія'(t) {
    const star = {start:.3,dur:.56,path:ways[0],roll:-5,grow:.5};
    stream('far',t,{start:0,stretch:.34,dur:.5,path:ways[1],neck:.55,fade:u=>1-.5*u});
    stream('right',t,{start:.08,stretch:.24,dur:.5,path:ways[2]});
    stream('white',t,{start:.1,stretch:.14,dur:.5,path:straight,fade:u=>1-smooth(u/.6)});
    stream('lower',t,{start:.08,stretch:.24,dur:.48,path:ways[3],neck:.25});
    iris(t,.3,{start:.2,dur:.54,path:straight,roll:-9,ghosts:4});
    stream('upper',t,{start:.12,stretch:.24,dur:.48,path:ways[4],neck:.25});
    stream('left',t,{start:0,stretch:.2,dur:.44,path:ways[5]});
    sparks(t,star,16);
    fly('star',t,star);
    return [.52,.63,.76];
  },
  // Елементи знімаються по одному, кожен летить своєю дугою й стає на місце.
  'Збирання'(t) {
    const star = {start:.42,dur:.46,path:ways[6],roll:-6,grow:.7};
    stream('far',t,{start:0,stretch:.3,dur:.42,path:ways[7],neck:.6,fade:u=>1-smooth(u/.7)});
    c.save();
    c.globalAlpha = 1-smooth(t/.2);
    c.drawImage(packed.white,EYE.x-230,EYE.y-150,460,300);
    c.restore();
    stream('right',t,{start:.02,stretch:.2,dur:.44,path:ways[8]});
    stream('left',t,{start:0,stretch:.16,dur:.4,path:ways[9]});
    iris(t,.26,{start:.26,dur:.48,path:ways[10],roll:-9,ghosts:3});
    fly('lower',t,{start:.08,dur:.5,path:ways[11],ghosts:2});
    fly('upper',t,{start:.16,dur:.5,path:ways[12],ghosts:2});
    sparks(t,star,10);
    fly('star',t,star);
    return [.55,.68,.8];
  },
  // Райдужка летить першою, повіки й стрічки кружляють навколо неї, як супутники.
  'Орбіта'(t) {
    const core = {start:.1,dur:.72,path:straight,roll:-11,ghosts:5};
    stream('far',t,{start:0,stretch:.3,dur:.55,path:ways[13],neck:.6,fade:u=>1-.4*u});
    stream('white',t,{start:.08,stretch:.1,dur:.5,path:straight,fade:u=>1-smooth(u/.45)});
    stream('lower',t,{start:.04,stretch:.26,dur:.6,path:ways[14],neck:.35});
    stream('right',t,{start:.06,stretch:.26,dur:.56,path:ways[15]});
    iris(t,.24,core);
    fly('star',t,{...core,roll:5,grow:.25,ghosts:0});
    stream('upper',t,{start:.04,stretch:.26,dur:.6,path:ways[16],neck:.35});
    stream('left',t,{start:0,stretch:.22,dur:.5,path:ways[17]});
    sparks(t,core,14);
    return [.6,.7,.74];
  }
};
const FLOW = 1300;

function waves(t,ready) {
  const start = ready+250;
  const open = smooth((t-150)/950)*(t<ready?blink(t):1);
  const exit = smooth((t-start)/500);
  const [bg,,,light,accent,text] = palette;
  if (exit>.25) mock();
  c.save();
  c.globalAlpha = 1-smooth((exit-.25)/.56);
  rect(0,0,1120,751,bg);
  c.globalAlpha = 1-smooth(exit/.26);
  c.textAlign = 'center';
  label('Opti',560,620,55,text,700);
  bar(465,658,190,text,t,ready);
  c.restore();
  if (t<=start) {
    c.save();
    c.translate(EYE.x,EYE.y);
    paper(t,open);
    c.restore();
    return;
  }

  const go = clamp((t-start)/FLOW);
  let lids = .1, core = .1, star = .1;
  if (!calm.matches) {
    pack(start);
    [lids,core,star] = flows[flow](go);
  }
  // Знак складається так само: повіки, райдужка, зоря. Зоря запалює його.
  const flash = calm.matches ? 1 : clamp((t-start-star*FLOW)/420);
  c.save();
  c.translate(SIGN.x,SIGN.y);
  if (flash>0 && flash<1) {
    const p = circle(14+62*smoother(flash));
    stroke(p,accent,3*(1-flash),.8*(1-flash));
    fill(circle(30),radial(0,0,30,'#ffffff',light+'00'),1-flash);
    for (let k=0;k<8;k++) {
      const a = tau*k/8+.3, d = 20+46*smooth(flash), z = 4.5*(1-flash), x = d*cos(a), y = d*sin(a);
      fill(new Path2D(`M${x} ${y-z*1.5}L${x+z} ${y}L${x} ${y+z*1.5}L${x-z} ${y}Z`),k%2?light:accent);
    }
  }
  const size = (1+.22*sin(PI*flash)*(1-flash))*TINY*14;
  c.scale(size,size);
  art.icon.forEach((part,i,all)=>{
    const land = i===0 ? lids : i<all.length-1 ? core : star;
    const seen = smooth((go-land+.06)/.08);
    if (!seen) return;
    c.save();
    c.globalAlpha = seen;
    draw([part]);
    c.restore();
  });
  c.restore();
  // Напис виходить із-за знака, коли той загорівся.
  const name = smooth((t-start-star*FLOW-60)/260);
  if (name) {
    c.save();
    c.globalAlpha = name;
    label('Opti',mix(63,75,name),51,25,night?'#e9eef7':'#203049');
    c.restore();
  }
}

const eyes = document.querySelector('#eyes');
const slow = document.querySelector('#slow');
const theme = document.querySelector('#night');
const done = document.querySelector('#done');
const calm = matchMedia('(prefers-reduced-motion: reduce)');
const flowList = document.querySelector('#flows');
const [zoomTab,paperTab] = document.querySelectorAll('nav button');
let request, elapsed, last, ready, zooming, flow = 'Течія';

function frame(t,ready=Infinity) {
  // Вимкнені анімації: розплющене око стоїть, рухається лише смуга, знак просто проступає.
  if (calm.matches && t<ready) return still(t,ready);
  if (calm.matches && zooming) return zoom(1500,-3000);
  (zooming?zoom:waves)(t,ready);
}
function still(t,ready) {
  (zooming?zoom:waves)(1500,Infinity);
  if (zooming) {
    rect(44,707,140,3,'#0b1020');
    bar(44,707,140,'#ffffff',t,ready);
  } else {
    rect(465,658,190,3,palette[0]);
    bar(465,658,190,palette[5],t,ready);
  }
}
function animate(now) {
  elapsed += Math.min(100,Math.max(0,now-last))*(slow.checked ? .25 : 1);
  last = now;
  frame(elapsed,ready);
  // ПК живе й далі, а в «Паперових хвилях» після фіналу лишається звичайне вікно.
  if (zooming || elapsed<ready+2300) request = requestAnimationFrame(animate);
}
function replay() {
  cancelAnimationFrame(request);
  elapsed = 0;
  ready = Infinity;
  done.disabled = false;
  last = performance.now();
  request = requestAnimationFrame(animate);
}
function show(zoom,index=selection) {
  zooming = zoom;
  document.querySelector('#exit').hidden = zoom;
  night = theme.checked;
  if (zoom) load();
  selection = index;
  document.documentElement.classList.toggle('night',night);
  zoomTab.setAttribute('aria-pressed',zoom);
  paperTab.setAttribute('aria-pressed',!zoom);
  const eye = EYES[index];
  const dark = night && eye.id==='shutter';
  // На екрані помпи в ока власний фон, тож кольори там звичайні.
  palette = dark ? colors.dark : night && !zoom && colors[eye.id+'-night'] || colors[eye.id];
  art = artwork(eye,dark);
  [...eyes.children].forEach((button,i)=>button.setAttribute('aria-pressed',i===index));
}
// Вибраний перехід одразу показуємо з кінця завантаження.
for (const name of Object.keys(flows)) {
  const button = document.createElement('button');
  button.textContent = name;
  button.setAttribute('aria-pressed',name===flow);
  button.onclick = ()=>{
    flow = name;
    [...flowList.children].forEach(b=>b.setAttribute('aria-pressed',b===button));
    replay();
    elapsed = 1500;
    ready = 1900;
    done.disabled = true;
  };
  flowList.append(button);
}
EYES.forEach((eye,i)=>{
  const button = document.createElement('button');
  button.title = eye.name;
  button.setAttribute('aria-label',eye.name);
  const icon = svg();
  eye.draw(icon,{size:32});
  button.append(icon);
  button.onclick = ()=>{ show(zooming,i); if (ready<Infinity) replay(); };
  eyes.append(button);
});
zoomTab.onclick = ()=>{ show(true); replay(); };
paperTab.onclick = ()=>{ show(false); replay(); };
theme.onchange = ()=>{ show(zooming); if (ready<Infinity) replay(); };
document.querySelector('#replay').onclick = replay;
done.onclick = ()=>{ ready = Math.max(1500,elapsed); done.disabled = true; };
show(true,EYES.findIndex(eye=>eye.id==='tide'));
replay();
