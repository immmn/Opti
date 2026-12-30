# Деталі за зразками справжніх: чорна плата з гранованими радіаторами, відеокарта з сяйними кільцями,
# памʼять зі скошеним верхом, чорне (COOL=white — біле) водяне охолодження з екраном. Місця на платі — ті самі, що в parts.py.
import bpy, math, os, random
from mathutils import Vector, Matrix
import parts as P
from parts import box, cyl, tube, plate, rrect, label, screw, fan, coll, finish, add, near, R
P.MATS.update(
 blk=('23272f', 0, .44, .2, 0, 0, .06), blk2=('30353f', .3, .38, .15), metal=('4a515c', .9, .38, 0, 0, .25), edge=('8a93a0', 1, .28), gloss=('0b0d11', 0, .16, .6), silver=('c3c9d2', 1, .3, 0, 0, .2),
 line=('8791a0', .8, .35), cyan=('22e8e0', 0, .4, 0, 2.6), mag=('f03fd2', 0, .4, 0, 2.6), glow=('24efe4', 0, .4, 0, 3.4), wht=('eef1f6', 0, .34, .35), wht2=('d9dee6', 0, .42, .2), glass=('05070b', 0, .06, 1), braid=('e6e9ee', 0, .62, 0, 0, 0, .5), slotb=('1c2027', 0, .4, .25), ceram=('d3a677', 0, .45), coral2=('2a2e36', 0, .5, .2), steel2=('aeb6c2', 1, .32), grip=('aab3c0', .35, .36), rail=('a3adba', .3, .36, .2), lit=('3dffa0', 0, .4, 0, 3.2), unlit=('20262b', 0, .5), tin=('dfe3e8', 1, .24), pcbw=('cfd6df', 0, .55), goldcap=('c9a04e', .9, .3), pin=('f0c969', 1, .22), bladeb=('14171c', 0, .24, .5), redc=('ff5a4d', 0, .4, 0, 1.2))
WHITE = os.environ.get('COOL') == 'white'
P.MATS.update(dict(cool=('eef1f6', 0, .34, .35), cool2=('d9dee6', 0, .42, .2), hose=('e6e9ee', 0, .62, 0, 0, 0, .5), frame=('c3c9d2', 1, .3, 0, 0, .2)) if WHITE else
 dict(cool=('262a32', 0, .38, .3, 0, 0, .04), cool2=('3a404b', .6, .4), hose=('1d2026', 0, .6, .1, 0, 0, .7), frame=('6b7380', .95, .3, 0, 0, .2)))
M = P.M
AURORA = ('ff45c8', '8f4dff', '4a86ff', '35e2ff')
def grad(name, center, along, span, colors=AURORA, e=.9, rough=.3):
    # Колір залежить від місця в просторі, а не від деталі: лопаті крутяться крізь нерухоме сяйво.
    m = bpy.data.materials.new(name); m.use_nodes = True; n = m.node_tree.nodes; l = m.node_tree.links; p = n['Principled BSDF']
    g = n.new('ShaderNodeNewGeometry'); s = n.new('ShaderNodeVectorMath'); s.operation = 'SUBTRACT'; s.inputs[1].default_value = center; d = n.new('ShaderNodeVectorMath'); d.operation = 'DOT_PRODUCT'; d.inputs[1].default_value = Vector(along).normalized()/span
    a = n.new('ShaderNodeMath'); a.inputs[1].default_value = .5; r = n.new('ShaderNodeValToRGB'); l.new(g.outputs['Position'], s.inputs[0]); l.new(s.outputs[0], d.inputs[0]); l.new(d.outputs['Value'], a.inputs[0]); l.new(a.outputs[0], r.inputs['Fac'])
    e0, e1 = r.color_ramp.elements; e0.color, e1.color = P.hexc(colors[0]), P.hexc(colors[-1])
    for i, c in enumerate(colors[1:-1], 1): r.color_ramp.elements.new(i/(len(colors)-1)).color = P.hexc(c)
    l.new(r.outputs['Color'], p.inputs['Base Color']); l.new(r.outputs['Color'], p.inputs['Emission Color']); p.inputs['Emission Strength'].default_value = e; p.inputs['Roughness'].default_value = rough; return m
def arc(cx, cy, z, r, a0, a1, w, m, n=10):
    c = bpy.data.curves.new('a', 'CURVE'); c.dimensions = '3D'; c.bevel_depth = w; c.bevel_resolution = 4; s = c.splines.new('POLY'); s.points.add(n)
    for i, q in enumerate(s.points): a = R(a0+(a1-a0)*i/n); q.co = (cx+r*math.cos(a), -(cy+r*math.sin(a)), z, 1)
    c.use_fill_caps = True; o = bpy.data.objects.new('a', c); P.COL.objects.link(o); c.materials.append(m); return o
def eyemark(cx, cy, z, s, m, rot=0):
    # Знак Opti (docs/design/logo-variants, варіант 1): око, у ньому отвір-райдужка, у ній зіниця. s — ширина.
    bz = lambda a, b, c, d: [((1-t)**3*a[0]+3*(1-t)**2*t*b[0]+3*(1-t)*t*t*c[0]+t**3*d[0], (1-t)**3*a[1]+3*(1-t)**2*t*b[1]+3*(1-t)*t*t*c[1]+t**3*d[1]) for t in [i/16 for i in range(16)]]
    lids = bz((2, 20), (8, 10.5), (13.5, 7.5), (20, 7.5))+bz((20, 7.5), (26.5, 7.5), (32, 10.5), (38, 20))+bz((38, 20), (32, 29.5), (26.5, 32.5), (20, 32.5))+bz((20, 32.5), (13.5, 32.5), (8, 29.5), (2, 20))
    ring = lambda y, r: [(20+r*math.cos(i*math.tau/48), y+r*math.sin(i*math.tau/48)) for i in range(48)]; c, k = math.cos(R(rot)), math.sin(R(rot))
    q = bpy.data.curves.new('e', 'CURVE'); q.dimensions = '2D'; q.fill_mode = 'BOTH'; q.extrude = .02
    for pts in (lids, ring(22.6, 8), ring(24, 4.2)):
        l = q.splines.new('POLY'); l.points.add(len(pts)-1); l.use_cyclic_u = True
        for b, (x, y) in zip(l.points, pts): x, y = (x-20)*s/36, (y-20)*s/36; b.co = (x*c-y*k, -(x*k+y*c), 0, 1)
    o = bpy.data.objects.new('e', q); o.location = (cx, -cy, z); P.COL.objects.link(o); q.materials.append(m); return [o]
