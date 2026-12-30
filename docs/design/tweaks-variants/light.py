# light.py <тека raw> — ПК, розкладений на світло: намальоване програмою → img/ і light.js
#   a-<стан>-<око>       ПК без світла
#   k-<стан>-<k>         тінь однієї деталі: лягає на неї, поки в ній не все ввімкнено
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
# Сама плата без тіні від радіатора, якого там немає: лишаємо непрозоре й вузьку смужку довкола, де обведення
def no_shadow(im):
    solid = im.getchannel('a').point(lambda v: 255 if v > 251 else 0).filter(ImageFilter.MinFilter(5)).filter(ImageFilter.MaxFilter(5))
    return Image.composite(im, none, solid.filter(ImageFilter.MaxFilter(11)).filter(ImageFilter.GaussianBlur(1.5)))
for eye in EYES:
    for s in '90123hxo':
        im = raw(f'a-{s}-{eye}'); save(no_shadow(im) if s == 'o' else im, f'a-{s}-{eye}', 80)
        for k in {'h': (), 'o': (4,)}.get(s, (1, 2, 3, 4)):
            im = raw(f'l-{s}-{k}-{eye}')
            if k == 4 and s != 'o':
                m = disks(s); save(Image.composite(im, none, m), f'l-{s}-5-{eye}', 66); im = Image.composite(none, im, m)
            save(im, f'l-{s}-{k}-{eye}', 66)

for s in '90123':
    for k in range(1, 6):
        m = Image.frombuffer('L', (W, H), open(f'{D}/k-{s}-{k}.raw', 'rb').read(), 'raw', 'L', 0, 1); im = Image.new('RGBA', (W, H), (4, 7, 12, 0)); im.putalpha(m)
        im.save(f'{OUT}/img/k-{s}-{k}.webp', quality=60, alpha_quality=90, method=4)

m = raw('a-o-tide').getchannel('a').point(lambda v: 255 if v > 249 else 0).filter(ImageFilter.GaussianBlur(.7)); im = Image.new('RGBA', (W, H), (4, 7, 12, 0)); im.putalpha(m); im.save(f'{OUT}/img/k-o-4.webp', quality=60, method=4)

# Силует помпи: усередині її обведення
gray = lambda a, b: ImageChops.difference(a.convert('RGBA').convert('RGB'), b.convert('RGBA').convert('RGB')).convert('L')
ring = gray(raw('a-h-tide'), raw('a-9-tide')).point(lambda v: 255 if v > 26 else 0)
ring = ring.filter(ImageFilter.MaxFilter(3)); ImageDraw.floodfill(ring, (2, 2), 128)
pump = ring.point(lambda v: 0 if v == 128 else 255).filter(ImageFilter.MaxFilter(5)).filter(ImageFilter.GaussianBlur(1.2))
mask = Image.new('RGBA', (W, H), (255, 255, 255, 0)); mask.putalpha(pump); mask.save(f'{OUT}/img/mask-pump.webp', lossless=True)

# Доріжки плати: кути в пікселях моделі, довжини відрізків і мітки, де доріжку видно (кожна 0,1 одиниці сцени)
b = open(os.path.join(R, 'crates/opti-app/assets/pc/day.bin'), 'rb').read(); n = struct.unpack('<I', b[:4])[0]; lanes = json.loads(b[4:4 + n])['lanes']['desk']
px = json.load(open(f'{D}/lanes.json')); ln = lambda a, b: round(((b[0]-a[0])**2 + (b[1]-a[1])**2) ** .5, 3)
out = [dict(p=[[round(c, 1) for c in q] for q in pts], l=[ln(a, b) for a, b in zip(l['p'], l['p'][1:])], v=l['v']) for l, (_, pts) in zip(lanes, px)]
# Під дисками плата гола: на рендері там лише рамки. Проводимо доріжки від роз'ємів; у програму — додати в 3d/lanes.py
(X0, Y0), (x0, y0) = px[0][1][0], lanes[0]['p'][0]; (X1, _), (x1, y1) = px[0][1][-1], lanes[0]['p'][-1]; U = (X1 - X0) / ((x1 - y1) - (x0 - y0)); V = U * .40824829 / .70710678
at = lambda x, y: [round(X0 + ((x - y) - (x0 - y0)) * U, 1), round(Y0 + ((x + y) - (x0 + y0)) * V, 1)]
for box in (15.98, 17.95):
    for i in range(8):
        a, b, m, end = box + .3 + .15*i, box + .14 + .208*i, 11.5 + .09*abs(i - 3.5), (15.35, 14.5, 15.0, 13.9, 14.2, 15.1, 14.6, 15.4)[i]
        q = [(a, 10.62), (a, m), (b, m + abs(b - a)), (b, end)]; l = [ln(u, v) for u, v in zip(q, q[1:])]
        out.append(dict(p=[at(*c) for c in q], l=l, v='1' * (round(sum(l) / .1) + 1), e=1))
open(f'{OUT}/light.js', 'w', encoding='utf-8', newline='\n').write('// Доріжки плати, зроблено light.py\nconst LANES=' + json.dumps(out, separators=(',', ':')) + ';\n')
print(len(out), 'доріжок; помпа', pump.getbbox())
