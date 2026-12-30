# light.py <тека raw> — ПК, розкладений на світло: намальоване програмою → img/ і light.js
#   a-<стан>-<око>       ПК без світла
#   l-<стан>-<k>-<око>   лише світло однієї деталі, його додають поверх (1 охолодження, 2 відеокарта, 3 памʼять, 4 плата, 5 диски)
# Стани: 9 — усе на місці, 0–3 — піднято деталь, h — обведено помпу, o — сама плата, x — над платою піднято все
import json, os, sys, struct
from PIL import Image, ImageChops, ImageDraw, ImageFilter
R = os.path.join(os.path.dirname(os.path.abspath(__file__)), '../../..'); OUT = os.path.join(R, 'docs/design/tweaks-variants'); D = sys.argv[1]
W, H = 1000, 760
EYES = [e for e in json.load(open(os.path.join(R, 'data/themes.json'), encoding='utf-8'))]
raw = lambda n: Image.frombuffer('RGBa', (W, H), open(f'{D}/{n}_{W}x{H}.raw', 'rb').read(), 'raw', 'RGBa', 0, 1)
save = lambda im, n, q: (im if n[0] == 'a' else im.resize((640, 486), Image.LANCZOS)).convert('RGBA').save(f'{OUT}/img/{n}.webp', quality=q, alpha_quality=80, method=4)

# Диски світять від тієї самої фарби, що й плата: відділяємо їх за місцем, у стані 3 — разом із піднятим
def disks(state):
    m = Image.new('L', (W, H)); d = ImageDraw.Draw(m); p = [(418, 590), (525, 548), (622, 590), (490, 672), (405, 628)]
    d.polygon(p, fill=255)
    if state in '3x': d.polygon([(x, y - (140 if y < 600 else 0)) for x, y in p], fill=255)
    return m
none = Image.new('RGBa', (W, H))
# Сама плата без тіні від радіатора, якого там немає: тінь — чисто чорна й напівпрозора
def no_shadow(im):
    r, g, b, a = im.split(); top = ImageChops.lighter(ImageChops.lighter(r, g), b)
    dark = ImageChops.multiply(top.point(lambda v: 255 if v < 8 else 0), a.point(lambda v: 255 if v < 250 else 0))
    return Image.composite(none, im, dark.filter(ImageFilter.GaussianBlur(.6)))
for eye in EYES:
    for s in '90123hxo':
        im = raw(f'a-{s}-{eye}'); save(no_shadow(im) if s == 'o' else im, f'a-{s}-{eye}', 80)
        for k in {'h': (), 'o': (4,)}.get(s, (1, 2, 3, 4)):
            im = raw(f'l-{s}-{k}-{eye}')
            if k == 4 and s != 'o':
                m = disks(s); save(Image.composite(im, none, m), f'l-{s}-5-{eye}', 66); im = Image.composite(none, im, m)
            save(im, f'l-{s}-{k}-{eye}', 66)

# Силует помпи: усередині її обведення
gray = lambda a, b: ImageChops.difference(a.convert('RGBA').convert('RGB'), b.convert('RGBA').convert('RGB')).convert('L')
ring = gray(raw('a-h-tide'), raw('a-9-tide')).point(lambda v: 255 if v > 26 else 0)
ring = ring.filter(ImageFilter.MaxFilter(3)); ImageDraw.floodfill(ring, (2, 2), 128)
pump = ring.point(lambda v: 0 if v == 128 else 255).filter(ImageFilter.MaxFilter(5)).filter(ImageFilter.GaussianBlur(1.2))
mask = Image.new('RGBA', (W, H), (255, 255, 255, 0)); mask.putalpha(pump); mask.save(f'{OUT}/img/mask-pump.webp', lossless=True)

# Доріжки плати: лише там, де їх не закриває гніздо, а в стані x — ще й піднята деталь
b = open(os.path.join(R, 'crates/opti-app/assets/pc/day.bin'), 'rb').read(); n = struct.unpack('<I', b[:4])[0]; lanes = json.loads(b[4:4 + n])['lanes']['desk']
px = json.load(open(f'{D}/lanes.json')); seen = gray(raw('a-x-tide'), raw('a-o-tide')).filter(ImageFilter.GaussianBlur(1)).point(lambda v: 255 if v < 14 else 0)
def runs(lane, pts, free):
    P, out, run, k, done = lane['p'], [], [], 0, 0.0
    ln = lambda k: ((P[k+1][0]-P[k][0])**2 + (P[k+1][1]-P[k][1])**2) ** .5
    for i, v in enumerate(lane['v']):
        d = i * .1
        while k + 2 < len(P) and d > done + ln(k): done += ln(k); k += 1
        t = min(1, (d - done) / ln(k)); x, y = (pts[k][j] + (pts[k+1][j] - pts[k][j]) * t for j in (0, 1))
        if v == '1' and 0 <= x < W and 0 <= y < H and free(x, y): run.append((round(x, 1), round(y, 1)))
        else: out.append(run); run = []
    out.append(run); return [r for r in out if len(r) > 8]
def thin(r):  # без точок, що лежать на прямій
    o = [r[0]]
    for a, m, c in zip(r, r[1:], r[2:]):
        if abs((m[0]-a[0])*(c[1]-a[1]) - (m[1]-a[1])*(c[0]-a[0])) > .35: o.append(m)
    return o + [r[-1]]
tr = {k: ['M' + 'L'.join(f'{x:g} {y:g}' for x, y in thin(r)) for lane, (_, pts) in zip(lanes, px) for r in runs(lane, pts, f)] for k, f in (('o', lambda x, y: True), ('x', lambda x, y: seen.getpixel((int(x), int(y))) > 0))}
open(f'{OUT}/light.js', 'w', encoding='utf-8', newline='\n').write('// Доріжки плати в пікселях моделі, зроблено light.py\nconst TRACES=' + json.dumps(tr) + ';\n')
print({k: len(v) for k, v in tr.items()}, 'pump', pump.getbbox())
