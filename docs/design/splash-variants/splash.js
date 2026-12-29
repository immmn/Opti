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
      g.addColorStop(parseFloat(attr(stop,'offset'))/100,attr(stop,'stop-color')+alpha);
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

// Тло, дальній край, пігмент, світлий край, акцент, напис.
const colors = {
  tide:    ['#e9f6fc','#092447','#1079b7','#9eddfb','#ff956d','#102c4c'],
  flower:  ['#230d1b','#200617','#be1735','#ff9c91','#ff4c56','#fff0df'],
  dawn:    ['#fff2df','#432234','#dd5338','#ffcd88','#ffad6e','#442435'],
  eclipse: ['#17102f','#180c35','#7040af','#cea8ff','#ffda96','#f8edff'],
  wings:   ['#06282b','#03232e','#098876','#7ff3c0','#ffdb84','#e8fff0'],
  shutter: ['#efefed','#101115','#585a61','#e7e8ec','#fff','#14151a'],
  dark:    ['#141519','#08090c','#60636a','#e0e2e7','#fff','#f5f5f5']
};

let art, palette, variant, selection;
function eyeFace(open,look,turn,depth) {
  const [,deep,pigment,light] = palette;
  const [upper,lower] = art.edges.map(edge=>edge.animate(open));
  if (open>0) {
    const hole = new Path2D(upper);
    hole.addPath(lower);
    c.save();
    c.clip(hole,'evenodd');
    rect(-225,-130,450,260,art.white);
    c.save();
    c.translate(-look*32, (1-open)*10);
    c.scale(1-.11*look*look,1);
    fill(circle(96,4+look*5,6),deep,.28);
    draw(art.rim);
    c.save();
    c.translate(-look*6,0);
    c.rotate(turn);
    draw(art.rays);
    c.restore();
    draw(art.glints);
    c.translate(-look*12,0);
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
  c.translate(look*depth,depth*.7);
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
  const pan = (.97*cos(.00158*t+.58)+.17)*(1-exit);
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
  c.translate(26*pan,-12*pan);
  c.rotate(-pan*.084);
  c.scale(s*(1-.14*pan*pan),s);
  c.transform(1,0,.08*pan,1,0,0);
  eyeFace(open,pan*.9,.85*near+.00036*t,7);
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

const ticks = new Path2D();
for (let i=0;i<120;i++) {
  const a = tau*i/120;
  const r = i%5 ? 219 : 212;
  ticks.moveTo(r*cos(a),r*sin(a));
  ticks.lineTo(225*cos(a),225*sin(a));
}

// Усі пелюстки мають спільні межі. Відблиск залежить від кута до джерела світла.
function blades(radius,angle) {
  const [,deep,ink,light] = palette;
  const step = tau/8;
  const x = radius*cos(step), y = radius*sin(step);
  const blade = new Path2D();
  blade.moveTo(radius,0);
  blade.quadraticCurveTo(radius+20,-84,143,-159);
  blade.arc(0,0,214,-.84,step-.83);
  blade.quadraticCurveTo((radius+20)*cos(step)+84*sin(step),(radius+20)*sin(step)-84*cos(step),x,y);
  blade.closePath();
  const edge = new Path2D();
  edge.moveTo(radius,0);
  edge.quadraticCurveTo(radius+20,-84,143,-159);
  edge.moveTo(radius,0);
  edge.lineTo(x,y);
  c.save();
  c.rotate(angle);
  const metal = linear(80,55,175,-82,deep,light,ink,deep);
  const bright = linear(80,55,175,-82,ink,'#fff',light,ink);
  for (let i=0;i<8;i++) {
    const shine = (.5+.5*cos(2*(i*step+angle)-.65))**5;
    fill(blade,metal);
    if (shine>.01) fill(blade,bright,shine*.7);
    stroke(edge,deep,2);
    c.rotate(step);
  }
  c.restore();
}

function ring(outer,inner,color) {
  const p = circle(outer);
  p.addPath(circle(inner));
  fill(p,color,1,'evenodd');
}

function lens(t,open,exit) {
  const [,deep,ink,light,accent] = palette;
  const angle = .00042*t+smooth(t/1280)*1.37;
  const tilt = .8*cos(.00146*t+.23)*(1-exit);
  const steel = linear(-190,-165,190,162,deep,light,'#fff',ink,deep,light,deep);
  const fade = 1-smooth(exit*1.42);
  const scale = .79+.21*exit;
  c.scale(scale*(1-.19*tilt*tilt),scale);
  c.save();
  c.globalAlpha *= fade;
  c.save();
  c.translate(-38*tilt,15);
  ring(236,195,deep);
  ring(236,232,steel);
  c.restore();
  ring(238,224,steel);
  fill(circle(228),'#12131a');
  c.save();
  c.rotate(-angle*.37);
  stroke(ticks,light,1.55,.86);
  c.restore();
  const radius = 18+120*open+4*sin(t*.004);
  c.save();
  c.scale(.46,.46);
  fill(circle((radius+2)/.46),art.bg);
  c.restore();
  blades(radius,angle);
  c.restore();

  c.save();
  c.clip(circle(202+136*smooth(exit/.8)));
  c.translate(tilt*22,0);
  c.scale(.8+.2*exit,.85+.15*exit);
  eyeFace(open,tilt,-angle*.8,5);
  c.restore();

  c.globalAlpha *= fade;
  ring(215,198,steel);
  c.rotate(-.45+angle*.21);
  stroke(new Path2D('M-164 -77A181 181 0 0 1 75 -165'),linear(-172,-50,84,-160,light+'00','#ffffffad',light+'00'),8);
  fill(new Path2D('M-6 -231H6L0 -219Z'),accent);
}

function hoop(front,height,roll) {
  const [,deep,ink,light,accent] = palette;
  c.save();
  c.rotate(roll);
  const path = new Path2D();
  const a = front ? 0 : PI;
  path.ellipse(0,0,295,height+6,0,a,a+PI);
  path.ellipse(0,0,283,height-6,0,a+PI,a,true);
  path.closePath();
  const metal = linear(-280,0,283,0,deep,light,'#fff',accent,ink,deep,light,'#fff',ink);
  c.translate(0,5);
  fill(path,deep);
  c.translate(0,-5);
  fill(path,metal);
  c.restore();
}

function sphere(t,open,exit) {
  const [,deep,ink,light,accent] = palette;
  const yaw = (.93*(1-smooth(t/1260))-.16*sin(t*.0023))*(1-exit);
  const roll = -.42+.34*yaw+.09*sin(t*.0033);
  const scale = .85+.15*exit;
  c.scale(scale,scale);
  const height = 87+62*open+12*sin(t*.004);
  const fade = 1-smooth(exit*1.45);
  const ball = circle(180);
  c.save();
  c.globalAlpha *= fade;
  c.save();
  c.translate(0,223);
  c.scale(1,.105);
  fill(circle(148),radial(0,0,148,deep+'69',deep+'22',deep+'00'));
  c.restore();
  hoop(false,height,roll);
  fill(ball,radial(-78,-99,180,'#fff',light,ink,deep));
  c.restore();
  c.save();
  c.clip(circle(180+161*smooth((exit-.32)/.48)));
  c.save();
  c.translate(96*yaw,-21*yaw);
  c.rotate(.18*yaw);
  c.scale(.76-.33*yaw*yaw+.24*exit,.81+.19*exit);
  eyeFace(open,-yaw,.00036*t-yaw*.7,4);
  c.restore();
  c.globalAlpha *= fade;
  ring(180,130,radial(0,0,180,deep+'00',deep+'00',deep+'00',deep+'00',deep+'00',deep+'72'));
  const sheen = new Path2D('M-156 -42C-145 -126 -54 -187 38 -157Q92 -141 105 -100C-30 -126 -98 -78 -156 -42Z');
  c.translate(-17*yaw,0);
  fill(sheen,linear(-80,-164,-39,-50,'#ffffffcc','#ffffff08'));
  fill(new Path2D('M-97 -113Q-79 -134 -42 -143L-67 -114L-108 -92Z M-39 -144L-13 -147L-31 -126L-60 -117Z'),'#fff',.84);
  c.translate(17*yaw,0);
  fill(new Path2D('M-138 83C-46 212 124 148 155 38Q136 150 26 164Q-80 178 -138 83Z'),
    linear(-119,60,145,101,light+'00',light,accent,'#fff',light+'00'),.87);
  ring(180,177,linear(-114,-129,86,153,'#fff',light+'00',light));
  c.restore();
  c.save();
  c.globalAlpha *= fade;
  hoop(true,height,roll);
  c.restore();
}

function mock(exit) {
  const ink = '#203049', muted = '#556579';
  rect(0,0,1120,751,'#f4f6f9');
  rect(0,0,218,751,'white');
  rect(217,0,1,751,'#e1e7ee');
  c.save();
  c.globalAlpha = smooth((exit-.965)/.035);
  label('Opti',75,51,25,ink);
  c.restore();
  rect(14,93,190,42,'#e7f1ff',8);
  ['Головна','Стан ПК','Твіки','Очищення','Автозапуск','Програми','Звук','Ігровий режим','Налаштування']
    .forEach((item,i)=>label(item,30,120+i*48,15,i?muted:'#1259a3',i?400:600));
  label('Головна',254,65,28,ink);
  label('—      □      ×',995,30,16,muted,400);
  rect(254,100,830,168,'white',14);
  label('Стан ПК',282,141,18,ink);
  label('Усе гаразд',282,204,32,'#087b67');
  label('Навантаження',254,329,21,ink);
  rect(254,354,830,341,'white',14);
  ['Процесор','Пам’ять','Диск','Відеокарта'].forEach((name,i)=>{
    const pct = [12,46,3,9][i], y = 397+i*78;
    label(name,282,y,15,ink);
    label(pct+'%',1012,y,15,muted);
    rect(282,y+16,765,5,'#edf1f7',2);
    rect(282,y+16,pct*7.65,5,'#4381c6',2);
  });
}

function frame(t) {
  const open = smooth((t-150)/950);
  const exit = smooth((t-1500)/500);
  const sign = smooth((exit-.84)/.16);
  const [bg,,,,,text] = palette;
  const side = variant===2;
  const x = side ? 714 : 560;
  const y = side ? 369 : variant===1 ? 313 : 305;
  if (exit>.25) mock(exit);
  c.save();
  c.globalAlpha = 1-smooth((exit-.25)/.56);
  rect(0,0,1120,751,bg);
  c.globalAlpha = 1-smooth(exit/.26);
  c.textAlign = 'center';
  const tx = side ? 297 : 560;
  const ty = side ? 381 : variant===1 ? 620 : 590;
  label('Opti',tx,ty,side?82:55,text,700);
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
    if (variant===1) paper(t,open,exit,dx,dy,scale);
    else {
      c.translate(dx,dy);
      c.scale(scale,scale);
      if (variant===2) lens(t,open,exit);
      else sphere(t,open,exit);
    }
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

const variants = [...document.querySelectorAll('nav button')];
const eyes = document.querySelector('#eyes');
const slow = document.querySelector('#slow');
const choices = [...EYES,EYES.find(e=>e.id==='shutter')];
let request, elapsed, last;

function animate(now) {
  elapsed = Math.min(2000,elapsed+Math.max(0,now-last)*(slow.checked ? .25 : 1));
  last = now;
  frame(elapsed);
  if (elapsed<2000) request = requestAnimationFrame(animate);
}
function replay() {
  cancelAnimationFrame(request);
  elapsed = 0;
  last = performance.now();
  frame(0);
  request = requestAnimationFrame(animate);
}
function choose(v,index,t) {
  cancelAnimationFrame(request);
  variant = v;
  selection = index;
  const dark = index===6;
  const eye = choices[index];
  const colorsForEye = colors[dark?'dark':eye.id];
  if (palette!==colorsForEye) {
    palette = colorsForEye;
    art = artwork(eye,dark);
  }
  variants.forEach((button,i)=>button.setAttribute('aria-pressed',i+1===v));
  [...eyes.children].forEach((button,i)=>button.setAttribute('aria-pressed',i===index));
  if (t == null) replay();
  else frame(t);
}
variants.forEach((button,i)=>button.onclick = ()=>choose(i+1,selection));
choices.forEach((eye,i)=>{
  const button = document.createElement('button');
  button.title = eye.name+(eye.id==='shutter' ? i===6?' · темна':' · світла' : '');
  button.setAttribute('aria-label',button.title);
  if (i===6) button.className = 'dark';
  const icon = svg();
  eye.draw(icon,{size:32,dark:i===6});
  button.append(icon);
  button.onclick = ()=>choose(variant,i);
  eyes.append(button);
});
document.querySelector('#replay').onclick = replay;
function loadHash() {
  const params = new URLSearchParams(location.hash.slice(1));
  const v = +params.get('v');
  const eye = params.get('eye') || 'tide';
  const index = eye==='shutter' && params.get('dark')==='1' ? 6 : choices.findIndex(e=>e.id===eye);
  choose([1,2,3].includes(v)?v:1,index<0?1:index,params.has('t')?Math.max(0,Math.min(2000,+params.get('t')||0)):null);
}
window.addEventListener('hashchange',loadHash);
loadHash();
