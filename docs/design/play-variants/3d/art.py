# Що показує монітор у кожній сцені: py -3.12 art.py <тека>
import sys, os, math, random
from PIL import Image, ImageDraw, ImageFilter
out = sys.argv[1]; os.makedirs(out, exist_ok=True); W, H = 1920, 1080
def grad(stops):
    im = Image.new('RGB', (1, H)); px = im.load()
    for y in range(H):
        t = y/(H-1)
        for (a, c), (b, d) in zip(stops, stops[1:]):
            if a <= t <= b: k = (t-a)/(b-a); px[0, y] = tuple(round(p+(q-p)*k) for p, q in zip(c, d))
    return im.resize((W, H))
def ridge(d, base, amp, col, seed, step=24):
    random.seed(seed); ph = [random.random()*9 for _ in range(4)]
    pts = [(x, base-amp*(.5*math.sin(x/310+ph[0])+.3*math.sin(x/140+ph[1])+.16*math.sin(x/61+ph[2])+.08*math.sin(x/23+ph[3]))) for x in range(0, W+step, step)]
    d.polygon(pts+[(W, H), (0, H)], fill=col)
def glow(im, x, y, r, col, a):
    g = Image.new('L', im.size, 0); ImageDraw.Draw(g).ellipse((x-r, y-r, x+r, y+r), fill=a); g = g.filter(ImageFilter.GaussianBlur(r*.6)); im.paste(Image.new('RGB', im.size, col), (0, 0), g)
def game():
    im = grad([(0, (18, 20, 74)), (.45, (92, 58, 168)), (.72, (255, 128, 120)), (1, (255, 190, 120))]); glow(im, 1240, 640, 260, (255, 226, 170), 255); d = ImageDraw.Draw(im); d.ellipse((1130, 530, 1350, 750), fill=(255, 238, 200))
    ridge(d, 760, 190, (92, 60, 150), 3); ridge(d, 850, 150, (52, 38, 112), 8); ridge(d, 965, 110, (22, 22, 66), 5)
    # мандрівник на гребені, приціл і смужки життя
    x, y = 640, 838; d.polygon([(x, y-70), (x-34, y+40), (x+30, y+40)], fill=(12, 12, 40)); d.ellipse((x-16, y-104, x+16, y-72), fill=(12, 12, 40)); d.line((x+26, y-96, x+40, y+44), fill=(60, 230, 255), width=7)
    for a, b in ((0, 1), (1, 0)): d.line((960-46*a, 500-46*b, 960-18*a, 500-18*b), fill='white', width=6); d.line((960+18*a, 500+18*b, 960+46*a, 500+46*b), fill='white', width=6)
    d.rounded_rectangle((70, 960, 560, 990), 15, fill=(10, 10, 36)); d.rounded_rectangle((70, 960, 430, 990), 15, fill=(70, 235, 190)); d.rounded_rectangle((70, 1006, 400, 1026), 10, fill=(10, 10, 36)); d.rounded_rectangle((70, 1006, 340, 1026), 10, fill=(80, 180, 255))
    d.ellipse((1660, 60, 1860, 260), fill=(14, 16, 60), outline=(180, 200, 255), width=6); d.polygon([(1760, 120), (1735, 190), (1760, 174), (1785, 190)], fill=(80, 230, 255)); return im
def work():
    im = grad([(0, (176, 214, 246)), (1, (226, 240, 252))]); d = ImageDraw.Draw(im); r = d.rounded_rectangle
    r((120, 90, 1130, 960), 30, fill='white'); r((120, 90, 1130, 160), 30, fill=(28, 74, 130)); d.rectangle((120, 130, 1130, 160), fill=(28, 74, 130)); r((200, 230, 700, 270), 16, fill=(24, 40, 66))
    for i, w in enumerate((830, 800, 850, 620, 0, 840, 790, 820, 440)):
        if w: r((200, 330+i*62, 200+w, 350+i*62), 10, fill=(178, 192, 210))
    r((1200, 90, 1800, 500), 30, fill='white')
    for i, h in enumerate((90, 150, 120, 210, 180, 260)): r((1270+i*80, 440-h, 1320+i*80, 440), 10, fill=(44, 128, 220) if i == 5 else (156, 196, 238))
    r((1200, 560, 1800, 960), 30, fill=(20, 46, 82))
    for i, w in enumerate((300, 420, 360, 200)): r((1260, 640+i*70, 1260+w, 662+i*70), 11, fill=((92, 208, 190), (214, 226, 242), (214, 226, 242), (250, 178, 110))[i])
    return im
