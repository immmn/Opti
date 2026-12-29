# Файл шарів для програми: ПК (layers.py), ноутбук (laplayers.py) і одна картинка з давніших рендерів (pack.py).
# py -3.12 bake.py D:/opti-3d/out/new D:/opti-3d/laptop/layers D:/opti-3d/webp D:/opti-3d/sprites.js ../../../../crates/opti-app/assets/pc/day.bin
# Формат: довжина заголовка (u32), заголовок JSON, самі WebP підряд.
import io, json, math, os, re, struct, sys, numpy as np
from concurrent.futures import ThreadPoolExecutor
from PIL import Image, ImageDraw, ImageFilter
import lanes, lapover, lapplan, waterline
new, lap, old, js, dst = sys.argv[1:]; K = 52; Image.MAX_IMAGE_PIXELS = None
meta = lambda s: json.load(open(f'{new}/{s}.json'))
read = lambda n: json.loads(re.search(r'const ' + n + r' = (.*?);\n', open(js, encoding='utf-8').read()).group(1))
def pack(im, x, y, sc=1, q=84):
    a = im.getchannel('A').point(lambda v: 255 if v > 2 else 0).getbbox(); im = im.crop(a); f = io.BytesIO(); im.save(f, 'WEBP', quality=q, alpha_quality=88, method=6)
    return [round(x+a[0]*sc), round(y+a[1]*sc), im.width*sc, im.height*sc], f.getvalue()
def circle(im, b, k):
    # Лише отвір вентилятора: лопаті крутяться в ньому, решта деталі стоїть
    Y, X = np.mgrid[0:im.height, 0:im.width]; X = (X+.5+b[0])/K; Y = (Y+.5+b[1])/K
    if k == 'gpu': z, r = 2.95, 2.13; cx, cy = .7+2.72+4.62, 10.5+2.8; u, v = X/.70710678, (Y+z*.81649658)/.40824829; dx, dy = (u+v)/2-cx, (v-u)/2-cy
    else: y, r = -.86, 2.5; x = X/.70710678+y; dx, dy = x-11, ((x+y)*.40824829-Y)/.81649658-2.9
    a = np.clip((r-np.hypot(dx, dy))*K+.5, 0, 1); im.putalpha(Image.fromarray((a*np.asarray(im.getchannel('A'), float)).astype('uint8'))); return im
def layer(n, b):
    im = Image.open(f'{new}/{n}.png').convert('RGBA'); fan = n.startswith('fan_')
    if fan: im = circle(im, b, n[4:7])
    if n.startswith('hdd_arm'):
        mk = Image.new('L', im.size, 0); X, Y = (25.3-4.6)*.70710678*K-b[0], ((25.3+4.6)*.40824829-1.2*.81649658)*K-b[1]; r = 2.86*K
        ImageDraw.Draw(mk).ellipse((X-r, Y-r*.57735, X+r, Y+r*.57735), fill=255); im.putalpha(mk.filter(ImageFilter.GaussianBlur(1)))
    return pack(im, b[0], b[1], q=70 if '_b' in n and fan else 78 if fan else 84)
sh = meta('shadow'); gray = lambda n: np.asarray(Image.open(f'{new}/{n}.png').convert('RGB'), float).mean(2)+1
FLOOR, PLATE = gray('_floor'), gray('_plate')
def shade(n, b, seen=1):
    al = 1-np.clip(gray(n)/(FLOOR if n in ('_sh_board', '_sh_lap') else PLATE), 0, 1); al = np.clip((al-.03)*1.03, 0, .8)*seen; im = Image.new('RGBA', (al.shape[1], al.shape[0]), (13, 24, 48, 0))
    im.putalpha(Image.fromarray((al*255).astype('uint8')).filter(ImageFilter.GaussianBlur(.8))); return pack(im, b[0], b[1], 2, 60)
