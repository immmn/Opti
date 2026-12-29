# Файл шарів для програми: нова модель (layers.py) + ноутбук із давніших рендерів (pack.py).
# py -3.12 bake.py D:/opti-3d/out/new D:/opti-3d/webp D:/opti-3d/sprites.js ../../../../crates/opti-app/assets/pc/day.bin
# Формат: довжина заголовка (u32), заголовок JSON, самі WebP підряд.
import io, json, math, os, re, struct, sys, numpy as np
from concurrent.futures import ThreadPoolExecutor
from PIL import Image, ImageDraw, ImageFilter
import lanes, waterline
new, old, js, dst = sys.argv[1:]; K = 52; Image.MAX_IMAGE_PIXELS = None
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
def shade(n, b):
    al = 1-np.clip(gray(n)/(FLOOR if n == '_sh_board' else PLATE), 0, 1); al = np.clip((al-.03)*1.03, 0, .8); im = Image.new('RGBA', (al.shape[1], al.shape[0]), (13, 24, 48, 0))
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
LAP = re.compile(r'^(lap|lid|l(cool|ram|nvme|bat)(_on)?|fan_lap_.*|c[cg]pu|sh_(lap|l(cool|ram|nvme|bat)(_up)?))$')
for n, box in read('SPR').items():
    if LAP.match(n): sprites[n] = (box, open(f'{old}/{n}.webp', 'rb').read())
# Де доріжку видно: дивимося в маску плати кожні 0,1 одиниці
b = meta('mask')['_mask_board']; a = np.asarray(Image.open(f'{new}/_mask_board.png').convert('L')); desk = []
for l in lanes.L['desk']:
    p = l['p']; seg = [math.dist(u, v) for u, v in zip(p, p[1:])]; v = ''
    for i in range(round(sum(seg)/.1)+1):
        q = min(i*.1, sum(seg)); k = 0
        while k < len(seg)-1 and q > seg[k]: q -= seg[k]; k += 1
        t = q/seg[k] if seg[k] else 0; x, y = (p[k][j]+(p[k+1][j]-p[k][j])*t for j in (0, 1)); X, Y = (x-y)*.70710678*K-b[0], (x+y)*.40824829*K-b[1]
        v += '1' if 0 <= Y < a.shape[0]-1 and 0 <= X < a.shape[1]-1 and a[int(Y), int(X)] > 128 else '0'
    desk.append(dict(l, v=v))
print('доріжок видно', round(100*sum(l['v'].count('1') for l in desk)/sum(len(l['v']) for l in desk)), '%')
layers, blob = {}, b''
for n, (box, data) in sprites.items(): layers[n] = box+[len(blob), len(data)]; blob += data
head = json.dumps(dict(layers=layers, lanes=dict(desk=desk, lap=read('LANES')['lap']), tubes=bend), separators=(',', ':')).encode()
open(dst, 'wb').write(struct.pack('<I', len(head))+head+blob); print(len(layers), 'шарів,', (len(head)+len(blob))//1024, 'КБ')
for n in sorted(layers, key=lambda n: -layers[n][5])[:14]: print(n, layers[n][5]//1024, end='; ')
