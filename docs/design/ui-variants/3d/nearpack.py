# Крупний план для екрана завантаження: рендер near.py + тінь на підлозі, тло прозоре. Вісім смуг WebP одна під
# одною, щоб програма розпаковувала їх паралельно: вісім пар довжин (u32) — кадр і карти, — тоді самі смуги.
# Карти вдвічі менші, одна під одною: корінь сили світла чотирьох частин, місце в переливі, затінення корпусу, чий корпус (чотири).
# py -3.12 nearpack.py <тека near.py> <тека near.py з MAPS=1> ../../../../crates/opti-app/assets/pc/near.bin
import sys, io, struct, numpy as np
from PIL import Image, ImageDraw
d, maps, out = sys.argv[1:]; im = Image.open(f'{d}/near.png').convert('RGBA'); gray = lambda n: np.asarray(Image.open(f'{d}/{n}.png').convert('RGB'), float).mean(2)+1
sh = np.clip((1-np.clip(gray('shade')/gray('floor'), 0, 1)-.03)*1.03, 0, .8)  # як тіні в bake.py
sh = np.asarray(Image.fromarray((sh*255).astype(np.uint8)).resize(im.size, Image.BICUBIC), float)/255; a = np.asarray(im, float)/255; al = a[..., 3]; full = al+sh*(1-al)
col = (a[..., :3]*al[..., None]+np.array((13, 24, 48))/255*(sh*(1-al))[..., None])/np.maximum(full, 1e-4)[..., None]
im = Image.fromarray((np.dstack([col, full])*255+.5).astype(np.uint8), 'RGBA'); w, h = im.size; w, tall = w//4*4, h//32*4  # кратне чотирьом: програма двічі зменшує вдвічі
top = (h-tall*8)//2//2*2
lin = lambda c: np.where(c <= .04045, c/12.92, ((c+.055)/1.055)**2.4); read = lambda n: np.asarray(Image.open(f'{maps}/{n}.png').convert('RGBA'), float)/255
base = lin(read('base')[..., :3]).mean(2); S, N = [], 0
for p in ('cooler', 'gpu', 'ram', 'board'):
    lit, run = (lin(read(f'{p}_{k}')[..., :3]).mean(2)-base for k in 'wt'); l = np.clip(lit, 0, 1); l = np.where(l > .012, l, 0); S.append(l); N = N+np.clip(run, 0, 1)*(l > 0)
full = sum(S); T = np.where(full > .012, np.clip(N/np.maximum(full, 1e-3), 0, 1), .5)
E = np.clip(lin(read('white')[..., :3]).mean(2)/.9, 0, 1)**(1/2.2)
M = [read('body0')[..., i] for i in range(3)]+[read('body1')[..., 0]]; M = [np.clip((m-.3)/.45, 0, 1) for m in M]
# Рамка навколо екрана помпи лишається темною
iso = lambda x, y, z: ((x-y)*.70710678, (x+y)*.40824829-z*.81649658); o, a, b = (6.68, 7.875, 3.727), (6.68, 3.125, 3.727), (8.773, 7.875, 1.91); mh, mw = E.shape; k = mw/13; c = iso(7.625, 5.5, 2.7)
q = [iso(*(o[i]+(a[i]-o[i])*u+(b[i]-o[i])*v for i in range(3))) for u, v in ((-.045, -.075), (1.045, -.075), (1.045, 1.075), (-.045, 1.075))]; z = Image.new('L', (mw, mh)); ImageDraw.Draw(z).polygon([((x-c[0])*k+mw/2, (y-c[1])*k+mh/2) for x, y in q], fill=255); M[0] = M[0]*(np.asarray(z) == 0)
tiles = [np.sqrt(v) for v in S]+[T, E]+M; parts = []; tiny = 0
for i in range(8):
    y = top+i*tall; b = io.BytesIO(); im.crop((0, y, w, y+tall)).save(b, 'WEBP', quality=82, alpha_quality=80, method=6); parts.append(b.getvalue())
    cut = np.vstack([v[y//2:(y+tall)//2, :w//2] for v in tiles]); b = io.BytesIO(); Image.fromarray((cut*255+.5).astype(np.uint8)).save(b, 'WEBP', quality=72, method=6); parts.append(b.getvalue()); tiny += len(parts[-1])
open(out, 'wb').write(struct.pack('<16I', *map(len, parts))+b''.join(parts)); print(w, tall*8, sum(map(len, parts))//1024, 'КБ, з них карти', tiny//1024)
