# pack.py <тека рендерів> [назви] — прилади в img/
import sys, os; from PIL import Image
src, img = sys.argv[1], os.path.dirname(os.path.abspath(__file__))+'/img'
for n, w in dict(knob=600, collar=84, capsule=140, dock=304, cellb=333, cellf=333).items():
    if sys.argv[2:] and n not in sys.argv[2:]: continue
    i = Image.open(f'{src}/{n}.png'); i.resize((w, round(w*i.height/i.width)), Image.LANCZOS).save(f'{img}/{n}.webp', quality=88, alpha_quality=92, method=6)