def moved(before, T):
    for o in set(P.COL.objects)-before:
        if not o.parent: o.matrix_basis = T @ o.matrix_basis
def wall(pts, x, dx, m, bev=.02, y0=0, z0=0):
    # Пластина, що стоїть на ребрі вздовж y: точки (уздовж y, угору).
    before = set(P.COL.objects); o = plate(pts, 0, dx, m, (), min(bev, dx*.4))
    # площина (x, −y) кривої → (−y сцени, z)
    o.matrix_basis = Matrix.Translation((x, -y0, z0)) @ Matrix(((0, 0, 1, 0), (-1, 0, 0, 0), (0, -1, 0, 0), (0, 0, 0, 1))) @ o.matrix_basis; return o

class Heap:
    # Багато дрібних коробок одним обʼєктом на матеріал: тисячі окремих Blender будує хвилинами.
    def __init__(self): self.by = {}
    def box(self, x, y, z, w, d, h, m, bev=0, rot=0):
        v, f = self.by.setdefault(m.name, ([], [])); n = len(v); v += [(x+a*w, -(y+b*d), z+c*h) for c in (0, 1) for a, b in ((0, 0), (1, 0), (1, 1), (0, 1))]
        f += [(n, n+1, n+2, n+3), (n+7, n+6, n+5, n+4)]+[(n+(i+1) % 4, n+i, n+4+i, n+4+(i+1) % 4) for i in range(4)]
    def make(self):
        for k, (v, f) in self.by.items():
            me = bpy.data.meshes.new('bits_'+k); me.from_pydata(v, [], f); me.validate(); me.materials.append(bpy.data.materials[k]); o = bpy.data.objects.new('bits_'+k, me); P.COL.objects.link(o)
            b = o.modifiers.new('b', 'BEVEL'); b.width = .012; b.segments = 1; b.limit_method = 'ANGLE'
SCORE = (17.3, .1, 1.78, .76, .26)  # індикатор стану системи: x, y, ширина, глибина, висота
def score(text):
    # Три цифри з семи сегментів. Програма малює запалені сама, тому на платі для неї — score('   ').
    X, Y, W, D, H = SCORE; box(X, Y, 0, W, D, H, M('gloss'), .04); w, h, t = .34, .56, .075
    for k, ch in enumerate(text):
        x, y = X+.2+k*.52, Y+(D-h)/2; on = {' ': '', '0': 'abcdef', '1': 'bc', '2': 'abged', '3': 'abgcd', '4': 'fgbc', '5': 'afgcd', '6': 'afgedc', '7': 'abc', '8': 'abcdefg', '9': 'abcdfg'}[ch]
        for seg, (a, b, c, d) in dict(a=(t, 0, w-t, t), g=(t, h/2-t/2, w-t, h/2+t/2), d=(t, h-t, w-t, h), f=(0, t*.6, t, h/2-t*.3), b=(w-t, t*.6, w, h/2-t*.3), e=(0, h/2+t*.3, t, h-t*.6), c=(w-t, h/2+t*.3, w, h-t*.6)).items():
            box(x+a, y+b, H, c-a, d-b, .012 if seg in on else .004, M('lit' if seg in on else 'unlit'), 0)
# Конденсатори стоять між доріжками памʼяті й відеокарти, а не на них
CAPS = [(9.75+i*.52+q*.25, 8.24+i*.52-q*.25) for i in range(4) for q in (-1, 1)]
def bits():
    # Дрібнота плати: резистори, конденсатори, чипи з ніжками, кварци. Доріжок сигналів і великих деталей не зачіпає.
    random.seed(11); taken = []; heap = Heap(); box = heap.box
    big = [(-.4, 1.2, 4.1, 8.4), (3.8, .4, 7.9, 7.8), (12, .8, 4.1, 8.6), (17.2, 1.5, 1.4, 5), (17.2, .05, 1.95, .85), (16.4, .2, .8, 1.3), (2.4, 11, 9.4, .9), (2.4, 14.5, 9.4, .9), (2.4, 12.9, 2.8, .8), (11.8, 11.1, 3.6, 4.3), (15.95, 10, 3.8, 5.8), (18.9, 5.2, 1.6, 4), (7.7, 12.5, 1.8, 1.6), (1, .05, 2.8, 1.1), (0, 0, 1.1, 1.1), (19.3, 0, 1.1, 1.1), (0, 15.9, 1.1, 1.1), (19.3, 15.9, 1.1, 1.1)]+[(x-.2, y-.2, .4, .4) for x, y in CAPS]
    def free(x, y, w, d, g=.05):
        if x < .35 or y < .2 or x+w > 20.05 or y+d > 16.8: return False
        if any(x < a+c+g and x+w > a-g and y < b+e+g and y+d > b-g for a, b, c, e in big+taken): return False
        n, m = int(w/.12)+1, int(d/.12)+1; return not any(near(x+w*i/n, y+d*j/m, .1) for i in range(n+1) for j in range(m+1))
    def two(x, y, l, w, h, body, turn):  # корпус із двома лудженими кінцями
        a, b = (w, l) if turn else (l, w); box(x, y, 0, a, b, h, M(body), .008); e = l*.22
        for k in (0, l-e): box(x-.004+(0 if turn else k), y-.004+(k if turn else 0), 0, (a if turn else e)+.008, (e if turn else b)+.008, h+.008, M('tin'), .008)
    def chip(x, y, w, d):
        box(x, y, .02, w, d, .13, M('gloss'), .015); cyl(x+.09, y+.09, .15, .03, .004, M('pcbw'), 0, 12)
        for k in range(int(w/.085)-1): [box(x+.06+k*.085, q, 0, .04, .07, .05, M('tin'), 0) for q in (y-.06, y+d-.01)]
        for k in range(int(d/.085)-1): [box(q, y+.06+k*.085, 0, .07, .04, .05, M('tin'), 0) for q in (x-.06, x+w-.01)]
        for k in range(2): box(x+w*.25, y+d*(.42+k*.2), .15, w*(.5-.14*k), .035, .003, M('chipt'), 0)
    def put(w, d, f, n, area=(.4, .3, 19.6, 16.4), tries=700):
        for _ in range(tries):
            if n <= 0: return
            x, y = random.uniform(area[0], area[0]+area[2]), random.uniform(area[1], area[1]+area[3])
            if free(x, y, w, d): taken.append((x, y, w, d)); f(x, y); n -= 1
    R1, R2 = (15.7, .3, 4.4, 10), (9.4, 2, 2.8, 8)  # місця, які видно найкраще
    for w, a in ((.95, R1), (.7, R1), (.6, R2), (.62, R1), (.5, R2), (.55, (0.4, 9.6, 19, 7))): put(w+.16, w*.8+.16, lambda x, y, w=w: chip(x+.08, y+.08, w, w*.8), 2, a)
    for a in (R1, R2, (.4, 9.6, 19, 7)): put(.62, .26, lambda x, y: (box(x, y, 0, .6, .24, .13, M('silver'), .05), box(x+.12, y+.09, .13, .3, .03, .003, M('dark'), 0)), 2, a)
    def header(x, y, n, m=2): box(x, y, 0, .2*n+.06, .2*m+.06, .16, M('slotb'), .02); [box(x+.09+i*.2, y+.09+j*.2, .1, .07, .07, .34, M('pin'), .01) for i in range(n) for j in range(m)]
    for n, a in ((5, R1), (4, R1), (6, (3, 15.6, 15, 1.3)), (5, (3, 15.6, 15, 1.3)), (4, (3, 15.6, 15, 1.3))): put(.2*n+.1, .5, lambda x, y, n=n: header(x, y, n), 1, a)
    def socket(x, y): box(x, y, 0, .74, .34, .3, M('pcbw'), .03); [box(x+.1+k*.16, y+.12, .2, .06, .06, .28, M('pin'), .01) for k in range(4)]
    for a in (R1, R2): put(.76, .36, socket, 1, a)
    put(.44, .44, lambda x, y: (cyl(x+.21, y+.21, 0, .2, .46, M('goldcap'), .05), box(x+.1, y+.19, .46, .22, .03, .004, M('dark'), 0)), 5, (.4, 9.6, 3, 7)); put(.44, .44, lambda x, y: (cyl(x+.21, y+.21, 0, .19, .4, M('gloss'), .05), cyl(x+.21, y+.21, .4, .15, .012, M('tin'), 0)), 9, (9.4, .3, 10.6, 10))
    put(.1, .1, lambda x, y: box(x, y, 0, .09, .09, .06, M('cyan'), .01), 5, R1)
    # Групи однакових у ряд, як паяє автомат
    for _ in range(2600):
        n, turn, l = random.choice((2, 3, 4, 6)), random.random() < .5, random.choice((.13, .17, .22)); w = l*.55; st = w+.07; body = random.choice(('ceram', 'ceram', 'gloss', 'dark'))
        W2, D2 = (st*n, l) if turn else (l, st*n); x, y = random.uniform(.4, 19.8), random.uniform(.25, 16.6)
        if free(x, y, W2, D2, .03): taken.append((x, y, W2, D2)); [two(x+(k*st if turn else 0), y+(0 if turn else k*st), l, w, l*.42, body, turn) for k in range(n)]
    heap.make()

