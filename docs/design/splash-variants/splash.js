'use strict';

const canvas = document.querySelector('canvas');
const c = canvas.getContext('2d', {alpha:false, willReadFrequently:true});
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

// Краї аркушів проходять повз камеру швидше за райдужку.
function paper(t,open,exit,dx,dy,scale) {
  const [,deep,ink,light,accent] = palette;
  const pan = 1-smooth(t/1500);
  const near = smooth(t/1420);
  const fade = 1-smooth(exit*2.4);
  const s = .68+.23*near+.025*sin(t*.003);
  c.save();
  c.globalAlpha *= fade;
  c.translate(-pan*48,-9*pan);
  c.scale(2.2-.06*near,1.17+.11*near);
  c.transform(1,.045*pan,0,1,0,0);
  // Зріз паперу, пофарбований зісподу.
  const sheet = art.ribbons.find(p=>!p.width);
  c.save();
  c.translate(-pan*6,7);
  fill(sheet.path,ink,.62);
  c.restore();
  draw(art.ribbons);
  c.restore();

  c.save();
  c.translate(dx,dy);
  c.scale(scale,scale);
  c.scale(s,s);
  eyeFace(open,.85*near+.00036*t,7);
  c.restore();

  c.save();
  c.globalAlpha *= fade;
  c.translate(70*pan,12*pan);
  c.scale(1+.07*near,1+.1*near);
  // Дві ближні стрічки огинають кутики ока.
  const ribbon = new Path2D('M-698 122C-458 -232 -367 105 -155 28C-354 159 -470 -138 -698 218Z');
  for (let i=0;i<2;i++) {
    c.save();
    c.translate(0,27*(1-near));
    c.save();
    c.translate(pan*20,18);
    fill(ribbon,deep,.19);
    c.translate(-pan*13,-10);
    fill(ribbon,deep);
    c.restore();
    fill(ribbon,linear(-550,0,-185,0,ink,light,'#fff',light,ink));
    stroke(new Path2D('M-680 117C-438 -173 -365 117 -155 28'),accent,2.4);
    c.restore();
    c.rotate(PI);
  }
  c.restore();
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

function frame(t) {
  const open = smooth((t-150)/950);
  const exit = smooth((t-1500)/500);
  const sign = smooth((exit-.84)/.16);
  const [bg,,,,,text] = palette;
  const x = 560, y = 313;
  if (exit>.25) mock(exit);
  c.save();
  c.globalAlpha = 1-smooth((exit-.25)/.56);
  rect(0,0,1120,751,bg);
  c.globalAlpha = 1-smooth(exit/.26);
  c.textAlign = 'center';
  const tx = 560, ty = 620;
  label('Opti',tx,ty,55,text,700);
  const progress = smooth(t/1500);
  rect(tx-95,ty+38,190,3,text+'30',1.5);
  rect(tx-95,ty+38,190*progress,3,text,1.5);
  c.restore();

  // Центр знака рухається дугою. Обидві форми збігаються в точці (42,42).
  c.save();
  const scale = mix(42/560,1,(1-exit)**1.52);
  const dx = (42-x)*exit;
  const dy = (42-y)*exit-52*sin(PI*exit);
  c.translate(x,y);
  if (sign<1) {
    c.save();
    c.globalAlpha = 1-sign;
    paper(t,open,exit,dx,dy,scale);
    c.restore();
  }
  if (sign>0) {
    c.globalAlpha = sign;
    c.translate(dx,dy);
    c.scale(scale*14,scale*14);
    draw(art.icon);
  }
  c.restore();
}

const eyes = document.querySelector('#eyes');
const slow = document.querySelector('#slow');
const theme = document.querySelector('#night');
const film = document.querySelector('video');
const [zoomTab,paperTab] = document.querySelectorAll('nav button');
let request, elapsed, last;

function animate(now) {
  elapsed = Math.min(2000,elapsed+Math.max(0,now-last)*(slow.checked ? .25 : 1));
  last = now;
  frame(elapsed);
  if (elapsed<2000) request = requestAnimationFrame(animate);
}
function replay() {
  cancelAnimationFrame(request);
  if (!film.hidden) {
    film.playbackRate = slow.checked ? .25 : 1;
    film.currentTime = 0;
    film.play();
    return;
  }
  elapsed = 0;
  last = performance.now();
  frame(0);
  request = requestAnimationFrame(animate);
}
// zoom: готовий ролик; інакше малюємо «Паперові хвилі» з обраним оком.
function show(zoom,index=selection) {
  cancelAnimationFrame(request);
  film.pause();
  night = theme.checked;
  selection = index;
  document.documentElement.classList.toggle('night',night);
  film.hidden = !zoom;
  canvas.hidden = eyes.hidden = zoom;
  zoomTab.setAttribute('aria-pressed',zoom);
  paperTab.setAttribute('aria-pressed',!zoom);
  if (zoom) {
    const src = night ? 'zoom-night.mp4' : 'zoom.mp4';
    if (film.getAttribute('src')!==src) film.src = src;
  } else {
    const eye = EYES[index];
    const dark = night && eye.id==='shutter';
    palette = dark ? colors.dark : night && colors[eye.id+'-night'] || colors[eye.id];
    art = artwork(eye,dark);
    [...eyes.children].forEach((button,i)=>button.setAttribute('aria-pressed',i===index));
  }
  replay();
}
EYES.forEach((eye,i)=>{
  const button = document.createElement('button');
  button.title = eye.name;
  button.setAttribute('aria-label',eye.name);
  const icon = svg();
  eye.draw(icon,{size:32});
  button.append(icon);
  button.onclick = ()=>show(false,i);
  eyes.append(button);
});
zoomTab.onclick = ()=>show(true);
paperTab.onclick = ()=>show(false);
theme.onchange = slow.onchange = ()=>show(!film.hidden);
document.querySelector('#replay').onclick = replay;
show(true,EYES.findIndex(eye=>eye.id==='tide'));
