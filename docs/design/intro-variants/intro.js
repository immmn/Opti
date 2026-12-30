'use strict';

// Шари day.bin. Положення, розмір, початок на аркуші WebP та ознака кольорового шару.
const frames = {
  sh_board: [-620,4,1598,810,4,4,0],
  sh_cpu: [-580,170,1430,604,4,822,0],
  gpu: [-615,81,793,554,4,1434,0],
  sh_gpu: [-622,240,1132,542,805,1434,0],
  sh_ram: [-580,306,1052,468,4,1996,0],
  sh_nvme: [-580,364,1090,410,4,2472,0],
  cpu: [-121,3,352,318,1102,2472,0],
  gpu_post: [-618,84,229,268,1462,2472,0],
  ram: [131,175,293,262,1699,2472,0],
  nvme: [19,546,243,144,4,2890,0],
  fan_gpu_s0: [-305,264,223,128,255,2890,0],
  fan_gpu_s1: [-305,264,223,128,486,2890,0],
  fan_gpu_s2: [-305,264,223,128,717,2890,0],
  fan_gpu_s3: [-305,264,223,128,948,2890,0],
  fan_gpu_s4: [-305,264,223,128,1179,2890,0],
  fan_gpu_s5: [-305,264,223,128,1410,2890,0],
  fan_gpu_s6: [-305,264,223,128,1641,2890,0],
  fan_gpu_s7: [-305,264,223,128,4,3042,0],
  rail1: [-134,140,188,125,235,3042,0],
  rail0: [49,246,188,124,431,3042,0],
  latch0_0_0: [402,228,39,71,627,3042,0],
  latch0_1_0: [111,401,40,66,674,3042,0],
  gpu_latch_0: [-19,440,50,61,722,3042,0],
  bolt0: [205,240,29,22,780,3042,0],
  bolt1: [205,240,29,22,817,3042,0],
  bolt2: [205,240,29,22,854,3042,0],
  bolt3: [205,240,29,22,891,3042,0],
  bolt4: [205,240,29,22,928,3042,0],
  bolt5: [205,240,29,22,965,3042,0],
  bolt6: [205,240,29,22,1002,3042,0],
  bolt7: [205,240,29,22,1039,3042,0],
  bolt8: [205,240,29,22,1076,3042,0],
  board: [-616,-51,1357,852,4,4,1],
  rad: [134,-255,714,632,4,864,1],
  gpu_on: [-615,81,793,554,726,864,1],
  tube0: [82,43,710,322,4,1504,1],
  tank: [820,136,110,290,722,1504,1],
  tube1: [112,56,680,274,840,1504,1],
  ram_on: [131,175,294,262,1528,1504,1],
  fan_rad_s0: [344,-27,184,238,1830,1504,1],
  fan_rad_s1: [344,-27,184,238,4,1834,1],
  fan_rad_s2: [344,-27,184,238,196,1834,1],
  fan_rad_s3: [344,-27,184,238,388,1834,1],
  fan_rad_s4: [344,-27,184,238,580,1834,1],
  fan_rad_s5: [344,-27,184,238,772,1834,1],
  fan_rad_s6: [344,-27,184,238,964,1834,1],
  fan_rad_s7: [344,-27,184,238,1156,1834,1]
};
const lanes = [
  [[208,269],[233,283],[365,283],[390,297]],
  [[186,281],[210,295],[304,295],[349,321]],
  [[165,293],[188,306],[243,306],[309,344]],
  [[144,305],[165,318],[182,318],[268,367]],
  [[122,318],[143,330],[143,342],[228,391]],
  [[101,330],[124,343],[124,377],[188,414]],
  [[80,342],[104,356],[104,412],[147,437]],
  [[513,381],[541,397],[541,418],[261,580]],
  [[460,412],[481,424],[481,443],[253,575]],
  [[407,442],[421,450],[421,468],[244,570]],
  [[354,473],[361,477],[361,493],[236,565]],
  [[301,503],[301,503],[301,518],[227,560]],
  [[414,509],[359,541],[359,562],[295,599]],
  [[422,513],[371,543],[371,566],[304,604]],
  [[430,518],[382,546],[382,569],[313,609]],
  [[438,523],[394,548],[394,572],[321,614]],
  [[548,361],[667,430],[667,460],[535,536]],
  [[539,366],[654,432],[654,457],[526,531]],
  [[531,370],[641,434],[641,455],[517,526]],
  [[409,618],[176,753],[74,753],[-552,391]],
  [[400,613],[169,747],[81,747],[-507,407]],
  [[231,530],[-15,673]],
  [[240,535],[2,673]],
  [[-81,274],[-101,286],[-242,286],[-283,310]],
  [[-63,284],[-83,296],[-181,296],[-244,333]],
  [[-44,295],[-64,307],[-120,307],[-204,356]],
  [[-26,306],[-46,317],[-58,317],[-164,379]],
  [[-7,316],[-29,329],[-29,346],[-125,401]],
  [[11,327],[-14,341],[-14,383],[-85,424]],
  [[29,338],[2,353],[2,420],[-45,447]],
  [[48,348],[17,366],[17,457],[-6,470]],
  [[4,518],[-237,379]],
  [[-4,522],[-222,396]],
  [[-50,549],[-125,505],[-162,505],[-320,414]],
  [[-57,553],[-128,512],[-165,512],[-327,418]],
  [[-64,557],[-131,519],[-168,519],[-335,422]]
];
const hoses = [[[92,110],[97,107],[102,104],[106,102],[110,99],[115,96],[121,93],[138,86],[152,78],[167,72],[181,66],[196,62],[213,59],[244,58],[271,60],[296,65],[319,72],[344,81],[371,91],[401,103],[426,115],[449,128],[472,143],[496,159],[522,178],[550,201],[574,224],[596,246],[618,268],[643,291],[673,314],[684,322],[694,330],[703,336],[714,342],[725,347],[739,350],[746,351],[753,351],[759,350],[765,349],[771,347],[778,345],[782,344],[785,342],[787,340],[790,338],[793,336],[796,334]],[[121,110],[127,107],[131,104],[135,102],[139,99],[144,96],[151,93],[169,87],[185,81],[200,76],[215,73],[231,71],[249,70],[276,71],[301,74],[323,79],[344,86],[367,95],[392,105],[421,118],[446,131],[470,145],[492,160],[516,176],[542,194],[565,210],[585,225],[603,240],[621,254],[642,268],[667,284],[679,291],[689,297],[700,303],[711,308],[723,313],[737,315],[745,316],[752,316],[758,315],[765,313],[771,311],[778,309],[782,307],[785,306],[787,304],[790,302],[793,300],[796,298]]];