# ——— Кріплення: що відкручується й відходить, перш ніж деталь підійметься ———
G = {}  # рухома група → [(обʼєкт, місце у спокої)]; точка, навколо якої обертається
def group(name, before, pivot=None): bpy.context.view_layer.update(); G[name] = ([(o, o.matrix_basis.copy()) for o in P.COL.objects if o not in before and not o.parent], pivot and Vector((pivot[0], -pivot[1], pivot[2])))
def put(name, move=(0, 0, 0), turn=0, axis='Z'):
    if name not in G: return
    obs, c = G[name]; T = Matrix.Translation((move[0], -move[1], move[2]))
    if turn: T = T @ Matrix.Translation(c) @ Matrix.Rotation(R(turn), 4, axis) @ Matrix.Translation(-c)
    for o, m in obs: o.matrix_basis = T @ m
def bolt(name, x, y, z, rad=.24):
    # Гвинт із насіченою голівкою; стрижень видно, коли він викручений
    b = set(P.COL.objects); cyl(x, y, z-.42, rad*.42, .45, M('silver'), .01, 24); [cyl(x, y, z-.4+k*.07, rad*.52, .03, M('steel2'), .01, 24) for k in range(5)]; cyl(x, y, z, rad, .16, M('steel2'), .025)
    for k in range(18): a = k*math.tau/18; box(x+rad*math.cos(a)-.014, y+rad*math.sin(a)-.014, z+.025, .028, .028, .11, M('dark'), 0)
    cyl(x, y, z+.15, rad*.72, .02, M('silver'), .005); [box(x-rad*.55, y-.028, z+.165, rad*1.1, .056, .012, M('dark'), 0, q) for q in (45, -45)]; group(name, b, (x, y, z))
def latch(i, e):
    # Защіпка памʼяті: гачок тримає планку за край, вісь — унизу слота
    b = set(P.COL.objects); x = 12.4+i; y, s = ((1.35, -1), (8.85, 1))[e]; f = lambda *p: [(v*s, z) for v, z in p][::s]
    wall(f((.02, 0), (.4, 0), (.4, .8), (.52, 1.12), (.44, 1.22), (.04, 1.16), (-.12, 1.02), (-.12, .92), (.02, .9)), x, .42, M('grip'), .03, y, .04)
    box(x+.06, y+(.2 if s > 0 else -.38), 1.17, .3, .18, .05, M('metal'), .01); group(f'latch{i}_{e}', b, (x, y+.2*s, .12))
def slot_latch(y):
    # Защіпка на кінці слота тримає хвіст карти; відхиляється назовні
    b = set(P.COL.objects); box(11.24, y+.02, .02, .34, .46, .82, M('grip'), .06); box(11.1, y+.1, .72, .3, .3, .12, M('grip'), .04); box(11.5, y+.02, .06, .55, .46, .12, M('grip'), .04)
    if y < 12: group('gpu_latch', b, (11.4, y+.25, .06))
def rails():
    # Дві планки притискають помпу до сокета з боків
    for n, (x0, s) in enumerate(((9.17, 1), (4.63, -1))):
        coll(f'rail{n}'); b = set(P.COL.objects); X = lambda a, w: x0+a if s > 0 else x0-a-w
        box(X(0, .42), 3.2, .17, .42, 4.6, .2, M('rail'), .05); box(X(.1, .1), 3.9, .365, .1, 3.2, .02, M('line'), 0); [(cyl(x0+.21*s, y, .0, .3, .38, M('rail'), .04), cyl(x0+.21*s, y, .375, .14, .012, M('dark'), 0)) for y in (3.4, 7.6)]
        box(X(-.35, .4), 4.7, .32, .4, 1.6, .12, M('silver'), .03); group(f'rail{n}', b)
        for k, y in enumerate((3.4, 7.6)): coll(f'rail{n}_bolt{k}'); bolt(f'rail{n}_bolt{k}', x0+.21*s, y, .39, .24)