def tank():
    # Колба без верхівки води; ту — воду й колір поверхні окремо — програма малює щокадру: вона хитається
    b = meta('water')['tank_wet']; wet, dry, top = (np.asarray(Image.open(f'{new}/tank_{n}.png').convert('RGBA'), float) for n in ('wet', 'dry', 'top')); im = lambda a: Image.fromarray(np.clip(a+.5, 0, 255).astype('uint8'), 'RGBA')
    m, z = waterline.wet(b, wet.shape)[..., None], waterline.zone(b, wet.shape); al = wet[..., 3:]*m+dry[..., 3:]*(1-m); mix = (wet[..., :3]*wet[..., 3:]*m+dry[..., :3]*dry[..., 3:]*(1-m))/np.maximum(al, 1)
    cut = lambda a: im(np.dstack([a[..., :3], a[..., 3]*z])); return {'tank': pack(im(np.dstack([mix, al])), b[0], b[1]), 'tank_wet': pack(cut(wet), b[0], b[1]), 'tank_top': pack(cut(top), b[0], b[1])}
small = meta('small'); bend = small.pop('_tubes'); jobs = {}
with ThreadPoolExecutor(8) as pool:
    for n, b in {**meta('parts'), **small, **{k: v for k, v in meta('water').items() if k.startswith('tube')}, **meta('fans')}.items(): jobs[n] = pool.submit(layer, n, b)
    for n, b in {**sh, '_sh_board': meta('water')['_sh_board']}.items():
        if n.startswith('_sh_'): jobs[n[1:]] = pool.submit(shade, n, b)
sprites = {n: j.result() for n, j in jobs.items()} | tank()
# Вбудована графіка на картці — кристал із давніших рендерів
sprites['cgpu'] = (read('SPR')['cgpu'], open(f'{old}/cgpu.webp', 'rb').read())

# ——— Ноутбук ———
note = {}
for k in ('ground', 'parts', 'small', 'fans', 'shadow', 'mask'): note |= json.load(open(f'{lap}/{k}.json'))
pic = lambda n: Image.open(f'{lap}/{n}.png').convert('RGBA')
def cut(im, a): im.putalpha(Image.fromarray(np.clip(np.asarray(im.getchannel('A'), float)*a+.5, 0, 255).astype('uint8'))); return im
def ring(shape, b, z, r):
    Y, X = np.mgrid[0:shape[1], 0:shape[0]]; u, v = (X+.5+b[0])/K/.70710678, ((Y+.5+b[1])/K+z*.81649658)/.40824829; return np.clip((r-np.hypot((u+v)/2-3.25, (v-u)/2-3.95))*K+.5, 0, 1)
STRIPS = dict(lcool=[(cx-.72, 1.78, .565, 1.44, .15, .05) for cx in (lapplan.CPU[0], lapplan.GPU[0])], lram=[(lapplan.RAMX+.63, lapplan.RAMY[0]+1.59, .54, 4.14, .17, .05)], lbat=[(4.35, 13.56, .565, 13.3, .13, .035)])
def strips(im, b, boxes, e=.08):
    # Від деталі з запаленою смугою лишаємо саму смугу
    m = Image.new('L', im.size); d = ImageDraw.Draw(m)
    for x, y, z, w, h, t in boxes:
        q = lambda x, y, z: ((x-y)*.70710678*K-b[0], ((x+y)*.40824829-z*.81649658)*K-b[1]); x0, y0, z0, x1, y1, z1 = x-e, y-e, z-e, x+w+e, y+h+e, z+t+e
        d.polygon([q(*p) for p in ((x0, y1, z0), (x0, y1, z1), (x0, y0, z1), (x1, y0, z1), (x1, y0, z0), (x1, y1, z0))], fill=255)
    return cut(im, np.asarray(m)/255)
def screen(size, b):
    # Де на картинці екран, 0–1
    S = 4; m = Image.new('L', (size[0]*S, size[1]*S)); x, y, w, h = lapplan.SCR; o, u, _, v = note['_quad']; r = lapplan.SCR_R; at = [(x+e+r*math.cos(t), y+f+r*math.sin(t)) for e, f, k in ((w-r, h-r, 0), (r, h-r, 1), (r, r, 2), (w-r, r, 3)) for t in [(k+i/16)*math.pi/2 for i in range(17)]]
    q = [[o[i]+(u[i]-o[i])*(e-x)/w+(v[i]-o[i])*(f-y)/h for i in range(3)] for e, f in at]; ImageDraw.Draw(m).polygon([(((e-f)*.70710678*K-b[0])*S, (((e+f)*.40824829-g*.81649658)*K-b[1])*S) for e, f, g in q], fill=255)
    return m.resize(size, Image.BOX)
