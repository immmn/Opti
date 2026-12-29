# Розкладає рендери на шари для layers.js: корпус без світла, сила світла, місце в переливі, затінення для фарби.
# py -3.12 split.py <тека для layers.js і res.pkl> gpu,rad,fans,cpu,ram,board,small,shadows,water,laptop [../../../crates/opti-app/assets/pc/colors.bin]
# Програмі потрібні лише карти (вона малює типовий вигляд зі своїх шарів): довжина заголовка (u32), заголовок JSON, WebP підряд.
import os; os.environ['OPENBLAS_NUM_THREADS'] = '2'
import pickle, time
import json, math, sys, io, base64, numpy as np
from concurrent.futures import ThreadPoolExecutor
from PIL import Image, ImageDraw, ImageFilter, ImageFont
N = 'D:/opti-3d/out/new/'; OUT = sys.argv[1]; LAP = 'D:/opti-3d/laptop/layers/'; K = 52; SS = 3
P = {}
for j in ('parts', 'small', 'fans', 'shadow', 'mask', 'water'): P.update({k: v for k, v in json.load(open(N+j+'.json')).items() if not k.startswith('_t')})
iso = lambda x, y, z=0: ((x-y)*.70710678*K, ((x+y)*.40824829-z*.81649658)*K)
rgba = lambda n: np.asarray(Image.open(N+n+'.png').convert('RGBA')).astype(np.float32)
lin = lambda c: np.where(c <= .04045, c/12.92, ((c+.055)/1.055)**2.4)
srgb = lambda c: np.where(c <= .0031308, c*12.92, 1.055*np.maximum(c, 1e-9)**(1/2.4)-.055)
hexl = lambda h: lin(np.array([int(h[i:i+2], 16) for i in (0, 2, 4)])/255)
def blur(a, s): return np.asarray(Image.fromarray(a.astype(np.float32), 'F').filter(ImageFilter.GaussianBlur(s))) if s < .1 else fblur(a, s)
def fblur(a, s):
    # Гаусів розмив трьома прямокутними
    r = max(1, int(round(math.sqrt(s*s*12/3+1)))//2)
    for _ in range(3):
        for ax in (0, 1):
            p = np.pad(a, [(r+1, r) if i == ax else (0, 0) for i in (0, 1)], mode='edge'); c = np.cumsum(p, ax, dtype=np.float64)
            a = ((c[2*r+1:] - c[:-2*r-1]) if ax == 0 else (c[:, 2*r+1:] - c[:, :-2*r-1]))/(2*r+1)
    return a
class Faces:
    # Маляр: грані лягають одна на одну від дальніх до ближніх. tone 0 — не фарбувати; flip — світлі дрібниці стають темними
    def __init__(s, n): s.x, s.y, s.w, s.h = P[n]; s.l = []
    def mask(s, pts=None, circle=None):
        im = Image.new('L', (int(s.w)*SS, int(s.h)*SS)); d = ImageDraw.Draw(im); d.polygon([((X-s.x)*SS, (Y-s.y)*SS) for X, Y in pts], fill=255); return np.asarray(im.resize((int(s.w), int(s.h)), Image.BOX), np.float32)/255
    def add(s, m, tone, flip=0, g=.5): s.l.append((m, tone, flip, g))
    def poly(s, p3, tone, flip=0, g=.5): s.add(s.mask([iso(*q) for q in p3]), tone, flip, g)
    def prism(s, out, z, h, tone=1, tones=(.97, .78, .86), flip=0):
        n = len(out); ar = sum(out[i][0]*out[(i+1) % n][1]-out[(i+1) % n][0]*out[i][1] for i in range(n)); sg = 1 if ar > 0 else -1; sides = []
        for i in range(n):
            (x0, y0), (x1, y1) = out[i], out[(i+1) % n]; nx, ny = (y1-y0)*sg, -(x1-x0)*sg; L = math.hypot(nx, ny) or 1; nx, ny = nx/L, ny/L
            if nx+ny > 1e-6: t = (max(nx, 0)**2*tones[2]+max(ny, 0)**2*tones[1])/max(max(nx, 0)**2+max(ny, 0)**2, 1e-6); sides.append((x0+x1+y0+y1, [(x0, y0, z), (x1, y1, z), (x1, y1, z+h), (x0, y0, z+h)], t))
        for _, f, t in sorted(sides, key=lambda q: q[0]): s.poly(f, t*tone, flip)
        s.poly([(x, y, z+h) for x, y in out], tones[0]*tone, flip)
    def box(s, x, y, z, w, d, h, tone=1, flip=0, **k): s.prism([(x, y), (x+w, y), (x+w, y+d), (x, y+d)], z, h, tone, flip=flip, **k)
    def disc(s, x, y, z, r, tone, axis='z', n=72, flip=0):
        c = [(math.cos(a)*r, math.sin(a)*r) for a in [i*math.tau/n for i in range(n)]]; s.poly([(x+a, y+b, z) if axis == 'z' else (x+a, y, z+b) for a, b in c], tone, flip)
    def shade(s, l):
        # l — яскравість темного корпусу. Затінення = тон грані × дрібний рельєф із картинки
        E = np.zeros((int(s.h), int(s.w)), np.float32); own = np.full(E.shape, -1)
        ink = np.zeros(E.shape); l = l.copy()
        for i, (m, _, flip, _) in enumerate(s.l):
            if flip != 2: own[m > .5] = i; continue
            z = m > .5; med = np.median(l[z]); ink[z] = np.clip((l[z]/(med+.004)-1.5)/2, 0, 1); l[z] = np.where(ink[z] > 0, med, l[z])  # напис: під ним рівна грань
        eps = .006
        for i, (m, t, flip, g) in enumerate(s.l):
            on = own == i
            if not on.any(): continue
            if t == 0: E[on] = 0; continue
            ys, xs = np.where(on); a, b, c, d = max(ys.min()-30, 0), ys.max()+31, max(xs.min()-30, 0), xs.max()+31; M = on[a:b, c:d].astype(float); L = np.minimum(l[a:b, c:d], .5)
            mean = fblur(L*M, 12)/np.maximum(fblur(M, 12), 1e-3); mean = np.full(L.shape, np.median(L[M > 0])) if flip and M.sum() < 9000 else mean; far = (L*M).sum()/M.sum(); r = (L+eps)/(mean+eps)
            if flip: r = np.where(r > 1.25, (1/r)**1.3, np.minimum(r, 1.05))
            v = t*np.clip(r**g, .3, 1.07)*np.clip(((mean+eps)/(far+eps))**.12, .8, 1.06); E[a:b, c:d] = np.where(M > 0, v, E[a:b, c:d])
        return np.clip(E*(1-.62*ink), 0, 1)
# Перелив: частка t → колір. Як у рендері: блакитний → синій → фіолетовий → рожевий
def ramp(stops, n=64):
    c = np.array([hexl(h) for h in stops]); t = np.linspace(0, len(c)-1, n); i = np.minimum(t.astype(int), len(c)-2); f = (t-i)[:, None]; r = c[i]*(1-f)+c[i+1]*f; return r/r.max(1, keepdims=True)
def fit(px, R, zone, soft):
    # px — лінійний колір. Для кожної точки: сила світла s, місце t і біла решта w
    s = np.zeros(px.shape[:2]); t = np.full(px.shape[:2], .5); idx = np.where((zone > 0) & ((px.max(2)-px.min(2)) > .004)); p = px[idx]; best = np.full(len(p), 1e9); bs = np.zeros(len(p)); bt = np.zeros(len(p))
    for i, c in enumerate(R):
        # найбільше s, за якого решта ще сіра: s·c + w
        cc = c-c.mean(); pc = p-p.mean(1, keepdims=True); q = np.clip((pc@cc)/(cc@cc), 0, None); q = np.where(zone[idx] > .5, np.minimum(q, p.max(1)*1.05), np.minimum(q, p.max(1))); e = ((pc-q[:, None]*cc)**2).sum(1); b = e < best; best[b], bs[b], bt[b] = e[b], q[b], i/(len(R)-1)
    k = np.clip((bs-soft*(1-zone[idx]))/np.maximum(bs, 1e-6), 0, 1); s[idx] = np.clip(bs*k, 0, 1); t[idx] = bt; return s, t
def tile(a): return Image.fromarray(np.clip(a*255+.5, 0, 255).astype(np.uint8))
def smooth(t, s, r=2.5):
    # Де світла нема, t підтягуємо із сусідів — тоді картинка стискається й не дає облямівок
    w = s+1e-5; out = t.copy(); a, b = t*w, w
    for q in (r, 12, 40): a2, b2 = fblur(t*w, q), fblur(w, q); out = np.where(s > .02, out, np.where(b2 > 1e-4, a2/np.maximum(b2, 1e-9), .5)) if q == r else np.where((s <= .02) & (fblur(w, r) < 2e-3), a2/np.maximum(b2, 1e-9), out)
    return out
RES = {}
def webp(im, q): f = io.BytesIO(); im.save(f, 'WEBP', quality=q, alpha_quality=88, method=6); return f.getvalue()
def save(name, box, base, A, s, t, E, q=82, aq=80, clip=None):
    # base — лінійний RGB без світла
    if clip is not None: A = A*clip
    ys, xs = np.where(A > .01); a, b, c, d = ys.min(), ys.max()+1, xs.min(), xs.max()+1; cut = lambda m: m[a:b, c:d]
    im = np.dstack([srgb(np.clip(cut(base), 0, 1)), cut(A)]); im = Image.fromarray(np.clip(im*255+.5, 0, 255).astype(np.uint8), 'RGBA'); kinds = ''; tiles = []
    for k, m in (('s', None if s is None else np.sqrt(np.clip(s, 0, 1))), ('t', t if s is not None else None), ('e', E)):
        if m is not None and (k != 's' or m.max() > .02): kinds += k; tiles.append(np.asarray(tile(cut(m*(A > .004) if k != 't' else m))))
    RES[name] = dict(x=box[0]+int(c), y=box[1]+int(a), w=int(d-c), h=int(b-a), k=kinds, base=webp(im, q), aux=webp(Image.fromarray(np.vstack(tiles)), aq) if tiles else b'')
AUR = ramp(('38e6ff', '3f8bff', '8a45ff', 'ff3cc0'), 25)
for k in P:
    if not k.startswith('_') or k == '_mask_board': P[k] = [*P[k][:2], *Image.open(N+k+'.png').size]
pick = lambda R, t: R[np.round(t*(len(R)-1)).astype(int)]
def reject(px, s, t, R, lim=.4):
    c = pick(R, t); cc = c-c.mean(2, keepdims=True); pc = px-px.mean(2, keepdims=True); e = ((pc-s[..., None]*cc)**2).sum(2)/np.maximum((pc**2).sum(2), 1e-9); return np.where(e > lim, 0, s)
def run(n, F, zone, soft, name=None, R=None, aq=80, q=82, keep=1., clip=None, src=None, tmap=None, never=None):
    R = AUR if R is None else R; a = rgba(src or n)/255; A = a[..., 3]; px = lin(a[..., :3]).astype(np.float32); name = name or n
    if soft >= 1 and zone is None: s = t = np.zeros(A.shape); rest = px
    else:
        z = np.clip(zone, 0, 1); s, t = fit(px, R, np.maximum(z, 1e-3), soft); s = np.where(z > .5, s, reject(px, s, t, R)*np.where(s > .3, 1, np.clip((t-.36)/.12, 0, 1))); s = s if never is None else s*(1-never); rest = np.clip(px-s[..., None]*pick(R, t), 0, 1)
        lz = z[..., None]*np.clip((s-.03)/.08, 0, 1)[..., None]; g = (rest@np.array([.3, .5, .2]))[..., None]*np.array([.92, .98, 1.08]); rest = rest*(1-lz)+g*keep*lz; t = smooth(t, s)
    if tmap: t = tmap(t)
    E = F.shade(rest.mean(2)) if F else None; save(name, P[n], rest, A, s if s.max() > .02 else None, t, E, q, aq, clip); r = RES[name]; print(name, 's', s.max().round(2), len(r['base'])//1024, len(r['aux'])//1024, r['k'], round(time.time()-T0, 1), flush=True)
def ring(x, y, z, r, axis='z', n=90): return [iso(x+math.cos(a)*r, y+math.sin(a)*r, z) if axis == 'z' else iso(x+math.cos(a)*r, y, z+math.sin(a)*r) for a in [i*math.tau/n for i in range(n)]]
blank = lambda F: np.zeros((int(F.h), int(F.w)), np.float32)
def gpu():
    F = Faces('gpu'); X, Y, W, D, Z = .7, 10.5, 14.8, 5.6, .95; r = 2.12; T = Z+2.0; cs = [(X+2.72+i*4.62, Y+D/2) for i in range(3)]
    F.box(X+.05, Y+.1, Z-.2, W-.1, D-.2, .16, .8)
    F.box(X+.3, Y+D-.24, Z+.15, 3.7, .22, 1.3); F.box(X+10.8, Y+D-.24, Z+.15, W-.85-10.8, .22, 1.3); F.box(X+4.0, Y+D-.2, Z+.95, 6.8, .16, .5, .9)
    F.prism([(X+W-1.0, Y+D-.3), (X+W-1.0, Y+D-.02), (X+W-.88, Y+D-.02), (X+W-.02, Y+D-.88), (X+W-.02, Y+D-1.0), (X+W-.3, Y+D-1.0)], Z+.15, 1.3); F.box(X+W-.2, Y+.9, Z+.15, .2, D-1.8, 1.3)
    for k in range(6): F.box(X+W-.05, Y+1.3+k*.5, Z+.4, .08, .26, .8, 0)
    F.poly([(X+1.4, Y+D, Z+.48), (X+2.8, Y+D, Z+.48), (X+2.8, Y+D, Z+1.02), (X+1.4, Y+D, Z+1.02)], .78, 2)
    F.prism([(X, Y+.45), (X+.45, Y), (X+W-.9, Y), (X+W, Y+.9), (X+W, Y+D-.9), (X+W-.9, Y+D), (X+.45, Y+D), (X, Y+D-.45)], Z+1.3, .7); zone = blank(F)
    for s in (1, -1):
        q = lambda x, y, z=T+.05: (X+W/2+s*(x-W/2), Y+D/2+s*(y-D/2), z)
        F.poly([q(*v) for v in ((.35, .55), (.6, .3), (4.6, .3), (4.1, .95), (3.6, .62), (1.8, .62), (.75, 1.35), (.35, 1.9))], 0)
        F.poly([q(*v) for v in ((W-.5, .75), (W-.75, .5), (W-1.55, .5), (W-.5, 1.55))] if s > 0 else [q(*v) for v in ((W-.35, .35), (W-1.25, .35), (W-.35, 1.25))], 0)
        zone = np.maximum(zone, F.mask([iso(*q(x, y, T+.06)) for x, y in ((.72, .36), (4.45, .36), (4.25, .64), (.66, .64))]))
    for x, y in cs: F.disc(x, y, T+.05, r+.3, 0); zone = np.maximum(zone, F.mask(ring(x, y, T+.09, r+.31))-F.mask(ring(x, y, T+.09, r+.08)))
    for x in (X+5.03, X+9.65):
        for y in (Y+D/2-2.1, Y+D/2+2.1): F.disc(x, y, T+.03, .3, 0)
    run('gpu', F, zone, .5, keep=.55, aq=84)
    m = F.mask([iso(*p) for p in ((4.94, 16.1, 1.95), (11.26, 16.1, 1.95), (11.26, 16.1, 2.35), (11.26, 16.0, 2.35), (4.94, 16.0, 2.35))]); run('gpu_on', None, m, .5, 'gpu_bar', clip=m, keep=.8)
def circle(n, k):
    x, y, w, h = P[n]; Yy, Xx = np.mgrid[0:int(h), 0:int(w)]; Xx = (Xx+.5+x)/K; Yy = (Yy+.5+y)/K
    if k == 'gpu': z, r = 2.95, 2.13; cx, cy = .7+2.72+4.62, 13.3; u, v = Xx/.70710678, (Yy+z*.81649658)/.40824829; dx, dy = (u+v)/2-cx, (v-u)/2-cy
    else: yy, r = -.86, 2.5; xx = Xx/.70710678+yy; dx, dy = xx-11, ((xx+yy)*.40824829-Yy)/.81649658-2.9
    return np.clip((r-np.hypot(dx, dy))*K+.5, 0, 1)
def rad():
    F = Faces('rad'); RX, RY, L, H, z0 = 2.75, -2.95, 16.5, 5.6, .1; zone = blank(F); yf = -.85; e = RX+L; f = RY+.96
    F.box(RX, RY, z0+H-.3, L, .95, .3); F.box(RX-.5, RY, z0, .55, .95, H); F.box(RX+L-.05, RY, z0, .95, .95, H)
    F.poly([(e, f, 4.55), (e+.84, f, 4.55), (e+.84, f, 5.05), (e, f, 5.05)], .78, 2); F.poly([(e+.1, f, 2.88), (e+.74, f, 2.88), (e+.74, f, 3.92), (e+.1, f, 3.92)], 0)
    for i in range(3):
        X = RX+2.75+i*5.5; Z = z0+H/2; fr = lambda y, d, t: F.box(X-2.7, y, Z-2.7, 5.4, d, 5.4, t)
        fr(yf-1.15, .2, .95); F.box(X-1.9, yf-.95, Z+2.35, 3.8, .75, .3, .72); F.box(X+2.15, yf-.95, Z-1.9, .45, .75, 3.8, .6); fr(yf-.2, .2, 1)
        for a in (-1, 1):
            for b in (-1, 1): F.disc(X+a*2.34, yf+.01, Z+b*2.34, .24, 0, 'y')
        F.disc(X, yf, Z, 2.5, 0, 'y'); zone = np.maximum(zone, F.mask(ring(X, yf, Z, 2.5, 'y')))
        st = [(X-1.8, yf+.03, Z+2.63), (X+2.05, yf+.03, Z+2.63), (X+1.68, yf+.03, Z+2.25), (X-1.43, yf+.03, Z+2.25)]; F.poly(st, 0); zone = np.maximum(zone, F.mask([iso(*q) for q in st]))
    for k in range(2):
        for y in (0, .15, .3, .45): F.disc(e+.45, f+y, 1.0+k*.85, .37, 0, 'y')
    run('rad', F, zone, .012, keep=.4)
def fans():
    for n in [f'fan_rad_{j}{i}' for j in 'bs' for i in range(8)]: run(n, None, np.ones((int(P[n][3]), int(P[n][2]))), 0, q=68, aq=70, keep=.4, clip=circle(n, 'rad'))
    for i in range(8): n = f'fan_gpu_b{i}'; run(n, None, None, 1, q=66, clip=circle(n, 'gpu'))
def cpu():
    F = Faces('cpu'); y0, y1 = 2.85, 8.15; pr = [(8.75, .9), (9.12, 1.2), (9.12, 1.67), (6.4, 4.01), (5.3, 4.01), (5.15, 3.85), (5.15, .9)]
    F.poly([(5.0, y0, 3.95), (6.38, y0, 3.99), (6.38, y1, 3.99), (5.0, y1, 3.95)], .96); F.poly([(6.38, y0, 3.99), (9.1, y0, 1.67), (9.1, y1, 1.67), (6.38, y1, 3.99)], .9); F.poly([(9.1, y0, 1.0), (9.1, y1, 1.0), (9.1, y1, 1.67), (9.1, y0, 1.67)], .8); F.poly([(x, y1, z) for x, z in pr], .72)
    o, a, b = (6.68, 7.875, 3.727), (6.68, 3.125, 3.727), (8.773, 7.875, 1.91); ex = lambda u, v: tuple(o[i]+(a[i]-o[i])*u+(b[i]-o[i])*v for i in range(3)); F.poly([ex(-.045, -.075), ex(1.045, -.075), ex(1.045, 1.075), ex(-.045, 1.075)], 0)
    run('cpu', F, blank(F), .02)
def water():
    # Вода у шлангах і колбі: силу світла й місце в переливі дають окремі рендери з чорною, білою й сірою водою (layers.py)
    sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), '../ui-variants/3d')); import waterline as L
    def light(n, top=False):
        a = rgba(n)/255; g = lambda k: lin(rgba(f'_{n}_{k}')[..., :3]/255).mean(2); lo, hi = g('0'), g('1'); s = np.clip(hi-lo, 0, 1); s = np.where(s > .02, s, 0); t = np.zeros(s.shape) if top else np.where(s > 0, np.clip((g('t')-lo)/np.maximum(s, 1e-3), 0, 1), .5); return a[..., 3], lin(a[..., :3]), s, t if top else smooth(t, s)
    def out(n, A, px, s, t, E=None, pale=0.): c = pick(AUR, t)*(1-pale)+pale; save(n, P[n], np.clip(px-s[..., None]*c, 0, 1), A, s, t, E, aq=84); r = RES[n]; print(n, 's', s.max().round(2), 't', t[s > .05].min().round(2), t[s > .05].max().round(2), len(r['aux'])//1024, r['k'])
    for k in (0, 1): out(f'tube{k}', *light(f'tube{k}'), pale=.28*k)
    P['tank'] = P['tank_wet']; b = P['tank'][:2]; A, px, s, t = light('tank_wet'); m, z = L.wet(b, s.shape), L.zone(b, s.shape); d = rgba('tank_dry')/255
    F = Faces('tank'); x, y = L.AT; c = lambda r: [(x+math.cos(i*math.tau/64)*r, y+math.sin(i*math.tau/64)*r) for i in range(64)]; e = 20.15
    def drum(z, h):  # круглий бік однією гранню, інакше видно смужки
        a = [math.radians(-45+i*6) for i in range(31)]; q = lambda v, zz: (x+math.cos(v)*(L.RAD+.14), y+math.sin(v)*(L.RAD+.14), zz); F.poly([q(v, z) for v in a]+[q(v, z+h) for v in a[::-1]], .84); F.disc(x, y, z+h, L.RAD+.14, .97)
    drum(.1, .72); F.disc(x, y, .83, L.RAD+.07, 0); F.box(e, y-.3, L.TOP+.12, .5, .6, .36, .9); drum(L.TOP+.04, .6); F.disc(x, y, L.TOP+.72, .56, .92, flip=2)
    q = L.RAD*.7071; glass = F.mask([iso(x-q, y+q, .95), iso(x-q, y+q, 4.9), iso(x+q, y-q, 4.9), iso(x+q, y-q, .95)])
    F.add(np.minimum(glass, 1-F.mask([iso(*q, L.TOP+.04) for q in c(L.RAD+.14)])), 0); rest = np.clip(px-s[..., None]*pick(AUR, t), 0, 1)*m[..., None]+lin(d[..., :3])*(1-m[..., None])
    al = A*m+d[..., 3]*(1-m); save('tank', P['tank'], rest, al, s*m, t, F.shade(rest.mean(2)), aq=84); print('tank', RES['tank']['k'], len(RES['tank']['aux'])//1024)
    out('tank_wet', A*z, px, s, t); A, px, s, t = light('tank_top', True); out('tank_top', A*z, px, s, t, pale=.345)
def ram():
    F = Faces('ram'); X, y0, z0 = 12.45, 1.35, .78; L = 7.5; pt = lambda dx, *p: [(X+dx, y0+a, z0+b) for a, b in p]
    F.add(blank(F)+1, .8); F.poly([(X-.2, y0-.2, .2), (X+.5, y0-.2, .2), (X+.5, y0+L+.3, .2), (X+.5, y0+L+.3, z0), (X+.45, y0-.2, z0), (X-.2, y0-.2, z0)], 0); F.poly(pt(.42, (0, 0), (L, 0), (L, .34), (0, .34)), 0)
    F.poly(pt(.425, (L, 1.06), (L, 1.46), (4.6, 1.46), (3.9, 1.72), (3.1, 2.05), (.55, 2.05), (0, 1.55), (0, .5), (2.2, 1.06)), .88, g=0)
    F.poly(pt(.44, (5.5, .5), (6.35, .5), (6.35, .92), (5.5, .92)), 0); F.poly(pt(.42, (5.3, 1.6), (6.2, 1.6), (6.2, 1.9), (5.3, 1.9)), .8, 2)
    on = np.abs(rgba('ram')-rgba('ram_on')).sum(2); m = (np.clip((on-14)/30, 0, 1)*(F.mask([iso(*q) for q in pt(.3, (L+.1, 1.7), (L+.1, 2.6), (3.0, 2.7), (2.9, 1.85))]) > .3)).astype(np.float32); F.add(m, 0)
    q = pt(.42, (2.75, .38), (4.75, .38), (4.75, 1.04), (2.75, 1.04)); F.poly(q, .8, 2); run('ram', F, F.mask([iso(*v) for v in q]), .5, keep=.5); run('ram_on', None, m, .5, 'ram_bar', clip=m, keep=.8)
def board():
    F = Faces('board'); x0, y0, w, h = P['_mask_board']; mk = np.asarray(Image.open(N+'_mask_board.png').convert('L'), np.float32)/255; dx, dy = int(F.x-x0), int(F.y-y0); m = mk[dy:dy+int(F.h), dx:dx+int(F.w)]
    F.poly([(0, 17, -.3), (20.4, 17, -.3), (20.4, 17, 0), (0, 17, 0)], .7); F.poly([(20.4, 0, -.3), (20.4, 17, -.3), (20.4, 17, 0), (20.4, 0, 0)], .8); F.add(m, .94, 1, .32); F.box(3.9, .55, 0, 7.15, 1.4, .75, .95)
    for i in range(9): x = 4.0+i*.8; F.prism([(x+.42, .5), (x+1.02, .5), (x+.6, 2.05), (x, 2.05)], .7, .55, .92 if i % 3 else 1, flip=int(i == 7))
    for i in range(8): F.box(4.35+i*.66, 2.2, 0, .54, .5, .42, 0)
    F.prism([(-.2, 1.3), (2.7, 1.3), (3.45, 2.3), (3.45, 7.2), (2.9, 9.4), (-.2, 9.4)], 0, 1.75); F.prism([(.05, 1.6), (2.45, 1.6), (3.05, 2.45), (3.05, 7.05), (2.6, 9.1), (.05, 9.1)], 1.7, .38)
    gl = [(.3, 4.3, 2.11), (2.75, 3.4, 2.11), (2.75, 6.6, 2.11), (2.35, 8.7, 2.11), (.3, 8.7, 2.11)]; F.poly(gl, 0)
    F.prism([(12.0, 11.3), (14.6, 11.3), (15.2, 11.9), (15.2, 15.2), (12.6, 15.2), (12.0, 14.6)], 0, .5); F.prism([(12.2, 11.5), (14.5, 11.5), (15.0, 12.0), (15.0, 15.0), (12.7, 15.0), (12.2, 14.5)], .47, .12, flip=1)
    row = [(12.3, 14.15, .6), (13.9, 14.15, .6), (13.9, 14.35, .6), (12.3, 14.35, .6)]; F.poly(row, 0); zone = np.maximum(F.mask([iso(*q) for q in gl]), F.mask([iso(*q) for q in row]))
    Yy, Xx = np.mgrid[0:int(F.h), 0:int(F.w)]; u, v = (Xx+.5+F.x)/K/.70710678, (Yy+.5+F.y)/K/.40824829; spill = (u+v)/2 > 7.6+.35*(v-u)/2
    # 0–0,46 — підсвітка самої плати, 0,54–1 — відблиск вентиляторів
    run('board', F, zone, .010, keep=.6, never=F.mask(ring(16.75, .55, .25, .36)), tmap=lambda t: np.where(spill & (t > .22), .54+t*.46, t*.46))
def small():
    for n in ('rail0', 'rail1', 'gpu_post', 'latch0_0_0', 'latch0_1_0', 'gpu_latch_0', 'bolt0'): run(n, None, None, 1, q=78)
    F = Faces('nvme'); run('nvme', None, F.mask([iso(x, y, .8) for x, y in ((17.0, 11.3), (17.42, 11.3), (17.42, 12.9), (17.0, 12.9))]), .5)
def shadows():
    g = lambda n: np.asarray(Image.open(N+n+'.png').convert('RGB'), np.float32).mean(2)+1; FL, PL = g('_floor'), g('_plate'); x, y = P['_floor'][:2]
    def al(n, by=(0, 0)): a = np.clip((1-np.clip(g(n)/(FL if n == '_sh_board' else PL), 0, 1)-.03)*1.03, 0, .8); dx, dy = (int(round(v/2)) for v in iso(*by)); return np.roll(a, (dy, dx), (0, 1))
    def put(name, l):
        a = 1-np.prod([1-q for q in l], 0); im = Image.new('RGBA', (a.shape[1], a.shape[0]), (13, 24, 48, 0)); im.putalpha(Image.fromarray((a*255).astype('uint8')).filter(ImageFilter.GaussianBlur(.8))); im = im.resize((im.width//2, im.height//2), Image.LANCZOS)
        b = im.getchannel('A').point(lambda v: 255 if v > 2 else 0).getbbox(); im = im.crop(b); RES[name] = dict(x=int(x+b[0]*4), y=int(y+b[1]*4), w=im.width, h=im.height, sc=4, k='', base=webp(im, 60), aux=b''); print(name, len(RES[name]['base'])//1024)
    put('sh_board', [al('_sh_board')*.75]); put('sh_parts', [al('_sh_cpu')*.85, al('_sh_ram', (1, 0))*.85, al('_sh_ram', (3, 0))*.85, al('_sh_gpu')*.85, al('_sh_nvme')*.85, al('_sh_nvme', (2, 0))*.85])
def laptop():
    # Ноутбук: усі карти точні, їх дають окремі рендери (що означає кожен — у laplayers.py). У макет він не йде
    global P, N; keep = P, N; N = LAP; P = {}
    for j in ('ground', 'parts'): P.update(json.load(open(N+j+'.json')))
    raw = lambda n: rgba(n)[..., :3]/255; light = lambda n: lin(raw(n)).mean(2)
    for n in ('lap', 'lcool', 'lram', 'lnvme', 'lbat', 'lcool_on', 'lram_on', 'lbat_on'):
        a = rgba(n)/255; A = a[..., 3]; off = light(f'_{n}_d'); s = np.clip(light(f'_{n}_l')-off, 0, 1); s = np.where(s > .01, s, 0); t = smooth(np.where(s > 0, np.clip((light(f'_{n}_t')-off)/np.maximum(s, 1e-3), 0, 1), .5), s)
        E = None if n == 'lnvme' or n.endswith('_on') else np.clip(light(f'_{n}_1')-light(f'_{n}_0'), 0, 1)**(1/2.2)*np.clip(raw(f'_{n}_m').mean(2), 0, 1)
        if n.startswith('lcool'):  # 0–0,46 — половина процесора, 0,54–1 — відеокарти
            x, y = P[n][:2]; Yy, Xx = np.mgrid[0:s.shape[0], 0:s.shape[1]]; right = ((Xx+.5+x)/K/.70710678+((Yy+.5+y)/K+.57*.81649658)/.40824829)/2 > 10.3; t = np.where(right, .54+t*.46, t*.46)
        clip = np.asarray(Image.fromarray(((np.abs(rgba(n)-rgba(n[:-3])).sum(2) > 12)*255).astype('uint8')).filter(ImageFilter.MaxFilter(5)), float)/255 if n.endswith('_on') else None
        if clip is not None: y, x = np.where(clip*s > .2); far = clip.copy(); clip[:] = 0; k = np.s_[y.min()-2:y.max()+3, x.min()-2:x.max()+3]; clip[k] = far[k]  # лише сама смуга, як у bake.py
        save(n, P[n], lin(a[..., :3]), A, s if s.max() > .1 else None, t, E, clip=clip); r = RES[n]; print(n, 's', s.max().round(2), len(r['aux'])//1024, r['k'], flush=True)
    P, N = keep
T0 = time.time(); pk = OUT+'/res.pkl'; old = pickle.load(open(pk, 'rb')) if os.path.exists(pk) else {}
for f in sys.argv[2].split(','): globals()[f]()
old.update(RES); pickle.dump(old, open(pk, 'wb')); u = lambda b: 'data:image/webp;base64,'+base64.b64encode(b).decode() if b else ''
js = '// Шари моделі для макета: рендери з D:/opti-3d/out/new, розкладені на корпус (b) і підсвітку з затіненням (a).\nconst LAYERS = '+json.dumps({n: dict({k: v for k, v in r.items() if k not in ('base', 'aux')}, b=u(r['base']), a=u(r['aux'])) for n, r in old.items() if n[0] != 'l' or n[:5] == 'latch'}, separators=(',', ':'))+';\n'
open(OUT+'/layers.js', 'w', encoding='utf-8').write(js); print('js', len(js)//1024, 'КБ', len(old), round(time.time()-T0, 1), 'с')
if len(sys.argv) > 3:
    head, blob = {}, b''
    for n, r in sorted(old.items()):
        if 's' in r['k'] or 'e' in r['k']: head[n.replace('_bar', '_on')] = dict(at=[int(r[k]) for k in 'xywh'], maps=r['k'], data=[len(blob), len(r['aux'])]); blob += r['aux']
    head = json.dumps(head, separators=(',', ':')).encode(); open(sys.argv[3], 'wb').write(len(head).to_bytes(4, 'little')+head+blob); print('colors.bin', len(blob)//1024, 'КБ')