def post(at=(0, 0), name='gpu'):
    # Стійка корпусу, до якої пригвинчено планку відеокарти
    coll(name+'_post'); b = set(P.COL.objects); Y = 10.5+at[1]; box(-.66, Y-.05, -.3, .54, 5.7, 3.24, M('blk2'), .06); [box(-.6, Y+.35+k*1.3, 2.93, .42, .9, .02, M('blk2'), .006) for k in range(4)]; [cyl(-.38, Y+q, 2.945, .14, .012, M('dark'), 0) for q in (1.0, 4.6)]; group(name+'_post', b)
    for k, y in enumerate((Y+1.0, Y+4.6)): coll(f'{name}_bolt{k}'); bolt(f'{name}_bolt{k}', -.38, y, 3.04, .26)
def ease(t): t = max(0, min(1, t)); return t*t*t*(t*(t*6-15)+10)
def span(t, a, b): return ease((t-a)/(b-a))
RISE = dict(cpu=3.4, ram=3.0, gpu=3.2, nvme=2.6, ssd=2.4, hdd=2.4)
def pose(part, t, rams=(1, 3), nvme='n1'):
    # t: 0 — на місці, 1 — вийнято. Гвинти → планки й защіпки → сама деталь
    a, b, c = span(t, 0, .45), span(t, .36, .66), span(t, .56, 1); h = RISE[part]*c; spin = 900*a
    if part == 'cpu':
        for n, d in ((0, 1.25), (1, -.6)):
            put(f'rail{n}', (d*b, 0, 0)); [put(f'rail{n}_bolt{k}', (d*b, 0, .7*a), spin) for k in (0, 1)]
    elif part == 'ram':
        for i in rams: [put(f'latch{i}_{e}', turn=(-38, 38)[e]*span(t, 0, .4), axis='X') for e in (0, 1)]
        h = RISE[part]*span(t, .3, 1)
    elif part == 'gpu': put('gpu_latch', turn=62*b, axis='Y'); [put(f'gpu_bolt{k}', (0, 0, .75*a+h), spin) for k in (0, 1)]
    elif part == 'nvme': put(nvme+'_bolt', (0, .8*b, .62*a), spin); put(nvme, (0, .42*span(t, .45, .72), RISE[part]*span(t, .6, 1))); return h
    else: put(part, (.9*span(t, 0, .5), 0, RISE[part]*span(t, .4, 1))); return h
    for n in ([f'ram{i}' for i in rams] if part == 'ram' else [part]): put(n, (0, 0, h))
    return h

def board(tex):
    coll('board'); m = P.pcb(tex, 'dark', 20.4, 17)
    plate(rrect(0, 0, 20.4, 17, .45), -.3, .3, m, [(.6, .6, .2), (19.8, .6, .2), (.6, 16.4, .2), (19.8, 16.4, .2)], .03)
    for x, y in ((.6, .6), (19.8, .6), (.6, 16.4), (19.8, 16.4)): cyl(x, y, 0, .32, .03, M('silver'), .01); screw(x, y, .02, .2)
    # Кожух портів: великий гранований блок зі знаком і скошеними прорізами
    plate([(-.2, 1.3), (2.7, 1.3), (3.45, 2.3), (3.45, 7.2), (2.9, 9.4), (-.2, 9.4)], 0, 1.75, M('blk'), (), .1)
    plate([(.05, 1.6), (2.45, 1.6), (3.05, 2.45), (3.05, 7.05), (2.6, 9.1), (.05, 9.1)], 1.7, .38, M('blk2'), (), .1)
    plate([(.3, 4.3), (2.75, 3.4), (2.75, 6.6), (2.35, 8.7), (.3, 8.7)], 2.06, .05, M('gloss'), (), .02)
    eyemark(1.5, 6.15, 2.12, 2.6, grad('emblem', (1.5, -6.15, 2.1), (.3, 1, 0), 2.6, e=1.2), -90)
    for i in range(3): plate([(.3, 2.75+i*.42), (2.6, 1.95+i*.42), (2.6, 2.15+i*.42), (.3, 2.95+i*.42)], 2.05, .05, M('edge'), (), .01)
    box(-.32, 1.6, .1, .12, 7.4, 1.6, M('silver'), .02)
    # Радіатор живлення зверху: скошені ламелі
    box(3.9, .55, 0, 7.15, 1.4, .75, M('blk'), .06)
    for i in range(9): x = 4.0+i*.8; plate([(x+.42, .5), (x+1.02, .5), (x+.6, 2.05), (x, 2.05)], .7, .55, M('metal' if i % 3 else 'blk2'), (), .05)
    label('OPTI', 10.11, 1.275, 1.252, .44, M('sticker'), -74.8)  # уздовж ребра, посередині
    for i in range(2): box(1.2+i*1.3, .15, 0, 1.15, .85, .7, M('slotb'), .05); [box(1.32+i*1.3+k*.26, .28+j*.32, .67, .17, .2, .05, M('dark'), 0) for k in range(4) for j in range(2)]
    # Дроселі й конденсатори навколо сокета
    for i in range(8): box(4.35+i*.66, 2.2, 0, .54, .5, .42, M('slotb'), .06); box(4.5+i*.66, 2.33, .4, .24, .24, .03, M('edge'), .01)
    for x, y in CAPS: cyl(x, y, 0, .2, .5, M('gloss'), .05); cyl(x, y, .49, .16, .02, M('silver'), .005)
    # Сокет: рамка, важіль, гвинти
    plate(rrect(4.75, 3.15, 4.5, 4.7, .3), 0, .16, M('blk2'), (), .03); plate(rrect(5.0, 3.4, 4.0, 4.2, .25), .14, .2, M('silver'), (), .05); box(5.4, 3.8, .3, 3.2, 3.2, .14, M('nickel'), .08)
    # Памʼять: чорні слоти зі сталевими кромками
    for i in range(4):
        x = 12.35+i; box(x, 1.1, 0, .52, 8, .42, M('slotb'), .05); box(x+.16, 1.4, .4, .2, 7.4, .04, M('dark'), 0); [box(x+dx, 1.4, .1, .03, 7.4, .33, M('edge'), 0) for dx in (-.015, .505)]
        for e in (0, 1): latch(i, e)
    # Живлення 24 контакти, індикатор, кнопки
    box(17.4, 1.7, 0, 1.0, 4.6, 1.0, M('slotb'), .06)
    for i in range(12):
        for j in range(2): box(17.52+j*.42, 1.85+i*.365, .95, .32, .28, .08, M('blk2'), .02)
    score(' 98')
    box(16.5, .3, 0, .5, .5, .2, M('slotb'), .05); cyl(16.75, .55, .2, .17, .1, M('redc'), .03)
    # Слоти відеокарт у сталі, маленький слот, батарейка
    for y in (11.2, 14.7): box(2.6, y, 0, 8.6, .5, .55, M('silver'), .06); box(2.75, y+.16, .5, 8.3, .18, .06, M('dark'), 0); slot_latch(y)
    box(2.6, 13.1, 0, 2.4, .42, .5, M('slotb'), .05); cyl(8.6, 13.28, 0, .72, .14, M('dark'), .03); cyl(8.6, 13.28, .1, .62, .14, M('nickel'), .04)
    # Чипсет: гранована плита з дугами й сяйним рядком
    plate([(12.0, 11.3), (14.6, 11.3), (15.2, 11.9), (15.2, 15.2), (12.6, 15.2), (12.0, 14.6)], 0, .5, M('blk'), (), .08); plate([(12.2, 11.5), (14.5, 11.5), (15.0, 12.0), (15.0, 15.0), (12.7, 15.0), (12.2, 14.5)], .47, .12, M('metal'), (), .04)
    eyemark(13.6, 13.1, .61, 1.9, M('line'), -90); box(12.35, 14.2, .58, 1.5, .1, .02, M('cyan'), .005, 0)
    # SATA, гнізда накопичувачів
    for i in range(3): box(19.1, 5.4+i*1.25, 0, 1.1, 1.0, .6, M('slotb'), .05); box(20.1, 5.6+i*1.25, .15, .14, .6, .12, M('dark'), 0)
    for x, y in ((9.38, 3.4), (9.38, 7.6), (4.42, 3.4), (4.42, 7.6)): cyl(x, y, 0, .22, .3, M('gold'), .03); cyl(x, y, .295, .12, .012, M('dark'), 0)  # під планками помпи
    for x in (16.1, 18.1): box(x, 10.15, 0, 1.45, .55, .42, M('slotb'), .04); cyl(x+.725, 15.55, 0, .29, .1, M('steel2'), .03); cyl(x+.725, 15.55, .08, .23, .22, M('gold'), .03); cyl(x+.725, 15.55, .295, .13, .012, M('dark'), 0)
    # Ключі SATA, гравіювання й дрібні підписи
    for i in range(3): label(str(i+1), 19.65, 5.9+i*1.25, .605, .34, M('line'), -90)
    bits()

