# pack.py <тека рендерів> — речі в img/: зменшені, з готовою тінню (у програмі вона теж уже в картинці)
import sys, os; from PIL import Image, ImageFilter
src, img = sys.argv[1], os.path.dirname(os.path.abspath(__file__))+'/img'
def shade(i, pad, drop, blur, a):
    s = Image.new('RGBA', (i.width+2*pad, i.height+2*pad)); s.paste(i, (pad, pad)); m = Image.new('L', s.size); m.paste(i.getchannel('A'), (pad, pad+drop)); m = m.filter(ImageFilter.GaussianBlur(blur)).point(lambda v: round(v*a)); d = Image.new('RGBA', s.size, (8, 20, 36, 0)); d.putalpha(m); return Image.alpha_composite(d, s)
for n, (w, sh) in dict(ssd=(1500, 1), hdd=(760, 1), arm=(940, 0), shred=(1000, 1), strips=(800, 0), scale=(840, 1), pan=(840, 0), weight=(200, 0), slab=(1000, 1)).items():
    i = Image.open(f'{src}/{n}.png').convert('RGBA'); i = i.resize((w, round(w*i.height/i.width)), Image.LANCZOS)
    if sh: i = shade(i, 60, 22, 20, .42)
    i.save(f'{img}/{n}.webp', quality=88, alpha_quality=92, method=6); print(n, i.size, os.path.getsize(f'{img}/{n}.webp'))