def notebook(n, b):
    if n.startswith('fan_'): im = pic(n); return pack(cut(im, np.minimum(ring(im.size, b, .89, 1.61), ring(im.size, b, .975, 1.62))), b[0], b[1], q=70 if '_b' in n else 78)
    if n == 'lscrew5': im = pic(n); a = np.asarray(im.getchannel('A'), float)/255; return pack(cut(im, np.clip(a-.06, 0, 1)/.94/np.maximum(a, .01)), b[0], b[1])
    im = pic(n)
    if n == 'lap':  # екран чорний: світло ока програма додає до того, що під ним
        a = im.getchannel('A'); im = Image.composite(Image.new('RGBA', im.size, (0, 0, 0, 255)), im, screen(im.size, b)); im.putalpha(a)
    return pack(strips(im, b, STRIPS[n[:-3]]) if n.endswith('_on') else im, b[0], b[1])
with ThreadPoolExecutor(8) as pool: made = {n: pool.submit(notebook, n, b) for n, b in note.items() if n[0] != '_'}
sprites |= {n: j.result() for n, j in made.items()}
x, y, *_ = note['lap']
for n, parts in (('lap_over', ('lcool', 'lbat')), ('lram_over', ('lram',)), ('lnvme_over', ('lnvme',))):
    a = np.maximum.reduce([lapover.over(lap, note, p) for p in parts]); im = pic('lap'); im.putalpha(Image.fromarray((a*255+.5).astype('uint8'))); sprites[n] = pack(im, x, y)
bright = lambda n: np.asarray(Image.open(f'{lap}/{n}.png').convert('RGB'), float).mean(2)+1
FLOOR, PLATE, gray = bright('_floor'), bright('_plate'), bright
big = note['_plate']; dark = 1-np.asarray(screen((big[2], big[3]), big).resize(FLOOR.shape[::-1], Image.BOX), float)/255  # на екрані тіні немає: він світить сам
case = Image.new('L', (big[2], big[3])); case.paste(pic('lap').getchannel('A'), (int(note['lap'][0]-big[0]), int(note['lap'][1]-big[1]))); case = np.asarray(case.resize(FLOOR.shape[::-1], Image.BOX), float)/255  # піднята деталь затіняє лише сам ноутбук
for n, b in note.items():
    if n.startswith('_sh_'): sprites[n[1:]] = shade(n, b, dark*case if n.endswith('_up') else dark)

# Де доріжку видно: дивимося в маску плати кожні 0,1 одиниці
def seen(l, a, b, z):
    p = l['p']; seg = [math.dist(u, v) for u, v in zip(p, p[1:])]; v = ''
    for i in range(round(sum(seg)/.1)+1):
        q = min(i*.1, sum(seg)); k = 0
        while k < len(seg)-1 and q > seg[k]: q -= seg[k]; k += 1
        t = q/seg[k] if seg[k] else 0; x, y = (p[k][j]+(p[k+1][j]-p[k][j])*t for j in (0, 1)); X, Y = (x-y)*.70710678*K-b[0], ((x+y)*.40824829-z*.81649658)*K-b[1]
        v += '1' if 0 <= Y < a.shape[0]-1 and 0 <= X < a.shape[1]-1 and a[int(Y), int(X)] > 128 else '0'
    return dict(l, v=v, **({'z': z} if z else {}))
def tracks(kit, f, b, z=0):
    a = np.asarray(Image.open(f).convert('L')); all = [seen(l, a, b, z) for l in lanes.L[kit]]; print(kit, 'доріжок видно', round(100*sum(l['v'].count('1') for l in all)/sum(len(l['v']) for l in all)), '%'); return all
desk, note = tracks('desk', f'{new}/_mask_board.png', meta('mask')['_mask_board']), tracks('lap2', f'{lap}/_mask_lap.png', note['_mask_lap'], lapplan.Z)
layers, blob = {}, b''
for n, (box, data) in sprites.items(): layers[n] = box+[len(blob), len(data)]; blob += data
head = json.dumps(dict(layers=layers, lanes=dict(desk=desk, lap=note), tubes=bend), separators=(',', ':')).encode()
open(dst, 'wb').write(struct.pack('<I', len(head))+head+blob); print(len(layers), 'шарів,', (len(head)+len(blob))//1024, 'КБ')
for n in sorted(layers, key=lambda n: -layers[n][5])[:14]: print(n, layers[n][5]//1024, end='; ')