def ram(i, name=None):
    coll(name or f'ram{i}'); x = 12.35+i+.05; y, L, z = 1.35, 7.5, .42; X = x+.05
    box(x+.16, y+.1, z, .1, L-.2, 1.4, M('pcbk'), .01); [box(x+.14, y+.35+k*.21, z+.02, .14, .13, .28, M('gold'), 0) for k in range(33) if k != 17]
    W = lambda pts, dx, h, m, b=.02: wall(pts, X+dx, h, M(m), b, y, z+.36)
    # Серцевина й шари: срібний низ, чорна смуга, білий верх зі скосом, чорний клин зі знаком
    W([(0, 0), (L, 0), (L, 1.62), (4.4, 1.62), (3.2, 2.0), (0, 2.0)], .02, .38, 'blk', .03)
    for dx in (0, .35):
        W([(0, 0), (L, 0), (L, .34), (0, .34)], dx, .07, 'silver', .02)
        W([(L, 1.06), (L, 1.46), (4.6, 1.46), (3.9, 1.72), (3.1, 2.05), (.55, 2.05), (0, 1.55), (0, .5), (2.2, 1.06)], dx, .075, 'wht', .025)
        W([(L, 1.52), (L, 1.86), (6.9, 1.98), (5.2, 1.98), (4.3, 1.86), (3.95, 1.78), (4.65, 1.52)], dx, .06, 'blk', .02)
    for k in range(11): a = .12*k; W([(.1, .62+a), (max(.12, 1.95-a*1.15), 1.02+a*.62), (max(.12, 1.95-a*1.15), 1.045+a*.62), (.1, .65+a)], .425, .012, 'line', .002) if .62+a < 1.5 else None
    label('OPTI', X+.42, y+5.75, z+.36+1.75, .2, M('sticker'), lie='x'); box(X+.4, y+5.75, z+.36+.55, .012, .62, .3, M('pcbw'), .003); [box(X+.411, y+5.8+k*.09, z+.36+.6, .004, .03+.03*(k % 2), .2, M('dark'), 0) for k in range(6)]
    label('RAM', X+.405, y+L/2, z+.36+.7, .66, M('glow'), lie='x')
    # Сяйний верх: матова смуга з виступом
    W([(L-.15, 1.86), (L-.15, 2.2), (5.6, 2.36), (3.6, 2.36), (3.1, 2.05), (4.2, 1.86)], .09, .24, 'ram_on', .05); return []