def movie():
    im = grad([(0, (4, 14, 26)), (.5, (20, 72, 92)), (.62, (232, 146, 84)), (.7, (96, 60, 60)), (1, (10, 16, 26))]); glow(im, 960, 650, 190, (255, 214, 150), 255); d = ImageDraw.Draw(im); d.pieslice((810, 540, 1110, 840), 180, 360, fill=(255, 226, 172)); d.rectangle((0, 690, W, H), fill=(14, 34, 46))
    random.seed(2)
    for i in range(70): y = 700+i*3.4; w = 30+i*3+random.random()*60; x = 960+random.uniform(-40, 40); d.line((x-w, y, x+w, y), fill=(236, 160, 100) if i % 2 else (120, 92, 84), width=3)
    d.polygon([(560, 742), (760, 742), (720, 786), (596, 786)], fill=(4, 10, 16)); d.polygon([(656, 736), (656, 560), (742, 730)], fill=(4, 10, 16)); d.rectangle((0, 0, W, 130), fill=(0, 0, 0)); d.rectangle((0, H-130, W, H), fill=(0, 0, 0)); return im
def night():
    im = grad([(0, (6, 9, 22)), (1, (26, 24, 48))]); glow(im, 1400, 330, 150, (120, 110, 130), 120); d = ImageDraw.Draw(im); random.seed(4)
    for _ in range(90): x, y, s = random.uniform(0, W), random.uniform(0, 700), random.choice((2, 2, 3, 5)); d.ellipse((x, y, x+s, y+s), fill=(190, 196, 230))
    m = Image.new('L', im.size, 0); q = ImageDraw.Draw(m); q.ellipse((1300, 220, 1500, 420), fill=255); q.ellipse((1236, 180, 1436, 380), fill=0); im.paste(Image.new('RGB', im.size, (255, 226, 178)), (0, 0), m); ridge(d, 880, 90, (14, 14, 34), 6); ridge(d, 980, 70, (8, 8, 22), 9); return im
def idle():
    im = grad([(0, (86, 170, 226)), (1, (186, 222, 246))]); d = ImageDraw.Draw(im); ridge(d, 640, 120, (128, 194, 236), 2); ridge(d, 820, 130, (214, 236, 250), 7); return im
for f in (game, work, movie, night, idle): f().save(f'{out}/{f.__name__}.png')

# Ті самі картинки шарами: py -3.12 art.py <тека> <тека img макета>
if len(sys.argv) > 2:
    from PIL import ImageChops
    web = sys.argv[2]; clear = lambda: Image.new('RGBA', (W, H))
    def save(im, name): im.resize((960, 540), Image.LANCZOS).save(f'{web}/tv-{name}.webp', quality=88, method=5)
    def lay(name, *ridges):
        im = clear(); d = ImageDraw.Draw(im); [ridge(d, *r) for r in ridges]; save(im, name); return im
    im = grad([(0, (18, 20, 74)), (.45, (92, 58, 168)), (.72, (255, 128, 120)), (1, (255, 190, 120))]); glow(im, 1240, 640, 260, (255, 226, 170), 255); ImageDraw.Draw(im).ellipse((1130, 530, 1350, 750), fill=(255, 238, 200)); save(im, 'game0')
    lay('game1', (760, 190, (92, 60, 150), 3)); lay('game2', (850, 150, (52, 38, 112), 8)); im = clear(); d = ImageDraw.Draw(im); ridge(d, 965, 110, (22, 22, 66), 5); x, y = 640, 838
    d.polygon([(x, y-70), (x-34, y+60), (x+30, y+60)], fill=(12, 12, 40)); d.ellipse((x-16, y-104, x+16, y-72), fill=(12, 12, 40)); d.line((x+26, y-96, x+40, y+44), fill=(60, 230, 255), width=7); save(im, 'game3')
    save(idle(), 'idle'); save(work(), 'work'); im = night(); save(im, 'night')
    im = movie(); d = ImageDraw.Draw(im)
    save(im, 'movie')