const themes = [
  {id:'tide', light:'bfe3f7 e9f3f8 d3e8f6 74c0ee d9eefa d5ebf8 8accf0',
    dark:'14619f 0a2b50 04101f 1c71b8 125a98 0b3058 030b16', ink:'#0a3355', accent:'#0866b2', glow:'#53ebff'},
  {id:'eclipse', light:'d8caf8 f1ecfc e4daf9 b299ef e8dffb e3d7fa bfa8f2',
    dark:'4f2a9e 210f4a 0b051b 7a47dc 472590 26124f 080314', ink:'#321860', accent:'#6531b7', glow:'#e1adff'},
  {id:'dawn', light:'ffe6c0 fff5e8 ffe0c4 ffb85c ffeacb ffe3bd ffbf74',
    dark:'a94a16 451a09 170803 b8531a 9c4213 4f1f0c 100502', ink:'#552414', accent:'#ad3b12', glow:'#ffcb71'}
];
const $ = s => document.querySelector(s);
const canvas = $('canvas'), ctx = canvas.getContext('2d',{willReadFrequently:true});
const motion = matchMedia('(prefers-reduced-motion: reduce)');
const images = {};
let c = ctx, theme = themes[0], dark = false, variant = 0, accent, ready = false;
let time = 0, slow = false, last, request;