def gpu(name='gpu', at=(0, 0)):
    coll(name); X, Y, W, D, Z = .7+at[0], 10.5+at[1], 14.8, 5.6, .95; cs = [(X+2.72+i*4.62, Y+D/2) for i in range(3)]; r = 2.12; T = Z+2.0
    box(X+.1, Y+.1, Z-.02, W-.2, D-.2, .14, M('pcbk'), .03); box(X+.05, Y+.1, Z-.2, W-.1, D-.2, .16, M('metal'), .05)
    fins = Heap(); [fins.box(X+.35+i*.2, Y+.2, Z+.2, .05, D-(.4 if i < 66 else 1.4), 1.35, M('fin')) for i in range(70)]; fins.make()
    # Кожух: чорний, гранований, з вирізами на довгому боці, крізь які видно ребра
    out = [(X, Y+.45), (X+.45, Y), (X+W-.9, Y), (X+W, Y+.9), (X+W, Y+D-.9), (X+W-.9, Y+D), (X+.45, Y+D), (X, Y+D-.45)]; H = [(x, y, r+.12) for x, y in cs]
    plate(out, Z+1.3, .7, M('blk'), H, .1)
    for a, b in ((.3, 4.0), (10.8, W-.85)): box(X+a, Y+D-.24, Z+.15, b-a, .22, 1.3, M('blk'), .06)
    plate([(X+W-1.0, Y+D-.3), (X+W-1.0, Y+D-.02), (X+W-.88, Y+D-.02), (X+W-.02, Y+D-.88), (X+W-.02, Y+D-1.0), (X+W-.3, Y+D-1.0)], Z+.15, 1.3, M('blk'), (), .04)
    box(X+4.0, Y+D-.2, Z+.95, 6.8, .16, .5, M('blk2'), .05); box(X+4.3, Y+D-.07, Z+1.05, 6.2, .06, .3, M('bar'), .03)
    box(X+W-.2, Y+.9, Z+.15, .2, D-1.8, 1.3, M('blk'), .06); [box(X+W-.05, Y+1.3+k*.5, Z+.4, .08, .26, .8, M('dark'), .02) for k in range(6)]
    # Скошені накладки з райдужною смугою в двох кутах
    sweep = grad(name+'_sweep', (X+W/2, -(Y+D/2), T), (1, .15, 0), W, ('35e2ff', '8f4dff', 'ff45c8', '8f4dff', '35e2ff'), 1.5)
    for s in (1, -1):
        q = lambda x, y: (X+W/2+s*(x-W/2), Y+D/2+s*(y-D/2)); f = lambda *p: [q(*v) for v in p][::s]
        plate(f((.35, .55), (.6, .3), (4.6, .3), (4.1, .95), (3.6, .62), (1.8, .62), (.75, 1.35), (.35, 1.9)), T-.03, .07, M('gloss'), (), .02)
        plate(f((.8, .4), (4.4, .4), (4.2, .6), (.72, .6)), T+.03, .03, sweep, (), .008)
        plate(f((W-.5, .75), (W-.75, .5), (W-1.55, .5), (W-.5, 1.55)) if s > 0 else f((W-.35, .35), (W-1.25, .35), (W-.35, 1.25)), T-.03, .06, M('metal'), (), .02)
    for k, (x, y) in enumerate(cs):
        bpy.ops.mesh.primitive_cylinder_add(vertices=128, radius=r+.11, depth=1.1, end_fill_type='NOTHING', location=(x, -y, Z+1.42)); o = add(bpy.context.object, M('gloss')); finish(o, 0); s = o.modifiers.new('s', 'SOLIDIFY'); s.thickness = .1; s.offset = -1
        for a in range(0, 360, 120): box(x-.08+math.cos(R(a+20))*1.2, y-.95+math.sin(R(a+20))*1.2, Z+1.0, .16, 1.9, .1, M('blk2'), .02, a+20-90)
        arc(x, y, T+.02, r+.2, 0, 359.9, .1, M('gloss'), 96)
        for j in range(12): arc(x, y, T+.08, r+.2, j*30, j*30+19, .06, M('cyan')); arc(x, y, T+.08, r+.2, j*30+21.5, j*30+27.5, .06, M('mag'))
    # Чотири більші гвинти тримають кожух — у заглибинах посередині між вентиляторами; два дрібні — на кутових накладках
    for x in (X+5.03, X+9.65):
        for y in (Y+D/2-2.1, Y+D/2+2.1): cyl(x, y, T-.02, .27, .03, M('dark'), .008, 48); arc(x, y, T+.012, .27, 0, 359.9, .02, M('metal'), 48); screw(x, y, T-.05, .17)
    for x, y in ((X+.65, Y+D-.65), (X+W-.8, Y+.8)): screw(x, y, T-.03, .1)
    label('OPTI', X+2.1, Y+D+.0, Z+.75, .46, M('sticker'), lie='y')
    box(X+W-3.6, Y-.02, Z+.55, 1.9, .5, .6, M('gloss'), .04); [box(X+W-3.45+k*.27, Y-.05, Z+.72+j*.2, .15, .06, .12, M('pin'), .01) for k in range(6) for j in range(2)]
    for k in range(5): box(X+W+.0, Y+1.0+k*.9, Z+1.52, .03, .35, .05, M('line'), 0)
    box(X-.22, Y-.25, Z-.35, .12, D+.5, 2.4, M('silver'), .03); [box(X-.27, Y+.6+i*1.15, Z+.3, .1, .85, .38, M('dark'), .02) for i in range(4)]
    # Полиця планки: наскрізні отвори під гвинти, із тонкою фаскою врівень
    ears = [(X-1.08, Y+q) for q in (1.0, 4.6)]; plate(rrect(X-1.54, Y+.2, 1.44, D-.4, .06, 4), Z+1.99, .08, M('metal'), [(x, y, .19) for x, y in ears], .015)
    for x, y in ears: cyl(x, y, Z+1.985, .2, .01, M('dark'), 0); arc(x, y, Z+2.06, .195, 0, 359.9, .014, M('silver'), 48)
    box(X+2, Y+1.05, Z-.55, 7.6, .14, .5, M('pcbk'), 0); [box(X+2.1+i*.2, Y+1.17, Z-.53, .12, .05, .34, M('gold'), 0) for i in range(37) if i != 7]
    fans = []
    for i, (x, y) in enumerate(cs):
        f = fan(x, y, Z+1.5, r-.02, 9, 'bladeb', .62, ring=False, hub=.31, name=f'fan_{name}{i}', cap='gloss'); before = set(P.COL.objects)
        eyemark(x, y, Z+1.5+.34, .92, M('sticker'), -90); arc(x, y, Z+1.5+.335, .47, 0, 359.9, .022, M('silver'), 48)
        for o in set(P.COL.objects)-before: o.parent = f; o.matrix_parent_inverse = Matrix.Translation(-Vector(f.location))
        fans.append(f)
    return fans

def nvme(i, name=None):
    coll(name or f'nvme{i}'); x, y, z = 16.1+i*2.0, 10.45, .3
    # На краю плати — півкругла виїмка: крізь неї гвинт іде у стовпчик із різьбою
    notch = [(x+.725+.2*math.cos(k*math.pi/16), y+5.1-.2*math.sin(k*math.pi/16)) for k in range(17)]
    plate([(x, y), (x+1.45, y), (x+1.45, y+5.1), *notch, (x, y+5.1)], z, .08, M('pcbk'), (), .01); arc(x+.725, y+5.1, z+.075, .235, 180, 360, .02, M('gold'))
    [box(x+.1+k*.1, y+.02, z+.07, .06, .3, .02, M('gold'), 0) for k in range(13) if k != 9]
    # Гранований радіатор: два скоси зі смугами ребер
    plate([(x+.02, y+.5), (x+1.43, y+.5), (x+1.43, y+4.3), (x+1.1, y+4.68), (x+.35, y+4.68), (x+.02, y+4.3)], z+.08, .3, M('blk'), (), .06)
    plate([(x+.1, y+.6), (x+.95, y+.6), (x+1.35, y+1.5), (x+1.35, y+2.3), (x+.1, y+3.2)], z+.36, .1, M('blk2'), (), .03); plate([(x+1.35, y+2.55), (x+1.35, y+4.2), (x+1.05, y+4.5), (x+.4, y+4.5), (x+.1, y+4.1), (x+.1, y+3.45)], z+.36, .07, M('metal'), (), .03)
    for k in range(7): plate([(x+.2+k*.16, y+.75+k*.05), (x+.27+k*.16, y+.75+k*.05), (x+.27+k*.16, y+2.85-k*.115), (x+.2+k*.16, y+2.9-k*.115)], z+.45, .035, M('mag' if k == 6 else 'silver'), (), .006)
    label('NVMe', x+.72, y+3.72, z+.445, .4, M('sticker'), -90); box(x+.12, y+4.8, z+.08, .16, .12, .07, M('led'), .01); coll(f'{name or f"nvme{i}"}_bolt'); bolt((name or f'nvme{i}')+'_bolt', x+.725, y+5.1, z+.08, .24); return []

