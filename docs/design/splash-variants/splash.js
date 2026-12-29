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
function fill(path, color, opacity=1, rule='nonzero') {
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
  const edges = get('edge');
  const back = source.querySelector('defs + path');
  return {
    id:eye.id, icon:read(layer(icon,'icon')), edges,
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

// Краї аркушів проходять повз камеру швидше за райдужку.
function paper(t,open,exit) {
  const [,deep,ink,light,accent] = palette;
  const idle = smooth((t-900)/1600);
  const pan = 1-smooth(t/1500)+.5*idle*sway(t,1);
  const near = smooth(t/1420);
  const fade = 1-smooth(exit*2.4);
  const s = .68+.23*near+.02*sin(t*.0017);
  c.save();
  c.globalAlpha *= fade;
  c.translate(-pan*48,-9*pan+9*idle*sway(t,5));
  c.scale(2.2-.06*near,1.17+.11*near+.05*idle*sway(t,2));
  c.transform(1,.045*pan,0,1,0,0);
  // Зріз паперу, пофарбований зісподу.
  const sheet = art.ribbons.find(p=>!p.width);
  c.save();
  c.translate(-pan*6,7);
  fill(sheet.path,ink,.62);
  c.restore();
  draw(art.ribbons);
  c.restore();

  const turn = .85*near+.00055*t;
  if (!exit) {
    c.save();
    c.scale(s,s);
    eyeFace(open,turn,7);
    c.restore();
  } else snapshot(s,open,turn);

  c.save();
  c.globalAlpha *= fade;
  c.translate(70*pan,12*pan);
  c.scale(1+.07*near,1+.1*near);
  // Дві ближні стрічки огинають кутики ока. Хвиля біжить від краю вікна до ока.
  for (let i=0;i<2;i++) {
    const wave = [0,1,2].map(k=>Math.round(10*idle*[34,30,9][k]*sin(t*.00105-k*1.15+i*2.4))/10);
    const top = `M-698 122C-458 ${-232+wave[0]} -367 ${105+wave[1]} -155 ${28+wave[2]}`;
    const ribbon = new Path2D(`${top}C-354 ${159+wave[1]} -470 ${-138+wave[0]} -698 218Z`);
    const shine = 95*idle*sway(t,3+i);
    c.save();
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
    c.rotate(PI);
  }
  c.restore();

  // Іскри спалахують кожна у своєму ритмі.
  c.save();
  for (let i=0;i<9;i++) {
    const glow = Math.max(0,sin(t*(.0008+.00013*i)+i*2.1))**6*idle*fade;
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
for (const name of ['near','wide','near-night','wide-night']) {
  // Розпакований знімок лежить у пам'яті, інакше повтор починається ривком.
  const im = new Image();
  im.onload = async ()=>{ shots[name] = await createImageBitmap(im); };
  im.src = name+'.webp';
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
    shot('wide',36,sceneAt,k,at);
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

function mock(exit) {
  const [ink,muted,page,panel,line,pick,link,good,track] = night
    ? ['#e9eef7','#9aa8bd','#111827','#1a2437','#253149','#223657','#9cc7ff','#5fd6b4','#2a3750']
    : ['#203049','#556579','#f4f6f9','white','#e1e7ee','#e7f1ff','#1259a3','#087b67','#edf1f7'];
  rect(0,0,1120,751,page);
  rect(0,0,218,751,panel);
  rect(217,0,1,751,line);
  c.save();
  c.globalAlpha = smooth((exit-.965)/.035);
  label('Opti',75,51,25,ink);
  c.restore();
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

// ── Перехід: око частинами перетікає в знак меню ──
const EYE = {x:560, y:313}, SIGN = {x:42, y:42}, TINY = 42/560;
const HALF = {w:330, h:200};
const copy = document.createElement('canvas');
copy.width = HALF.w*3; copy.height = HALF.h*3;
const copyContext = copy.getContext('2d');
// Око малюємо окремо, щоб потім різати готову картинку.
function snapshot(s,open,turn) {
  const main = c;
  c = copyContext;
  c.setTransform(1,0,0,1,0,0);
  c.clearRect(0,0,copy.width,copy.height);
  c.setTransform(1.5*s,0,0,1.5*s,copy.width/2,copy.height/2);
  eyeFace(open,turn,7);
  c = main;
}
const noise = n => Math.abs(sin(n*12.9898+4.1)*43758.5453%1);
const clamp = t => Math.min(1,Math.max(0,t));
// Шлях хвилею: вниз-ліворуч, потім угору до знака. bend зсуває частину вбік від решти.
function route(u,bend=0) {
  const v = 1-u, at = (a,b,d,e) => v*v*v*a+3*v*v*u*b+3*v*u*u*d+u*u*u*e;
  const go = (a,b,d,e) => 3*(v*v*(b-a)+2*v*u*(d-b)+u*u*(e-d));
  const dx = go(EYE.x,350,190,SIGN.x), dy = go(EYE.y,505,40,SIGN.y), len = Math.hypot(dx,dy);
  const side = bend*sin(PI*u);
  return {x:at(EYE.x,350,190,SIGN.x)-dy/len*side, y:at(EYE.y,505,40,SIGN.y)+dx/len*side, dx, dy};
}
const shrink = u => mix(1,TINY,smooth(u));
// Частина ока: контур у координатах ока, зсув, поворот, розмір.
function piece(path,center,at,angle,size,flip) {
  c.save();
  c.translate(at.x,at.y);
  c.rotate(angle);
  c.scale(size*flip,size);
  c.translate(-center[0],-center[1]);
  c.clip(path);
  c.drawImage(copy,-HALF.w,-HALF.h,HALF.w*2,HALF.h*2);
  c.restore();
}
const polygon = points => new Path2D('M'+points.map(p=>p.join(' ')).join('L')+'Z');

const sheets = Array.from({length:15},(_,k)=>{
  const w = HALF.w*2/15, x = -HALF.w+k*w, edge = (x,k) => Array.from({length:9},(_,i)=>[x+(k%15?13*sin(i*.8+k*1.7):0),-HALF.h+i*HALF.h/4]);
  return {center:[x+w/2,0], path:polygon([...edge(x,k),...edge(x+w+.7,k+1).reverse()]), late:k/14, k};
});
const mosaic = (()=>{
  const cols = 12, rows = 7, dot = (i,j) => [
    -HALF.w+i*HALF.w*2/cols+(i%cols?(noise(i*7+j*31)-.5)*34:0),
    -HALF.h+j*HALF.h*2/rows+(j%rows?(noise(i*17+j*5)-.5)*34:0)];
  const all = [];
  for (let i=0;i<cols;i++) for (let j=0;j<rows;j++) {
    const [a,b,d,e] = [dot(i,j),dot(i+1,j),dot(i+1,j+1),dot(i,j+1)];
    for (const tri of (i+j)%2?[[a,b,d],[a,d,e]]:[[a,b,e],[b,d,e]]) {
      const center = [0,1].map(n=>(tri[0][n]+tri[1][n]+tri[2][n])/3), k = all.length;
      const grown = tri.map(p=>p.map((v,n)=>v+Math.sign(v-center[n])*.5));
      all.push({center,path:polygon(grown),late:clamp((center[0]+HALF.w)/HALF.w/2*.72+noise(k)*.28),k});
    }
  }
  return all;
})();
const swirl = [0,44,84,128,180,245,340].flatMap((from,ring,radii)=>{
  if (ring===radii.length-1) return [];
  const to = radii[ring+1], count = ring?5+2*ring:1;
  return Array.from({length:count},(_,k)=>{
    const a = tau*k/count+ring*.4, b = a+tau/count+.012, m = (a+b)/2, path = new Path2D();
    path.arc(0,0,to+.6,a,b);
    path.arc(0,0,from,b,a,true);
    path.closePath();
    return {center:ring?[(from+to)/2*cos(m),(from+to)/2*sin(m)]:[0,0],path,late:(1-ring/5)*.88+.12*noise(k+ring*9),k:k+ring*20};
  });
});

// Кожен варіант малює частини для моменту t (0–1) і повертає, скільки вже на місці.
const flows = {
  'Течія'(t) {
    const count = 120, edges = [];
    for (let i=0;i<=count;i++) {
      const u = smoother((t-.42*i/count)/.58), x = -HALF.w+i*HALF.w*2/count;
      const p = route(u), size = shrink(u), lean = sin(PI*u)**.6;
      const angle = Math.atan2(-p.dy,-p.dx)*lean;
      // Посередині шляху стрічка вужча, як струмінь.
      const tall = size*(1-.45*lean);
      edges.push({x:p.x+x*size*cos(angle),y:p.y+x*size*sin(angle),nx:-sin(angle)*tall,ny:cos(angle)*tall,u});
    }
    for (let i=0;i<count;i++) {
      const a = edges[i], b = edges[i+1], w = HALF.w*2/count;
      if (a.u===1) continue;
      const nx = (a.nx+b.nx)/2, ny = (a.ny+b.ny)/2, dx = (b.x-a.x)/w, dy = (b.y-a.y)/w, len = Math.hypot(dx,dy)*w;
      // Смужка заходить під сусідню, щоб між ними не було швів.
      const over = Math.min(6,1+1.6/Math.max(.1,len)), part = Math.min(over,count-i), step = copy.width/count;
      c.save();
      c.transform(dx,dy,nx,ny,a.x,a.y);
      c.drawImage(copy,i*step,0,part*step,copy.height,0,-HALF.h,w*part,HALF.h*2);
      c.restore();
    }
    return edges.filter(e=>e.u>.97).length/edges.length;
  },
  'Аркуші'(t) { return scatter(sheets,t,.5,(p,u)=>({
    bend:(p.k%2?1:-1)*(38+30*noise(p.k)), angle:sin(PI*u)*(p.k%2?.9:-.7), flip:1-.75*sin(PI*u)*Math.abs(sin(u*7+p.k))})); },
  'Мозаїка'(t) { return scatter(mosaic,t,.55,(p,u)=>({
    bend:(noise(p.k+50)-.5)*230, angle:sin(PI*u)*(noise(p.k+90)-.5)*5, flip:1})); },
  'Вихор'(t) { return scatter(swirl,t,.5,(p,u)=>({bend:0, angle:tau*smooth(u), flip:1, orbit:true})); }
};
function scatter(parts,t,spread,how) {
  let landed = 0;
  for (const p of parts) {
    const u = smoother((t-spread*p.late)/(1-spread));
    if (u>.97) landed++;
    if (u===1) continue;
    const {bend,angle,flip,orbit} = how(p,u), size = shrink(u), at = route(u,bend);
    const [x,y] = p.center, q = orbit ? angle : 0;
    // «Вихор»: частини кружляють навколо спільного центра й лише потім стискаються.
    const out = orbit ? size*(1+.35*sin(PI*u)) : size;
    c.globalAlpha = 1-smooth((u-.9)/.1);
    piece(p.path,p.center,{x:at.x+(x*cos(q)-y*sin(q))*out,y:at.y+(x*sin(q)+y*cos(q))*out},angle,size,flip);
  }
  c.globalAlpha = 1;
  return landed/parts.length;
}
const FLOW = 1050;

function waves(t,ready) {
  const open = smooth((t-150)/950)*(t<ready?blink(t):1);
  const exit = smooth((t-ready-250)/500);
  const [bg,,,,,text] = palette;
  if (exit>.25) mock(exit);
  c.save();
  c.globalAlpha = 1-smooth((exit-.25)/.56);
  rect(0,0,1120,751,bg);
  c.globalAlpha = 1-smooth(exit/.26);
  c.textAlign = 'center';
  label('Opti',560,620,55,text,700);
  bar(465,658,190,text,t,ready);
  c.restore();

  c.save();
  c.translate(EYE.x,EYE.y);
  paper(t,open,exit);
  c.restore();
  if (!exit) return;
  const go = clamp((t-ready-250)/FLOW);
  const landed = go===1 ? 1 : flows[flow](go);
  if (!landed) return;
  // Знак проступає, поки частини сходяться, і наприкінці ледь пружинить.
  const kick = clamp((t-ready-250-FLOW*.9)/320);
  const size = (mix(.7,1,smooth(landed))+.16*sin(PI*kick))*TINY*14;
  c.save();
  c.globalAlpha = smooth(landed);
  c.translate(SIGN.x,SIGN.y);
  c.scale(size,size);
  draw(art.icon);
  c.restore();
}

const eyes = document.querySelector('#eyes');
const slow = document.querySelector('#slow');
const theme = document.querySelector('#night');
const done = document.querySelector('#done');
const flowList = document.querySelector('#flows');
const [zoomTab,paperTab] = document.querySelectorAll('nav button');
let request, elapsed, last, ready, zooming, flow = 'Течія';

function frame(t,ready=Infinity) {
  (zooming?zoom:waves)(t,ready);
}
function animate(now) {
  elapsed += Math.min(100,Math.max(0,now-last))*(slow.checked ? .25 : 1);
  last = now;
  frame(elapsed,ready);
  // Після фіналу кадр уже не змінюється.
  if (elapsed<ready+1700) request = requestAnimationFrame(animate);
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
