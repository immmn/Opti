# Збирає рендери в легкі шари для макета: маски вентиляторів, тіні з різниці двох кадрів, обрізка, WebP.
import base64, math, json, sys, os, numpy as np
from PIL import Image, ImageDraw, ImageFilter
src, dst = sys.argv[1:3]; os.makedirs(dst, exist_ok=True); K = 52; total = 0; out = {}
def save(im, name, x, y, sc=1, q=86):
    global total
    a = im.getchannel('A').point(lambda v: 255 if v > 2 else 0).getbbox(); im = im.crop(a); p = f'{dst}/{name}.webp'; im.save(p, quality=q, alpha_quality=90, method=6); total += os.path.getsize(p)
    out[name] = [round(x+a[0]*sc), round(y+a[1]*sc), im.width*sc, im.height*sc]
KITS = dict(desk='board', lap='lap'); sys.path.insert(0, os.path.dirname(os.path.abspath(__file__))); import lanes
for t in ('day', 'night'):
    d = f'{src}/{t}/'; m = {}
    for j in ('base', 'sata', 'fancpu', 'fangpu', 'hdd', 'lap', 'lapfan'):
        if os.path.exists(d+j+'.json'): m |= json.load(open(d+j+'.json'))
    s = 'n_' if t == 'night' else ''
    for n, b in m.items():
        if n.startswith('_') or n.startswith('battery'): continue
        im = Image.open(d+n+'.png').convert('RGBA')
        if n.startswith('fan_'):
            cx, cy, r = m['_mask_'+n[4:7]]; k = 4; mk = Image.new('L', (im.width*k, im.height*k), 0); X, Y = (cx-b[0])*k, (cy-b[1])*k; ImageDraw.Draw(mk).ellipse((X-r*k, Y-r*k*.57735, X+r*k, Y+r*k*.57735), fill=255)
            mk = mk.resize(im.size, Image.LANCZOS); im.putalpha(Image.fromarray((np.asarray(mk, float)*np.asarray(im.getchannel('A'), float)/255).astype('uint8')))
        if n.startswith('hdd_arm'): # лише диск під голівкою
            mk = Image.new('L', im.size, 0); X, Y = (22.2+3.1-1.4-3.2)*.70710678*K-b[0], ((22.2+3.1+1.4+3.2)*.40824829-1.2*.81649658)*K-b[1]; r = 2.86*K; ImageDraw.Draw(mk).ellipse((X-r, Y-r*.57735, X+r, Y+r*.57735), fill=255); im.putalpha(mk.filter(ImageFilter.GaussianBlur(1)))
        save(im, s+n, b[0], b[1])
    for sh in [q for q in ('shadow', 'satash', 'lapsh') if os.path.exists(d+q+'.json')]:
        m = json.load(open(d+sh+'.json')); d2 = d+'lap/' if sh == 'lapsh' else d
        rd = lambda n: np.asarray(Image.open(d2+n+'.png').convert('RGB'), float).mean(2)+1
        A, F = rd('_plate'), rd('_floor')
        for n, b in m.items():
            if n.startswith('_sh_') and 'battery' not in n:
                al = 1-np.clip(rd(n)/(F if n in ('_sh_board', '_sh_lap') else A), 0, 1); al = np.clip((al-.03)*1.03, 0, .8); im = Image.new('RGBA', (al.shape[1], al.shape[0]), (18, 36, 70, 0)); im.putalpha(Image.fromarray((al*255).astype('uint8')).filter(ImageFilter.GaussianBlur(.8))); save(im, n[1:], b[0], b[1], 2, 70)
# Де доріжку видно: дивимося в маску плати кожні 0.1 одиниці
LN = {}
for kit, base in KITS.items():
    d = f'{src}/day/'; f = 'mask' if kit == 'desk' else 'lapmask'; b = json.load(open(d+f+'.json'))['_mask_'+base]; a = np.asarray(Image.open(d+'_mask_'+base+'.png').convert('L')); LN[kit] = []
    for l in lanes.L[kit]:
        p = l['p']; seg = [math.dist(u, v) for u, v in zip(p, p[1:])]; n = round(sum(seg)/.1); v = ''
        for i in range(n+1):
            q = min(i*.1, sum(seg)); k = 0
            while k < len(seg)-1 and q > seg[k]: q -= seg[k]; k += 1
            t = q/seg[k] if seg[k] else 0; x, y = (p[k][j]+(p[k+1][j]-p[k][j])*t for j in (0, 1)); z = .16 if kit == 'lap' else 0
            X, Y = (x-y)*.70710678*K-b[0], ((x+y)*.40824829-z*.81649658)*K-b[1]; v += '1' if 0 <= Y < a.shape[0]-1 and 0 <= X < a.shape[1]-1 and a[int(Y), int(X)] > 128 else '0'
        LN[kit].append(dict(l, v=v, **({'z': z} if z else {})))
print({k: (len(v), 'видно', round(100*sum(x['v'].count('1') for x in v)/sum(len(x['v']) for x in v)), '%') for k, v in LN.items()})
json.dump(out, open(dst+'/meta.json', 'w')); open(sys.argv[3], 'w').write('const SPR = '+json.dumps(out, separators=(',', ':'))+';\nconst LANES = '+json.dumps(LN, separators=(',', ':'))+';\nconst SPRD = '+json.dumps({n: 'data:image/webp;base64,'+base64.b64encode(open(f'{dst}/{n}.webp', 'rb').read()).decode() for n in out}, indent=0)+';\n'); print(len(out), 'файлів', total//1024, 'КБ')