def ssd(name='ssd'):
    coll(name); x, y = 22.2, 2; plate(rrect(x, y, 4.6, 6.6, .3), 0, .56, M('blk'), (), .07); plate(rrect(x+.16, y+.16, 4.28, 6.28, .2), .55, .02, M('blk2'), (), .008)
    label('OPTI', x+2.0, y+3.3, .585, 1.0, M('sticker'), -90); label('Solid State Drive', x+2.85, y+3.3, .585, .36, M('chipt'), -90); box(x+3.25, y+2.75, .57, .85, .85, .012, M('silver'), .003)
    [screw(x+a, y+b, .5, .12) for a in (.32, 4.28) for b in (.32, 6.28)]; box(x-.02, y+2.9, .12, .1, 2.6, .28, M('dark'), .02); return []

def hdd(name='hdd'):
    # Знята кришка: пластина крутиться, голівка ходить
    coll(name); x, y, W, D = 22.2, 1.4, 6.2, 8.8; cx, cy = x+W/2, y+3.2
    box(x, y, 0, W, D, .62, M('metal'), .1); plate([(x+.35, y), (x+W-.35, y), (x+W, y+.35), (x+W, y+D-.5), (x+W-.5, y+D), (x+.5, y+D), (x, y+D-.5), (x, y+.35)], .6, .6, M('silver'), [(cx, cy, 2.9)], .07)
    arc(cx, cy, 1.2, 2.95, 0, 359.9, .05, M('edge'), 96)
    plate([(x+.4, y+6.35), (x+W-.4, y+6.35), (x+W-.4, y+8.1), (x+W-.75, y+8.45), (x+.75, y+8.45), (x+.4, y+8.1)], 1.18, .05, M('blk'), (), .015); label('HDD', x+2.1, y+7.4, 1.24, 1.05, M('sticker')); box(x+3.75, y+6.75, 1.225, 1.7, .16, .012, M('redc'), .003); [box(x+3.75, y+7.1+k*.28, 1.225, 1.7-.35*(k % 2), .09, .01, M('chipt'), 0) for k in range(4)]
    for a, b in ((.4, .4), (W-.4, .4), (.32, 5.2), (W-.32, 5.2), (.45, D-.3), (W-.45, D-.3)): screw(x+a, y+b, 1.16, .15)
    p = cyl(cx, cy, .86, 2.8, .07, M('nickel'), .02, 128); p.name = 'platter'; cyl(cx, cy, .92, .78, .13, M('silver'), .04); [cyl(cx+.52*math.cos(a), cy+.52*math.sin(a), 1.04, .09, .03, M('dark'), 0, 16) for a in [k*math.tau/6 for k in range(6)]]
    a = box(cx+1.9, cy-.1, 1.0, .28, 3.0, .08, M('silver'), .03, 28); a.name = 'arm'; cyl(cx+2.35, cy+2.35, .9, .46, .28, M('blk2'), .05); return []

# ——— Водяне охолодження: помпа з екраном на процесорі, радіатор із трьома вентиляторами за платою ———
AIO = dict(cx=7, cy=5.5, x=2.75, y=-2.95, l=16.5, h=5.6, z=.1)
SLOPE = ((8.95, 1.55), (6.3, 3.85))  # екран: низ і верх (x, z)
FACE = 5.3; SCREEN = (4.75, 2.776)  # ширина корпусу; екран 640:374
TUBES = (5.35, 1.5), (6.15, 1.9)  # x і висота штуцерів на дальньому боці помпи
def aio():
    pump(); return radiator()
def pump():
    coll('cpu'); cx, cy = AIO['cx'], AIO['cy']; y0 = cy-FACE/2; (x1, z1), (x2, z2) = SLOPE
    box(cx-1.6, cy-1.6, .4, 3.2, 3.2, .25, M('copper'), .05)
    # Корпус-клин: профіль (x, z), видавлений уздовж y
    def prism(prof, y, d, m, bev): o = plate(prof, 0, d, m, (), bev); o.matrix_basis = Matrix.Translation((0, -y-d, 0)) @ Matrix(((1, 0, 0, 0), (0, 0, 1, 0), (0, -1, 0, 0), (0, 0, 0, 1))) @ o.matrix_basis; return o
    prism([(4.7, .72), (8.6, .72), (8.95, 1.0), (x1, z1), (x2, z2), (5.0, z2), (4.7, z2-.3)], y0+.14, FACE-.28, M('cool'), .1)
    for y in (y0, y0+FACE-.2): prism([(5.15, .9), (8.75, .9), (9.12, 1.2), (x1+.17, z1+.12), (x2+.1, z2+.16), (5.3, z2+.16), (5.15, z2)], y, .2, M('frame'), .05)
    for k in range(5): prism([(4.62, 1.2+k*.45), (4.74, 1.2+k*.45), (4.74, 1.42+k*.45), (4.62, 1.42+k*.45)], y0+.7, FACE-1.4, M('dark'), .02)
    [prism([(x1+.02, 1.0+k*.12), (x1+.05, 1.0+k*.12), (x1+.05, 1.05+k*.12), (x1+.02, 1.05+k*.12)], y0+.8, .9, M('dark'), .005) for k in range(4)]
    # Екран: скло в срібній рамці, зображення — на своїй площині
    n = Vector((z2-z1, 0, x1-x2)).normalized(); up = Vector((x2-x1, 0, z2-z1)).normalized(); mid = Vector(((x1+x2)/2, -cy, (z1+z2)/2)); T = Matrix.Translation(mid+n*.02) @ Matrix((Vector((0, 1, 0)), up, n)).transposed().to_4x4()
    before = set(P.COL.objects); w, h = SCREEN; plate(rrect(-w/2-.2, -h/2-.2, w+.4, h+.4, .3), -.02, .12, M('frame'), (), .05); plate(rrect(-w/2-.08, -h/2-.08, w+.16, h+.16, .2), .06, .07, M('glass'), (), .03); moved(before, T)
    bpy.ops.mesh.primitive_plane_add(size=1); s = add(bpy.context.object, screen()); s.name = 'screen'; s.scale = (w, h, 1); s.matrix_basis = T @ Matrix.Translation((0, 0, .134)) @ Matrix.Diagonal((w, h, 1, 1))
    for x, z in TUBES: cyl(x, y0+.02, z, .3, .4, M('silver'), .05, axis='y'); cyl(x, y0-.2, z, .33, .1, M('frame'), .02, axis='y')