const clamp = t => Math.min(1,Math.max(0,t));
function ease(t,a,b) {
  const f = clamp((t-a)/(b-a));
  return f*f*(3-2*f);
}
function line(points,color,width,alpha=1,progress=1) {
  if (alpha<=0 || progress<=0) return;
  c.save();
  c.strokeStyle=color;
  c.globalAlpha*=alpha;
  c.lineWidth=width;
  c.lineJoin=c.lineCap='round';
  c.beginPath();
  c.moveTo(...points[0]);
  const end=(points.length-1)*progress;
  for (let i=1;i<=Math.floor(end);i++) c.lineTo(...points[i]);
  if (end%1) {
    const [x,y]=points[Math.floor(end)], [u,v]=points[Math.ceil(end)];
    c.lineTo(x+(u-x)*(end%1),y+(v-y)*(end%1));
  }
  c.stroke();
  c.restore();
}
function ring(x,y,w,h,color,alpha=1) {
  c.save();
  c.globalAlpha*=alpha;
  c.beginPath();
  c.ellipse(x,y,w,h,0,0,2*Math.PI);
  c.strokeStyle=color;
  c.lineWidth=3;
  c.stroke();
  c.restore();
}
function part(name,dx=0,dy=0,alpha=1) {
  if (alpha<=0) return;
  const [x,y,w,h,u,v,tinted]=frames[name];
  const scale=name.startsWith('sh_') ? .5 : 1;
  const opacity=c.globalAlpha;
  c.globalAlpha*=alpha;
  c.drawImage(images[tinted?theme.id:'parts'],u,v,w*scale,h*scale,x+dx,y+dy,w,h);
  c.globalAlpha=opacity;
}
function rotors(kind,step,turn) {
  const frame=Math.floor(turn);
  for (const i of [-step,0,step]) {
    part('fan_'+kind+'_s'+(frame%8),36.77*i,21.23*i);
    if (turn%1) part('fan_'+kind+'_s'+((frame+1)%8),36.77*i,21.23*i,turn%1);
  }
}
function pumpEye(amount) {
  if (!amount) return;
  c.save();
  c.globalAlpha=amount;
  c.transform(175,-101,77,122,-44,151);
  c.drawImage(images[theme.id+'-eye'],0,0,1,1);
  c.restore();
}
function guide(x,y,dx,dy,f) {
  c.save();
  c.setLineDash([10,9]);
  line([[x,y],[x+dx*f,y+dy*f]],accent,3,.8*f);
  c.restore();
  ring(x,y,12,7,accent,f);
}

// Усі зміщення відраховуємо від положень деталей на Головній.
function model(t,turn=0,screen=true) {
  const rad=1-ease(t,.12,1.95), pump=1-ease(t,1.5,2.98);
  const disk=1-ease(t,3.72,4.93), card=1-ease(t,4.32,5.95);
  const light=ease(t,5.7,6.65);
  part('sh_board',0,0,.75);
  c.save();
  c.translate(226*rad,-220*rad);
  part('rad');
  rotors('rad',5.5,turn);
  part('tank',56*rad,0);
  c.restore();
  part('board');
  part('sh_cpu',0,0,1-pump);
  part('sh_gpu',0,0,1-card);
  part('sh_nvme',0,0,1-disk);
  for (let i=0;i<4;i++) {
    const seated=ease(t,2.75+.18*i,3.75+.18*i);
    part('sh_ram',i*36.77,i*21.23,seated);
  }
  if (rad) guide(704,265,226,-220,rad);
  if (pump) {
    guide(-117,238,0,-475,pump);
    guide(217,248,0,-475,pump);
  }
  part('tube1',0,0,ease(t,2.76,3.42));
  part('tube0',0,0,ease(t,2.76,3.42));
  c.save();
  c.translate(0,-475*pump);
  function rail(name,x) {
    part(name);
    const lock=ease(t,2.81,3.52);
    for (const y of [3.4,7.6]) {
      part('bolt'+Math.round(8*lock),(x-9.38-y+3.4)*36.77,(x-9.38+y-3.4)*21.23-75*(1-lock));
    }
  }
  rail('rail1',4.42);
  part('cpu');
  if (screen) pumpEye(light);
  rail('rail0',9.38);
  c.restore();
  for (let i=0;i<4;i++) {
    const x=36.77*i,y=21.23*i,up=1-ease(t,2.75+.18*i,3.75+.18*i);
    part('latch0_0_0',x,y);
    if (up) guide(140+x,426+y,280+i*36,-238+i*38,up);
    c.save();
    c.translate(x+(280+i*36)*up,y+(-238+i*38)*up);
    if (light<1) part('ram');
    part('ram_on',0,0,light);
    c.restore();
    part('latch0_1_0',x,y);
  }
  if (disk) guide(165,627,385,111,disk);
  part('nvme',385*disk,111*disk);
  part('gpu_latch_0');
  if (card) {
    guide(-460,364,-449,-206,card);
    guide(-34,463,-449,-206,card);
  }
  c.save();
  c.translate(-449*card,-206*card);
  part('gpu_post');
  if (light<1) part('gpu');
  part('gpu_on',0,0,light);
  rotors('gpu',4.62,turn);
  c.restore();
}

