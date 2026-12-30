# app_assets.py <тека рендерів> — прилади для програми: crates/opti-app/assets/dial/*.webp, тінь уже під ними.
# Одиниця на екрані: ручка 266 px на 21 одиницю моделі, капсула 14,4 px на одиницю. Поле під тінь — у `dial/art.rs`.
import sys, os; from PIL import Image, ImageFilter
src = sys.argv[1]; out = os.path.join(os.path.dirname(os.path.abspath(__file__)), '../../../crates/opti-app/assets/dial'); os.makedirs(out, exist_ok=True)
def shaded(i, px, pad, drop, blur, alpha):   # pad, drop і blur — у пікселях макета, px — пікселів рендера в одному
    p = round(pad*px); s = Image.new('RGBA', (i.width+2*p, i.height+2*p)); s.paste(i, (p, p)); a = Image.new('L', s.size); a.paste(i.getchannel('A'), (p, p+round(drop*px)))
    a = a.filter(ImageFilter.GaussianBlur(blur*px)).point(lambda v: round(v*alpha)); d = Image.new('RGBA', s.size, (11, 35, 56, 0)); d.putalpha(a); return Image.alpha_composite(d, s)
k = Image.open(f'{src}/knob.png').convert('RGBA'); px = k.width/266; shaded(k, px, 50, 20, 11, .42).save(f'{out}/knob.webp', quality=88, alpha_quality=92, method=6)
b, f = (Image.open(f'{src}/cell{n}.png').convert('RGBA') for n in 'bf'); px = b.width/(10.4*14.4)
shaded(b, px, 44, 16, 10, .38).save(f'{out}/cellb.webp', quality=88, alpha_quality=92, method=6); f.save(f'{out}/cellf.webp', quality=88, alpha_quality=92, method=6)
for n in ('collar', 'port'):   # немає рендера — лишається той, що є
    if os.path.exists(f'{src}/{n}.png'): Image.open(f'{src}/{n}.png').save(f'{out}/{n}.webp', quality=90, alpha_quality=94, method=6)
