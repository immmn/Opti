# Картинки для кімнати: py -3.12 look.py <кадр ока програми> <тека>  →  pump.png (екран помпи сторч), outside.png (краєвид за вікном)
import sys, random; from PIL import Image, ImageDraw, ImageFilter
eye, out = sys.argv[1:]; e = Image.open(eye).convert('RGB'); w, h = e.size; W, H = h, w; big = int(H*w/h)
c = e.resize((big, H)).crop(((big-W)//2, 0, (big-W)//2+W, H)).filter(ImageFilter.GaussianBlur(38)); q = e.resize((round(W*1.28), round(W*1.28*h/w)), Image.LANCZOS); m = Image.new('L', q.size, 0); g = q.height//5
ImageDraw.Draw(m).rectangle((0, g, q.width, q.height-g), fill=255); c.paste(q, ((W-q.width)//2, (H-q.height)//2), m.filter(ImageFilter.GaussianBlur(g//2.2))); c.rotate(-90, expand=True).save(f'{out}/pump.png')
random.seed(3); S = 900; p = Image.new('RGB', (S, S)); d = ImageDraw.Draw(p)
for y in range(S): k = y/S; d.line((0, y, S, y), fill=tuple(int(a+(b-a)*k) for a, b in zip((150, 196, 236), (236, 244, 250))))
for _ in range(16): x, y = random.randrange(S), random.randrange(60, 330); [d.ellipse((x+i*34, y+random.randrange(-14, 14), x+i*34+90, y+46), fill=(250, 252, 255)) for i in range(4)]
p = p.filter(ImageFilter.GaussianBlur(16)); d = ImageDraw.Draw(p)
for base, col, r in ((560, (190, 206, 216), 70), (650, (160, 178, 174), 60), (740, (128, 148, 134), 74)):
    for x in range(-40, S+60, 34): y, u = base+random.randrange(-38, 38), random.randrange(-9, 9); d.ellipse((x-r, y-r, x+r, y+r), fill=tuple(v+u for v in col))
    d.rectangle((0, base+20, S, S), fill=col)
p.filter(ImageFilter.GaussianBlur(11)).rotate(90).save(f'{out}/outside.png')