function assembly(t) {
  const spread=1-ease(t,4,6.85);
  c.translate(150,275);
  c.scale(1-.27*spread,1-.27*spread);
  c.translate(-150+125*spread,-275+116*spread);
  model(t,48*ease(t,5.94,7.5));
}
function surface(w,h) {
  const el=document.createElement('canvas');
  el.width=w;
  el.height=h;
  return el.getContext('2d',{willReadFrequently:true});
}
const assembled=surface(1640,1120), grey=surface(1640,1120), face=surface(960,560);
function compose() {
  c=assembled;
  c.clearRect(0,0,1640,1120);
  c.save();
  c.translate(645,280);
  model(8,0,false);
  grey.clearRect(0,0,1640,1120);
  grey.filter='grayscale(1) contrast(.82)';
  grey.drawImage(assembled.canvas,0,0);
  pumpEye(1);
  c.restore();
  c=ctx;
  face.globalCompositeOperation='copy';
  face.drawImage(images[theme.id+'-eye'],0,0);
  face.globalCompositeOperation='destination-in';
  const fade=face.createLinearGradient(0,0,960,0);
  for (const f of [0,.18,.82,1]) fade.addColorStop(f,f===0||f===1?'transparent':'white');
  face.fillStyle=fade;
  face.fillRect(0,0,960,560);
}
function still() {
  c.drawImage(assembled.canvas,-645,-280);
}


// Креслення. Сітка та контури лежать під однією рухомою межею.
const outline=surface(1640,1120);
function tintLines() {
  outline.globalCompositeOperation='copy';
  outline.drawImage(images.drawing,0,0);
  outline.globalCompositeOperation='source-in';
  outline.fillStyle=dark?'#e9faff':theme.ink;
  outline.fillRect(0,0,1640,1120);
}
function sweep(x) {
  c.beginPath();
  c.moveTo(-1250,-500);
  c.lineTo(x+450,-500);
  c.lineTo(x-370,1000);
  c.lineTo(-1250,1000);
  c.clip();
}
function drawing(t) {
  const grid=1-ease(t,5.35,7.4), trace=ease(t,0,2.7);
  for (let i=-16;i<=16;i++) {
    const a=i*63, opacity=(1-Math.abs(i)/17)*grid*.22;
    line([[-3460,a-1726],[3740,a+2432]],accent,1.8,opacity);
    line([[-3460,a+2432],[3740,a-1726]],accent,1.8,opacity);
  }
  const corners=[[-578,364],[-14,35],[704,432],[130,764],[-578,364]];
  line(corners,accent,4,grid,.14+.86*trace);
  for (let [x,y] of corners.slice(0,4)) {
    ring(x,y,22,13,accent,grid);
    line([[x-44,y],[x+44,y]],accent,2,grid);
    line([[x,y-28],[x,y+28]],accent,2,grid);
  }
  c.globalAlpha=(.19+.81*ease(t,1.4,4.2))*grid;
  c.drawImage(outline.canvas,-645,-280);
  c.globalAlpha=1;
  lanes.forEach((path,i)=>line(path,accent,3.2,grid,.04+.96*ease(t,.02*(i%10),1.3+(i%11)*.12)));
  for (let i=0;i<2;i++) line(hoses[i],accent,4,grid,ease(t,1.6+i*.24,3.57+i*.24));
  for (const i of [-1,0,1]) {
    ring(-194+i*170,328+i*98,111,64,accent,grid*ease(t,1.7+i*.36,2.7+i*.36));
  }
  const x=-1040+2390*ease(t,3.22,6.88);
  line([[x+362,-340],[x-288,850]],accent,4,ease(t,3.22,4.1)*(1-ease(t,5.92,6.8)));
  c.save();
  sweep(x);
  still();
  c.restore();
}

