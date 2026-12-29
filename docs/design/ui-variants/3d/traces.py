# Текстури плат: шум доріжок, поверх — ті самі доріжки, якими біжать сигнали (lanes.py). Плюс екран ноутбука.
import random, sys, math, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__))); import lanes
from PIL import Image, ImageDraw, ImageFont
K = 200; PCB, C1, C2, LANE, SILK, GOLD = (232, 237, 243), (216, 225, 235), (210, 220, 231), (170, 187, 207), (122, 140, 162), (214, 178, 104)
if 'dark' in sys.argv: PCB, C1, C2, LANE, SILK = (26, 30, 37), (42, 48, 58), (48, 55, 66), (98, 111, 130), (165, 176, 192)
def make(kit, W, H, noise, name, deco):
    random.seed(7); im = Image.new('RGB', (int(W*K), int(H*K)), PCB); d = ImageDraw.Draw(im); bump = Image.new('L', im.size, 110); b = ImageDraw.Draw(bump)
    def line(pts, w, c, via, h=150):
        p = [(x*K, y*K) for x, y in pts]; q = max(2, int(w*K)); d.line(p, fill=c, width=q, joint='curve'); b.line(p, fill=h, width=q, joint='curve')
        if via:
            for x, y in (p[0], p[-1]):
                for r, c2, h2 in ((.05*K, GOLD, 170), (.022*K, (96, 104, 116), 40)): d.ellipse((x-r, y-r, x+r, y+r), fill=c2); b.ellipse((x-r, y-r, x+r, y+r), fill=h2)
    for _ in range(noise):
        x, y = random.uniform(.4, W-.4), random.uniform(.4, H-.4); l = random.uniform(.3, 1.3); s = random.choice([-1, 1]); t = random.uniform(.1, .4)
        line([(x, y), (x+l, y), (x+l+t, y+s*t)] if random.random() < .5 else [(x, y), (x, y+l), (x+s*t, y+l+t)], .03, random.choice([C1, C2]), random.random() < .5)
    for l in lanes.L[kit]: line(l['p'], .2, PCB, False, 110)
    for l in lanes.L[kit]: line(l['p'], .034, LANE, True)
    f = lambda s: ImageFont.truetype('C:/Windows/Fonts/bahnschrift.ttf', int(s*K))
    def txt(x, y, s, t):
        if 'dark' in sys.argv: return  # на екрані такі літери — лише цятки
        i = Image.new('L', (int(6*K), int(1.2*K)), 0); ImageDraw.Draw(i).text((4, 4), t, font=f(s), fill=255); i = i.crop(i.getbbox()); im.paste(SILK, (int(x*K), int(y*K)), i)
    deco(txt, lambda x, y, w, h: d.rectangle((x*K, y*K, (x+w)*K, (y+h)*K), outline=SILK, width=5)); im.save(f'{sys.argv[1]}/{name}.png'); bump.save(f'{sys.argv[1]}/{name}-bump.png')
def desk(txt, r):
    txt(12.4, .45, .22, 'DIMM_A1  A2  B1  B2'); txt(3.6, 9.75, .24, 'PCIE_1'); txt(4.1, 2.5, .22, 'CPU_FAN'); txt(3.0, 15.75, .24, 'PCIE_2')
    if 'dark' in sys.argv:
        for q in ((19.05, 5.35, 1.0, 3.75), (17.35, 1.75, 1.1, 4.6)): r(*q)
    for q in ((3.6, 2.2, 6.9, 6.6),)*('dark' not in sys.argv)+((15.98, 10.1, 1.75, 5.6), (17.95, 10.1, 1.7, 5.6)): r(*q)
make('desk', 20.4, 17, 170, 'dark' if 'dark' in sys.argv else 'board', desk)
if 'dark' in sys.argv: sys.exit()
# Плата ноутбука починається з (1, .9): доріжки задано в координатах корпусу
o = lanes.L['lap']; lanes.L['lap'] = [dict(l, p=[(x-.8, y-.8) for x, y in l['p']]) for l in o]; make('lap', 20.4, 9, 130, 'lap', lambda txt, r: (txt(14.6, 8.3, .2, 'M2_1'), txt(3.9, 8.55, .2, 'SO-DIMM'), txt(11.4, 8.62, .16, 'BATT')))
# Екран
def screen(name, c, eye):
    W, H = 1760, 850; im = Image.new('RGB', (W, H)); p = im.load(); h = lambda s: tuple(int(s[i:i+2], 16) for i in (0, 2, 4)); mix = lambda a, b, t: tuple(int(u+(v-u)*t) for u, v in zip(a, b)); C = [h(x) for x in c]
    for y in range(H):
        for x in range(W):
            t = (x/W+y/H)/2; q = mix(C[0], C[1], min(1, t*1.8)) if t < .55 else mix(C[1], C[2], (t-.55)/.45); u, v = x/W, y/H
            if v < .13+.13*math.sin(u*7.2+.4)-.05*u: q = mix(C[3], C[4], u)
            if v > .83-.12*math.sin(u*6.4-.7)-.3*max(0, u-.5): q = mix(C[5], C[6], u)
            p[x, y] = q
    d = ImageDraw.Draw(im); s, cx, cy = 5.2, W/2-32*5.2, H/2-33*5.2-55; bz = lambda a, b, c, e, n=400: [(cx+s*((1-t)**3*a[0]+3*(1-t)**2*t*b[0]+3*(1-t)*t*t*c[0]+t**3*e[0]), cy+s*((1-t)**3*a[1]+3*(1-t)**2*t*b[1]+3*(1-t)*t*t*c[1]+t**3*e[1])) for t in [i/n for i in range(n+1)]]
    o = bz((6, 33), (16, 21), (48, 21), (58, 33))+bz((58, 33), (48, 49), (16, 49), (6, 33)); [d.ellipse((a-15, b-15, a+15, b+15), fill=eye) for a, b in o]; r = 40; X, Y = cx+32*s, cy+34*s; d.ellipse((X-r, Y-r, X+r, Y+r), fill=eye)
    f = ImageFont.truetype('C:/Windows/Fonts/bahnschrift.ttf', 120); w = d.textlength('Opti', font=f); d.text((W/2-w/2, H/2+70), 'Opti', font=f, fill=eye); im.save(f'{sys.argv[1]}/{name}.png')
screen('screen-day', ['bfe3f7', 'e9f3f8', 'ffd9c2', '7cc6ee', 'd9eefa', 'ffe0c9', 'ffab86'], (15, 39, 64)); screen('screen-night', ['143a80', '0d2454', '1a1c48', '2a68bd', '123371', '2b2450', 'a04a52'], (255, 255, 255))
