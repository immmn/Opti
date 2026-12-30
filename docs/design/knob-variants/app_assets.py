# app_assets.py <тека рендерів> — ручка для програми: crates/opti-app/assets/dial/knob.webp, тінь уже під нею.
# Одиниця на екрані: ручка 266 px на 21 одиницю моделі. Поле під тінь — у `dial/art.rs`. Капсулу, муфти й штуцери
# (`devices.py`) показує лише макет.
import sys, os; from PIL import Image, ImageFilter
src = sys.argv[1]; out = os.path.join(os.path.dirname(os.path.abspath(__file__)), '../../../crates/opti-app/assets/dial'); os.makedirs(out, exist_ok=True)
def shaded(i, px, pad, drop, blur, alpha):   # pad, drop і blur — у пікселях макета, px — пікселів рендера в одному
    p = round(pad*px); s = Image.new('RGBA', (i.width+2*p, i.height+2*p)); s.paste(i, (p, p)); a = Image.new('L', s.size); a.paste(i.getchannel('A'), (p, p+round(drop*px)))
    a = a.filter(ImageFilter.GaussianBlur(blur*px)).point(lambda v: round(v*alpha)); d = Image.new('RGBA', s.size, (11, 35, 56, 0)); d.putalpha(a); return Image.alpha_composite(d, s)
k = Image.open(f'{src}/knob.png').convert('RGBA'); px = k.width/266; shaded(k, px, 50, 20, 11, .42).save(f'{out}/knob.webp', quality=88, alpha_quality=92, method=6)