const outward=hoses[1].slice().reverse();
function flow(path,f,alpha) {
  if (!f) return;
  line(path,theme.glow,16,.66*alpha,f);
  line(path,'white',4,.8*alpha,f);
  for (let j=f*(path.length-1)-3;j>1;j-=7) {
    const [x,y]=path[Math.floor(j)], [u,v]=path[Math.ceil(j)];
    ring(x+(u-x)*(j%1),y+(v-y)*(j%1),3,3,'white',.82*alpha*(1-f));
  }
}
function circulation(t) {
  const fill=ease(t,0,2), glow=1-ease(t,5.96,7.36);
  const near=1-ease(t,.6,6.95);
  c.translate(150,275);
  c.scale(1+near,1+near);
  c.translate(-150-482*(1-ease(t,1,4.5)),-275+95*near);
  const radius=1100*ease(t,4.8,7.47);
  c.save();
  c.beginPath();
  c.rect(-645,-280,1640,1120);
  c.moveTo(52+radius,170);
  c.arc(52,170,radius,0,2*Math.PI);
  c.clip('evenodd');
  c.drawImage(grey.canvas,-645,-280);
  const level=368-150*fill;
  c.save();
  c.beginPath();
  c.roundRect(839,level,77,392-level,22);
  c.clip();
  part('tank');
  c.restore();
  ring(878,level+5,37,15,theme.glow,glow);
  for(let i=0;i<11;i++) {
    const u=(i*.31+t*.48)%1;
    ring(876+25*Math.sin(i*21+t),370-u*(370-level),2+i%4,2+i%4,'white',Math.sin(u*Math.PI)*glow*fill);
  }
  c.save();
  c.beginPath();
  c.rect(-620,-260,1600,1100);
  c.moveTo(108,3);
  c.lineTo(235,175);
  c.lineTo(30,250);
  c.lineTo(30,3);
  c.clip('evenodd');
  flow(outward,ease(t,1.65,3.8),glow);
  flow(hoses[0],ease(t,3.83,5.76),glow);
  c.restore();
  pumpEye(ease(t,3.4,4));
  c.restore();
  if (t>4.8) {
    c.beginPath();
    c.arc(52,170,radius,0,2*Math.PI);
    c.clip();
    model(8,48*ease(t,5.5,7.5));
  }
}
function lids(w,h) {
  const p=new Path2D();
  p.moveTo(-w,0);
  p.bezierCurveTo(-w*.35,-h*1.32,w*.36,-h*1.32,w,0);
  p.bezierCurveTo(w*.36,h*1.32,-w*.35,h*1.32,-w,0);
  return p;
}
function gaze(t) {
  const blink=ease(t,1.94,2.89), open=ease(t,2.9,6.94), finish=ease(t,5.55,7.48);
  c.save();
  c.translate(150,275);
  if (blink<1) {
    const w=1040+85*ease(t,0,2);
    c.save();
    c.globalAlpha=1-ease(t,2.61,2.89);
    c.scale(1,1-.99*blink);
    c.drawImage(face.canvas,-w/2,-w*7/24,w,w*7/12);
    c.restore();
  }
  const w=404+205*ease(t,0,2.9)+666*open,h=226*(1-blink)+813*open;
  if (open) {
    c.save();
    c.clip(lids(w,h));
    c.translate(-150,-275);
    still();
    c.restore();
  }
  for (let i=0;i<4;i++) {
    c.lineWidth=i===0?10:3;
    c.strokeStyle=i===1?theme.glow:accent;
    c.globalAlpha=(1-finish)*ease(t,.45+i*.18,2.5)*(1-i*.19);
    c.stroke(lids(w+i*96,h+i*(36+65*open)));
  }
  c.restore();
}

