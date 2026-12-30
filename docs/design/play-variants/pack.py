# pack.py <тека рендерів> — картинки макета в img/, контури й межі предметів у geo.js; кольори вікна — з ../tweaks-variants/data.js
import sys, os, json, re
from PIL import Image, ImageFilter, ImageChops
src, here = sys.argv[1], os.path.dirname(os.path.abspath(__file__)); img = here+'/img'
for k in ('idle', 'game', 'work', 'movie', 'night'):
    for d, n in (('room', 'r'), ('pc', 'p')): Image.open(f'{src}/{d}/{k}.png').save(f'{img}/{n}-{k}.webp', quality=84, alpha_quality=90, method=6)
Image.open(f'{src}/knob.png').save(f'{img}/knob.webp', quality=88, method=6)
Image.open(f'{src}/art/game.png').resize((960, 540), Image.LANCZOS).save(f'{img}/th-game.webp', quality=86, method=6)
geo = json.load(open(f'{src}/room/geo.json')); hot = {}
def hull(p):
    p = sorted(set(p)); cr = lambda o, a, b: (a[0]-o[0])*(b[1]-o[1])-(a[1]-o[1])*(b[0]-o[0]); r = []
    for q in (p, p[::-1]):
        h = []
        for c in q:
            while len(h) > 1 and cr(h[-2], h[-1], c) <= 0: h.pop()
            h.append(c)
        r += h[:-1]
    return r
for k in ('monitor', 'pc', 'speakers', 'pad', 'note', 'lamp'):
    a = Image.open(f'{src}/room/mask-{k}.png').convert('RGBA').getchannel('A').point(lambda v: 255 if v > 110 else 0).filter(ImageFilter.MedianFilter(5)); W, H = a.size
    big = a.resize((W//2, H//2)); out = ImageChops.subtract(big.filter(ImageFilter.MaxFilter(5)).filter(ImageFilter.GaussianBlur(1)), big)
    o = Image.new('RGBA', big.size, 'white'); o.putalpha(out); o.save(f'{img}/o-{k}.webp', quality=80, alpha_quality=90, method=6)
    if k == 'monitor': m = Image.new('RGBA', a.size, 'white'); m.putalpha(a); m.save(f'{img}/m-tv.webp', quality=80, alpha_quality=95, method=6)
    halves = [(0, 0, W, H)] if k != 'speakers' else [(0, 0, W//2-60, H), (W//2-60, 0, W, H)]; hot[k] = []
    for b in halves:
        c = a.crop(b).resize(((b[2]-b[0])//10, H//10)); px = c.load(); pts = [(x*10+b[0], y*10) for y in range(c.height) for x in range(c.width) if px[x, y] > 127]
        if pts: hot[k].append([[round(x/W*1000), round(y/W*1000)] for x, y in hull(pts)])
s = open(here+'/../tweaks-variants/data.js', encoding='utf-8').read(); eyes = json.loads(re.search(r'const EYES=(.*?);\n', s)[1]); e = next(e for e in eyes if e['id'] == 'tide')
open(here+'/geo.js', 'w', encoding='utf-8', newline='\n').write('// Зроблено pack.py\nconst GEO='+json.dumps(dict(geo, hot=hot))+';\nconst EYE='+json.dumps(e)+';\n'); print({k: [len(p) for p in v] for k, v in hot.items()}, geo)
