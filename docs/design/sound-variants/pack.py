# pack.py <тека рендерів> — картинки в img/; на платівку лягає клин світла, яким справжній вініл відбиває лампу
import sys, os, math; from PIL import Image, ImageChops
src, img = sys.argv[1], os.path.dirname(os.path.abspath(__file__))+'/img'; os.makedirs(img, exist_ok=True)
def save(i, n, w, q=88): i.resize((w, round(w*i.height/i.width)), Image.LANCZOS).save(f'{img}/{n}.webp', quality=q, alpha_quality=92, method=6)
r = Image.open(f'{src}/record.png').convert('RGBA'); N = 540; m = Image.new('L', (N, N)); u = N/21.6; px = m.load()
for y in range(N):
    for x in range(N):
        dx, dy = x+.5-N/2, y+.5-N/2; d = math.hypot(dx, dy)/u
        if 3.62 < d < 9.95: a = math.atan2(dy, dx); w = sum(math.exp(-((((a-c+math.pi) % (2*math.pi))-math.pi)/s)**2)*k for c, s, k in ((-2.25, .34, .30), (.89, .34, .22), (-.62, .16, .10), (2.52, .16, .10))); px[x, y] = round(255*w*(.82+.18*math.sin(d*23)))
m = m.resize(r.size, Image.BICUBIC); lit = Image.new('RGBA', r.size, (226, 236, 255, 0)); lit.putalpha(ImageChops.multiply(m, r.getchannel('A'))); save(Image.alpha_composite(r, lit), 'record', 1040)
a = Image.open(f'{src}/arm.png').convert('RGBA'); k = a.width/28; a.crop([round((14+x)*k) for x in (-3, -4, 3, 14)]).save(f'{img}/arm.webp', quality=90, alpha_quality=94, method=6)   # вісь — у (3, 4) одиниці від кута
for n, w in dict(cap=92, deskk=1400, deskw=1400, low=600, mid=440, high=320).items(): save(Image.open(f'{src}/{n}.png').convert('RGBA'), n, w)