const stories=[assembly,drawing,circulation,gaze];
let k,center,edgeFade;
function paint() {
  if (!ready) return;
  ctx.resetTransform();
  ctx.clearRect(0,0,canvas.width,canvas.height);
  ctx.setTransform(k,0,0,k,canvas.width/2-150*k,center-275*k);
  ctx.save();
  if (time>=7.5) still();
  else stories[variant](time);
  ctx.restore();
  if (variant===2 && time<6.95 && edgeFade) {
    ctx.save();
    ctx.resetTransform();
    ctx.globalCompositeOperation='destination-out';
    ctx.globalAlpha=1-ease(time,4.2,6.95);
    ctx.fillStyle=edgeFade;
    ctx.fillRect(0,0,canvas.width,canvas.height);
    ctx.restore();
  }
  $('.track div').style.transform='scaleX('+time/8+')';
  $('time').textContent='0:0'+Math.floor(time);
}
function resize() {
  const d=Math.min(devicePixelRatio,1800/canvas.clientWidth,1120/canvas.clientHeight);
  canvas.width=Math.round(canvas.clientWidth*d);
  canvas.height=Math.round(canvas.clientHeight*d);
  const top=$('header').offsetHeight*d, bottom=($('.player').offsetTop||canvas.clientHeight)*d;
  k=Math.max(0,Math.min(canvas.width/1820,(bottom-top)/1190));
  center=(top+bottom)/2;
  edgeFade=null;
  if (top) {
    edgeFade=ctx.createLinearGradient(0,top*.72,0,bottom+16*d);
    edgeFade.addColorStop(0,'#000d');
    edgeFade.addColorStop(.16,'transparent');
    edgeFade.addColorStop(.84,'transparent');
    edgeFade.addColorStop(1,'#000b');
  }
  paint();
}
function mark(group,i) {
  document.querySelectorAll(group+' button').forEach((b,n)=>b.setAttribute('aria-pressed',n===i));
}
function palette() {
  const sky=theme[dark?'dark':'light'].split(' ');
  document.querySelectorAll('.sky stop').forEach((s,i)=>s.setAttribute('stop-color','#'+sky[i]));
  accent=dark?theme.glow:theme.accent;
  document.body.classList.toggle('dark',dark);
  document.body.style.setProperty('--ink',dark?'#f4faff':theme.ink);
  document.body.style.setProperty('--accent',accent);
  mark('.eyes',themes.indexOf(theme));
  mark('.modes',+dark);
  if (ready) {
    compose();
    tintLines();
    paint();
  }
}
function tick(now) {
  time=Math.min(8,time+Math.max(0,now-last)/(slow?2000:1000));
  last=now;
  paint();
  if (time<8) request=requestAnimationFrame(tick);
}
function skip() {
  cancelAnimationFrame(request);
  time=8;
  paint();
}
function replay() {
  cancelAnimationFrame(request);
  if (motion.matches) return skip();
  time=0;
  last=performance.now();
  paint();
  if (ready) request=requestAnimationFrame(tick);
}
function choose(group,fn) {
  document.querySelectorAll(group+' button').forEach((b,i)=>b.onclick=()=>fn(i));
}
choose('nav',i=>{ variant=i; mark('nav',i); replay(); });
choose('.eyes',i=>{ theme=themes[i]; palette(); });
choose('.modes',i=>{ dark=!!i; palette(); });
$('#again').onclick=replay;
$('#skip').onclick=skip;
$('#speed').onclick=()=>{
  slow=!slow;
  $('#speed').setAttribute('aria-pressed',slow);
};
addEventListener('keydown',e=>{
  if (e.key==='Escape'||(time<8&&(e.key==='Enter'||e.key===' '))) {
    e.preventDefault();
    skip();
  }
});
motion.addEventListener('change',()=>{ if (motion.matches) skip(); });
new ResizeObserver(resize).observe(canvas);
mark('nav',0);
palette();
Promise.all(['parts','drawing',...themes.flatMap(t=>[t.id,t.id+'-eye'])].map(name=>{
  const img=images[name]=new Image();
  img.src='img/'+name+'.webp';
  return img.decode();
})).then(()=>{
  ready=true;
  resize();
  palette();
  if (time<8) replay();
});