def screen():
    m = bpy.data.materials.new('screen'); m.use_nodes = True; n = m.node_tree.nodes; l = m.node_tree.links; p = n['Principled BSDF']; i = n.new('ShaderNodeTexImage'); i.name = 'art'; i.extension = 'EXTEND'
    p.inputs['Base Color'].default_value = (0, 0, 0, 1); p.inputs['Roughness'].default_value = .12; p.inputs['Emission Strength'].default_value = 1.0; l.new(i.outputs['Color'], p.inputs['Emission Color']); return m
def stand(S, at, name):
    # Вентилятор у білій рамці, лицем ліворуч-униз; лопаті світяться крізь нерухомий перелив.
    before = set(P.COL.objects); D = 1.15; c = S/2; r = c-.2; e = c-.36; t = .2
    for z in (0, D-t): plate(rrect(-c, -c, S, S, .35), z, t, M('cool'), [(0, 0, r)], .05)
    bpy.ops.mesh.primitive_cylinder_add(vertices=128, radius=r+.09, depth=D-.05, end_fill_type='NOTHING', location=(0, 0, D/2)); o = add(bpy.context.object, M('cool')); finish(o, 0); m = o.modifiers.new('s', 'SOLIDIFY'); m.thickness = .09
    for x in (-e, e):
        for y in (-e, e): cyl(x, y, .05, .26, D-.1, M('cool'), .02); cyl(x, y, D-.01, .2, .05, M('soft'), .02); cyl(x, y, D+.03, .1, .05, M('silver'), .02)
    X, Y, Z = at; g = grad('g_'+name, (X, -Y-.6, Z), (-.5, 0, -1), r*1.75, ('38e6ff', '3f8bff', '8a45ff', 'ff3cc0'), 1.05); dim = grad('d_'+name, (X, -Y-.6, Z), (-.5, 0, -1), r*1.75, ('0d5d74', '153a86', '3d1c86', '7a1660'), .55); k = grad('k_'+name, (X, -Y-.6, Z), (1, 0, .2), S, ('ff45c8', '8f4dff', '35e2ff'), .7)
    plate([(-c+.95, -c+.1), (c-.7, -c+.1), (c-1.05, -c+.42), (-c+1.3, -c+.42)][::1], D-.02, .035, k, (), .01)
    cyl(0, 0, .02, r, .05, dim, 0, 96)
    f = fan(0, 0, D*.5, r-.08, 9, 'blade', D*.62, hub=.27, name=name); f.rotation_mode = 'ZYX'; f.data.materials.clear(); f.data.materials.append(g)
    for q in f.children: q.data.materials.clear(); q.data.materials.append(M('cool'))
    b2 = set(P.COL.objects); eyemark(0, 0, D*.5+D*.62*.55, .8, M('silver'), 0)
    for o in set(P.COL.objects)-b2: o.parent = f; o.matrix_parent_inverse = Matrix.Translation(-Vector(f.location))
    moved(before, Matrix.Translation((X, -Y, Z)) @ Matrix.Rotation(R(90), 4, 'X')); return f
def radiator():
    coll('rad'); RX, RY, L, H, z0 = (AIO[k] for k in 'xylhz')
    box(RX, RY, z0, L, .95, .3, M('cool'), .05); box(RX, RY, z0+H-.3, L, .95, .3, M('cool'), .05); box(RX-.5, RY, z0, .55, .95, H, M('cool'), .1); box(RX+L-.05, RY, z0, .95, .95, H, M('cool'), .1)
    fins = Heap(); [fins.box(RX+.1+i*.207, RY+.08, z0+.3, .05, .8, H-.6, M('cool2')) for i in range(79)]; fins.make()
    label('OPTI', RX+L+.42, RY+.96, z0+H-.9, .42, M('sticker'), lie='y')
    box(RX+L+.12, RY+.945, 2.9, .6, .012, 1.0, M('pcbw'), .003); [box(RX+L+.18, RY+.955, 3.05+k*.13, .48-.12*(k % 3), .005, .045, M('dark'), 0) for k in range(6)]
    for z in (z0+.15, z0+H-.15): [cyl(RX+.35+k*2.7, RY+.96, z, .08, .04, M('silver'), .01, 24, axis='y') for k in range(7)]
    for k in range(2): cyl(RX+L+.45, RY+1.35, 1.0+k*.85, .35, .12, M('frame'), .03, axis='y'); cyl(RX+L+.45, RY+1.05, 1.0+k*.85, .32, .4, M('silver'), .05, axis='y')
    return [stand(5.4, (RX+2.75+i*5.5, RY+.95, z0+H/2), f'fan_rad{i}') for i in range(3)]
def tubes(up=0):
    # Кінець біля помпи йде за нею на up, кінець біля радіатора стоїть, між ними згин.
    coll('tubes'); y0 = AIO['cy']-FACE/2; ex, ry = AIO['x']+AIO['l']+.45, AIO['y']
    for k, (x, z) in enumerate(TUBES):
        o = .55*k
        pts = [(x, y0, z, 1), (x+.05, y0-.75, z+.05, 1), (x+1.2+o*.6, .75+o*.3, z+.75, .82), (x+4.6, -.15+o*.45, z+1.25-k*.2, .5), (x+8.4, -.45+o*.45, z+.95-k*.25, .22), (ex-1.8, -.4+o*.3, 1.35+k*.8, .04), (ex-.35, -.75+o*.1, 1.05+k*.85, 0), (ex, ry+1.5, 1.0+k*.85, 0), (ex, ry+1.0, 1.0+k*.85, 0)]
        P.tube([(a, b, c+up*w) for a, b, c, w in pts], .26, M('hose'))
