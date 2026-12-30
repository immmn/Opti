# pack.py <тека рендерів> — прилади в img/: поодинокі картинки й аркуші кадрів, розміри кадрів — у img/frames.js
import sys, os, json, glob; from PIL import Image
src, img = sys.argv[1], os.path.dirname(os.path.abspath(__file__))+'/img'; F = {}
for n, w in dict(knob=600, collar=84, plate=522, flange=472, capsule=140, tank=296, dock=304).items():
    i = Image.open(f'{src}/{n}.png'); i.resize((w, round(w*i.height/i.width)), Image.LANCZOS).save(f'{img}/{n}.webp', quality=88, alpha_quality=92, method=6)
for n, w, cols in (('lever', 364, 11), ('valve', 470, 6), ('wheel', 552, 2), ('drum', 598, 4)):
    f = [Image.open(p) for p in sorted(glob.glob(f'{src}/{n}-*.png'))]; h = round(w*f[0].height/f[0].width); s = Image.new('RGBA', (w*cols, h*-(-len(f)//cols)))
    for k, i in enumerate(f): s.paste(i.resize((w, h), Image.LANCZOS), (k % cols*w, k//cols*h))
    s.save(f'{img}/{n}.webp', quality=84, alpha_quality=88, method=6); F[n] = dict(w=w, h=h, cols=cols)
open(f'{img}/frames.js', 'w', newline='\n').write('const FRAMES='+json.dumps(F)+';\n')
