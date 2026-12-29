# Ноутбук за зразками справжніх: корпус без верхньої панелі, спільне охолодження процесора й відеокарти, два SO-DIMM, два M.2, батарея.
# Завіса — край y = 0, екран дивиться на глядача. Матеріали, світло й камера — ті самі, що в real.py.
# 1) текстура плати й картинка екрана: py -3.12 laptop.py tex D:/opti-3d/out/laptop/tex D:/opti-3d/out/eye1/00.png
# 2) кадри: blender -b --factory-startup -P laptop.py -- D:/opti-3d/out/laptop <кадри через кому> <якість> <ширина>
#    кадр — all, cpu:0.4, ram0:1, bat:1…, film:0:320 (усі деталі по черзі) або check (перетини деталей і деталі на доріжках)
#    CAM=x,y,z,ширина — свій ракурс, AS — імʼя файла, CLEAN=1 — темний екран без ока
import sys, os, math, random
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__))); import lanes
W, D, Z = 22, 15, .16            # корпус; верх плати
BX, BY, BW, BD = .8, .7, 20.4, 10.2   # плата
RAMX, RAMY = 5.55, (6.3, 8.6)    # гнізда памʼяті
NVX, NVY = 14.25, (6.75, 8.95)   # гнізда накопичувачів
CPU, GPU = (8.45, 3.1), (13.4, 3.1)
SCR, SCR_R = (.45, .45, 21.1, 10.9), .55   # екран: x, y від верху кришки, ширина, висота; радіус кутів (корпус 1.0 − рамка .45)
SCORE = (3.35, 9.75, 1.78, .76, .26)

# ——— Доріжки сигналів: група, колір (0 — дані, 1 — живлення), точки. Кінці — під контактами деталей ———
def tracks():
    o = []; cut, jog = lanes.cut, lanes.jog; add = lambda g, c, p: o.append(dict(g=g, c=c, p=[(round(x, 3), round(y, 3)) for x, y in p]))
    for i in range(16): add('ram', 0, jog(7.47+.13*i, 3.95, 6.05+.287*i, 6.36, 4.95, 'y'))
    for i in range(5): x, X = 10.22+.08*i, 11.2+.07*i; add('ram', 0, [*jog(x, 3.7, X, 8.4, 5.5, 'y')[:3], (X, 8.62+.07*i-.08), (X-.08, 8.62+.07*i), (10.9, 8.62+.07*i)])
    for i in range(6): add('nvme', 0, cut([(11.18-.08*i, 3.7), (11.18-.08*i, 5.02+.08*i), (13.97-.08*i, 5.02+.08*i), (13.97-.08*i, 6.95+.18*i), (14.35, 6.95+.18*i)], .16))
    for i in range(6): add('nvme', 0, jog(13.35, 9.12+.1*i, 14.35, 9.15+.18*i, 13.5))
    for i in range(6): add('gpu', 0, cut([(14.1+.09*i, 4.6), (14.1+.09*i, 6.58-.095*i), (20.6, 6.58-.095*i)], .3))
    for i in range(6): add('power', 1, jog(11.86+.27*i, 6.35, 11.62+.09*i, 10.4, 6.7, 'y'))
    for i in range(6): add('sys', int(i % 3 == 2), [(13.35, 8.28+.09*i), (20.6, 8.28+.09*i)])
    for i in range(5): add('sys', 0, cut([(6.95, 3.55+.09*i), (5.62+.07*i, 3.55+.09*i), (5.62+.07*i, 5.94+.07*i), (2.25+.2*i, 5.94+.07*i), (2.25+.2*i, 6.55)], .1))
    for i in range(4): add('power', 1, jog(1.5, 9.0+.1*i, 4.05, 7.85+.13*i, 2.75+.04*i))
    for i in range(5): add('sys', 0, jog(4.12+.15*i, 8.3, 3.62+.3*i, 9.9, 8.75, 'y'))
    return o
lanes.L['lap2'] = tracks()

if 'tex' in sys.argv[1:2]:
    from PIL import Image, ImageDraw
    out, eye = sys.argv[2:4]; os.makedirs(out, exist_ok=True); K = 200; random.seed(7)
    PCB, C1, C2, LANE, SILK, GOLD = (26, 30, 37), (42, 48, 58), (48, 55, 66), (98, 111, 130), (150, 162, 180), (214, 178, 104)
    im = Image.new('RGB', (int(BW*K), int(BD*K)), PCB); d = ImageDraw.Draw(im); bump = Image.new('L', im.size, 110); b = ImageDraw.Draw(bump)
    def line(pts, w, c, via, h=150):
        p = [((x-BX)*K, (y-BY)*K) for x, y in pts]; q = max(2, int(w*K)); d.line(p, fill=c, width=q, joint='curve'); b.line(p, fill=h, width=q, joint='curve')
        if via:
            for x, y in (p[0], p[-1]):
                for r, c2, h2 in ((.05*K, GOLD, 170), (.022*K, (96, 104, 116), 40)): d.ellipse((x-r, y-r, x+r, y+r), fill=c2); b.ellipse((x-r, y-r, x+r, y+r), fill=h2)
    for _ in range(190):
        x, y = random.uniform(BX+.4, BX+BW-.4), random.uniform(BY+.3, BY+BD-.4); l = random.uniform(.3, 1.3); s = random.choice([-1, 1]); t = random.uniform(.1, .4)
        line([(x, y), (x+l, y), (x+l+t, y+s*t)] if random.random() < .5 else [(x, y), (x, y+l), (x+s*t, y+l+t)], .03, random.choice([C1, C2]), random.random() < .5)
    for l in lanes.L['lap2']: line(l['p'], .17, PCB, False, 110)
    for l in lanes.L['lap2']: line(l['p'], .034, LANE, True)
    for x, y, w, h in ((RAMX+.2, RAMY[0]+.5, 5, 1.6), (RAMX+.2, RAMY[1]+.5, 5, 1.6), (NVX+.5, NVY[0]+.02, 4.5, 1.31), (NVX+.5, NVY[1]+.02, 4.5, 1.31)): d.rectangle([(x-BX)*K, (y-BY)*K, (x+w-BX)*K, (y+h-BY)*K], outline=SILK, width=4)
    im.save(f'{out}/lap2.png'); bump.save(f'{out}/lap2-bump.png')
    e = Image.open(eye).convert('RGB'); w, h = e.size; k = h-int(w*SCR[3]/SCR[2]); e.crop((0, k//2, w, h-k//2)).resize((2090, int(SCR[3]*100)), Image.LANCZOS).save(f'{out}/screen.png'); sys.exit()

import bpy
from mathutils import Matrix, Vector
import setup as S, parts as P, real as Q
from real import box, cyl, tube, plate, rrect, label, screw, coll, add, finish, arc, eyemark, moved, grad, group, put, span, Heap, M, R, near
P.MATS.update(pipe=('78828f', 1, .36, 0, 0, .12), shell=('8d96a2', 1, .4, 0, 0, .15), smoke=('39414d', .2, .3, .3), subs=('1a2c33', 0, .35, .4), membr=('0f1217', 0, .7), mat2=('1b1e25', 0, .55, .1, 0, 0, .1), wire=('0d0f13', 0, .45, .3), wire2=('767f8b', 0, .5, .2), wirer=('b8323a', 0, .45, .2), ink=('aeb8c6', 0, .6), print=('e8ecf2', 0, .6))

def frame(out, inn, z, h, m, bev=.04):
    # Рамка: контур із прорізом довільної форми
    o = plate(out, z, h, m, (), bev); s = o.data.splines.new('POLY'); s.points.add(len(inn)-1); s.use_cyclic_u = True
    for q, (x, y) in zip(s.points, inn): q.co = (x, -y, 0, 1)
    return o
def bent(pts, r, step=.07):
    # Ламана зі скругленими кутами — середина плескатої трубки
    out = [Vector(pts[0])]
    for a, b, c in zip(pts, pts[1:], pts[2:]):
        a, b, c = Vector(a), Vector(b), Vector(c); u, v = (a-b).normalized(), (c-b).normalized(); half = u.angle(v)/2; t = r/math.tan(half); m = b+(u+v).normalized()*r/math.sin(half); p, q = b+u*t-m, b+v*t-m
        ang = p.angle_signed(q); n = max(4, int(abs(ang)*r/step)); out += [m+Vector((p.x*math.cos(-ang*k/n)-p.y*math.sin(-ang*k/n), p.x*math.sin(-ang*k/n)+p.y*math.cos(-ang*k/n))) for k in range(n+1)]
    out.append(Vector(pts[-1])); fine = [out[0]]
    for q in out[1:]:
        p = fine[-1]; n = max(1, int((q-p).length/.12)); fine += [p+(q-p)*k/n for k in range(1, n+1)]
    return [q for k, q in enumerate(fine) if not k or (q-fine[k-1]).length > 1e-4]
def flat(path, w, h, z, m, off=0, pinch=.45):
    # Сплющена теплова трубка: скруглений переріз, кінці затиснуті, як на заводі
    n = len(path); T = [(path[min(k+1, n-1)]-path[max(k-1, 0)]).normalized() for k in range(n)]; c = [p+Vector((-t.y, t.x))*off for p, t in zip(path, T)]; L = [0]
    for a, b in zip(c, c[1:]): L.append(L[-1]+(b-a).length)
    v, f = [], []; sec = [(math.copysign(abs(math.cos(a))**.55, math.cos(a)), math.copysign(abs(math.sin(a))**.38, math.sin(a))) for a in [k*math.tau/40 for k in range(40)]]
    for p, t, l in zip(c, T, L):
        e = min(l, L[-1]-l); k = min(1, .42+.58*(e/pinch)) if pinch else 1; g = min(1, .3+.7*(e/pinch)**.7) if pinch else 1
        for a, b in sec: q = p+Vector((-t.y, t.x))*a*w/2*k; v.append((q.x, -q.y, z+h/2*(b*g-(1-g)*.9)))
    N = len(sec)
    for i in range(n-1): f += [(i*N+j, i*N+(j+1) % N, (i+1)*N+(j+1) % N, (i+1)*N+j) for j in range(N)]
    f += [tuple(range(N))[::-1], tuple(range((n-1)*N, n*N))]; me = bpy.data.meshes.new('pipe'); me.from_pydata(v, [], f); me.materials.append(m); me.update(); o = bpy.data.objects.new('pipe', me); P.COL.objects.link(o)
    for q in me.polygons: q.use_smooth = len(q.vertices) == 4
    return o
def bolt(name, x, y, z, r=.17):
    # Невипадний гвинт із насіченою голівкою; стрижень видно, коли він викручений
    coll(name); b = set(P.COL.objects); cyl(x, y, z-.34, r*.45, .36, M('silver'), .01, 24); [cyl(x, y, z-.32+k*.055, r*.56, .025, M('steel2'), .008, 24) for k in range(5)]; cyl(x, y, z, r, .1, M('steel2'), .02, 48)
    h = Heap(); [h.box(x+r*math.cos(a)-.01, y+r*math.sin(a)-.01, z+.02, .02, .02, .06, M('dark')) for a in [k*math.tau/20 for k in range(20)]]; h.make()
    cyl(x, y, z+.095, r*.74, .012, M('silver'), .004, 40); [box(x-r*.55, y-.02, z+.1, r*1.1, .04, .012, M('dark'), 0, q) for q in (45, -45)]; group(name, b, (x, y, z))
def stand(x, y, z0, z1, r=.17):
    # Латунна стійка з різьбою: сюди йде гвинт
    cyl(x, y, z0, r*1.35, .03, M('silver'), .008, 48); cyl(x, y, z0, r, z1-z0, M('brass'), .02, 6); cyl(x, y, z1-.005, r*.8, .01, M('goldcap'), .002, 40); cyl(x, y, z1+.001, r*.5, .008, M('dark'), 0, 32)
def cutout(o, boxes):
    # Справжні прорізи: гнізда збоку, місце під завіси
    bpy.context.view_layer.objects.active = o; bpy.ops.object.select_all(action='DESELECT'); o.select_set(True); bpy.ops.object.convert(target='MESH'); o = bpy.context.object
    for (x, y, z, w, d, h, r) in boxes:
        c = cyl(x+w/2, y, z, r, w, M('dark'), 0, 48, axis='x') if r else box(x, y, z, w, d, h, M('dark'), 0)
        m = o.modifiers.new('c', 'BOOLEAN'); m.operation = 'DIFFERENCE'; m.solver = 'EXACT'; m.object = c; bpy.context.view_layer.objects.active = o; bpy.ops.object.modifier_apply(modifier='c'); bpy.data.objects.remove(c)
    bpy.context.view_layer.objects.active = o; o.select_set(True); bpy.ops.object.shade_smooth_by_angle(angle=R(20)); return o

# ——— Корпус ———
PORTS = (('hdmi', 6.22, .98, .3), ('usbc', 7.52, .56, .2), ('usba', 8.3, .94, .38), ('jack', 9.72, .32, .32))  # правий бік: y, ширина, висота
BOSS = ((.88, .88), (21.12, .88), (.82, 10.1), (21.18, 5.8), (.88, 14.12), (21.12, 14.12), (7.2, 14.3), (14.8, 14.3))
HINGE = ((2.0, 2.5), (17.5, 2.5))
def shell(x, y, w, d, h, side):
    # Штампований екран гнізда: шов посередині, два пружинні язички, лапки в платі
    box(x, y, Z, w, d, h, M('shell'), .035); T = Z+h; g = Heap(); a = x+w*.2; n = 2 if d > .7 else 1; g.box(x+.03, y+d/2-.005, T-.001, w-.06, .01, .004, M('dark'))
    for k in range(n): c = y+d*(.27+.46*k) if n > 1 else y+d*.5; [g.box(a, c+q-.007, T-.001, w*.45, .014, .005, M('dark')) for q in (-.09, .09)]; g.box(a+(w*.45 if side < 0 else -.014), c-.097, T-.001, .014, .194, .005, M('dark')); g.box(a+w*.1, c-.05, T, w*.25, .1, .012, M('shell'))
    for k in range(3): [g.box(x+.12+k*w*.33, q, Z-.002, .1, .05, .1, M('tin')) for q in (y-.03, y+d-.02)]
    g.make()
def strip(x, y, z, w, d, h, level, m):
    # Смуга рівня: димчаста, запалена частина — окремо (її світить програма)
    box(x, y, z, w, d, h, M('smoke'), min(.02, d*.3))
    if PREVIEW: box(x-.002, y-.002, z, w*level, d+.004, h+.004, M(m), min(.02, d*.3))
def chassis():
    coll('lap'); plate(rrect(0, 0, W, D, 1, 32), -.35, .37, M('blk'), (), .1)
    rim = frame(rrect(0, 0, W, D, 1, 32), rrect(.4, .4, W-.8, D-.8, .6, 24), -.03, .98, M('blk'), .045)
    cutout(rim, [(21.3, y, .26, 1, w, h, 0) for n, y, w, h in PORTS if n != 'jack']+[(21.3, 9.88, .42, 1, 0, 0, .15)]+[(x-.06, -.2, .5, w+.12, .75, .6, 0) for x, w in HINGE]+[(21.3, 1.35+k*.3, .2, 1, .17, .46, 0) for k in range(13)]+[(9.3, 14.4, .72, 3.4, 1, .4, 0), (10.55, -.1, .62, .7, .8, .5, 0)])
    frame(rrect(-.004, -.004, W+.008, D+.008, 1.004, 32), rrect(.1, .1, W-.2, D-.2, .9, 32), .02, .024, M('dark'), .002); box(21.45, 1.2, .1, .02, 4.0, .62, M('dark'), 0)
    frame(rrect(.015, .015, W-.03, D-.03, .985, 32), rrect(.09, .09, W-.18, D-.18, .91, 32), .945, .02, M('metal'), .006)
    frame(rrect(.38, .38, W-.76, D-.76, .56), rrect(.52, .52, W-1.04, D-1.04, .44), 0, .74, M('blk2'), .02)
    h = Heap()
    # Засувки кришки, ребра жорсткості, ніжки гвинтів
    for k in range(17):
        x = 1.9+k*1.13
        if not 9.1 < x < 12.8 and all(abs(x-a) > .5 for a, b in BOSS if b > 14): h.box(x, 14.3, .02, .5, .2, .62, M('mat2')); h.box(x+.12, 14.27, .42, .26, .05, .1, M('dark'))
    for k in range(40): h.box(1.5+k*.49, 14.18, .02, .05, .3, .3, M('mat2'))
    for k in range(4): h.box(.5, 11.0+k*.75, .02, .3, .06, .5, M('mat2')); h.box(21.2, 11.0+k*.75, .02, .3, .06, .5, M('mat2'))
    # Дно під батареєю: ґратка ребер і напрямні
    for k in range(20): h.box(3.15+k*.83, 11.25, .01, .05, 2.6, .045, M('blk2'))
    for k in range(5): h.box(3.05, 11.3+k*.62, .01, 15.9, .05, .045, M('blk2'))
    # Решітка забору повітря під вентиляторами
    for cx in (3.25, 18.75):
        for k in range(23): q = -1.6+k*.145; l = math.sqrt(1.7**2-q*q); h.box(cx-l, 3.95+q, .031, 2*l, .075, .004, M('dark'))
    for cx in (3.25, 18.75): cyl(cx, 3.95, .012, 1.92, .02, M('blk2'), .006, 128); arc(cx, 3.95, .03, 1.8, 0, 359.9, .018, M('metal'), 96); box(cx-.05, 2.2, .03, .1, 3.5, .012, M('blk2'), .003)
    h.make()
    for x, y in BOSS:
        cyl(x, y, 0, .25, .7, M('mat2'), .02, 48); cyl(x, y, .69, .16, .03, M('brass'), .008, 40); cyl(x, y, .722, .09, .008, M('dark'), 0, 32)
        for q in range(0, 360, 60): box(x-.02+.29*math.cos(R(q)), y-.05+.29*math.sin(R(q)), 0, .04, .1, .5, M('mat2'), 0, q+90)
    # Гнізда правого боку: метал, темрява всередині, язичок із контактами
    for n, y, w, t in PORTS:
        if n == 'jack': box(20.75, 9.6, Z, .85, .56, .5, M('slotb'), .05); cyl(21.66, 9.88, .42, .145, .02, M('dark'), 0, 40, axis='x'); a = arc(0, 0, 0, .15, 0, 359.9, .022, M('goldcap'), 40); a.matrix_basis = Matrix.Translation((21.97, -9.88, .42)) @ Matrix.Rotation(R(90), 4, 'Y'); continue
        shell(20.5, y-.06, 1.14, w+.12, t+.18, 1); box(21.63, y-.03, .23, .02, w+.06, t+.06, M('dark'), 0)
        for q in (y+.01, y+w-.035): box(21.64, q, .27, .33, .025, t-.02, M('shell'), .004)
        for q in (.265, .26+t-.03): box(21.64, y+.01, q, .33, w-.02, .025, M('shell'), .004)
        box(21.64, y+w*.16, .26+t*.42, .26, w*.68, t*.2, M('slotb'), .01); g = Heap(); [g.box(21.7, y+w*(.22+.1*k), .26+t*.62, .19, w*.05, .006, M('gold')) for k in range(6)]; g.make()
    # Лівий бік (видно лише зсередини): живлення й USB
    for y, w, t in ((6.6, .94, .42), (7.72, .94, .42)): shell(.5, y, 1.0, w, t, -1)
    box(.5, 8.86, Z, .98, .62, .5, M('slotb'), .06); cyl(1.0, 9.17, .655, .17, .012, M('line'), .003, 40); cyl(1.0, 9.17, .66, .13, .012, M('slotb'), .003, 40)
    # Передня грань: тонка смуга стану
    box(10.2, D-.012, .34, 1.6, .02, .045, M('cyan'), .004)
    # Динаміки: обʼємний корпус, мембрана, гумові втулки з гвинтами
    for s in (0, 1):
        x = 1.18 if not s else 19.42; w = 1.4; X = lambda a: x+a if not s else x+w-a
        plate([(X(.12), 11.15), (X(w-.12), 11.15), (X(w), 11.27), (X(w), 13.0), (X(w-.25), 13.25), (X(w-.25), 13.8), (X(w-.35), 13.9), (X(.1), 13.9), (X(0), 13.8), (X(0), 11.27)][::-1 if s else 1], .03, .5, M('mat2'), (), .06)
        c = X(.68); frame(rrect(c-.42, 11.62, .84, 1.5, .42), rrect(c-.34, 11.7, .68, 1.34, .34), .52, .04, M('steel2'), .012); plate(rrect(c-.35, 11.69, .7, 1.36, .35), .5, .045, M('membr'), (), .015); plate(rrect(c-.2, 11.84, .4, 1.06, .2), .53, .035, M('gloss'), (), .012)
        for q in (11.27, 13.55): box(x+.12, q, .53, w-.35, .14, .012, M('dark'), .004)
        x2 = X(.42); cyl(x2, 13.62, .5, .16, .06, M('coral2'), .02, 40); screw(x2, 13.62, .5, .1)
    tube([(1.5, 11.2, .4), (1.45, 10.95, .42), (1.3, 10.74, .3)], .028, M('wirer')); tube([(1.6, 11.2, .4), (1.56, 10.95, .42), (1.4, 10.74, .3)], .028, M('wire'))
    tube([(20.3, 11.2, .4), (20.35, 10.95, .42), (20.28, 10.72, .3)], .028, M('wirer')); tube([(20.4, 11.2, .4), (20.46, 10.95, .42), (20.38, 10.72, .3)], .028, M('wire'))

def board(tex):
    coll('board'); P.lanes.L['lap'] = lanes.L['lap2']; B = .85
    out = [(5.75, B-.1), (16.25, B-.1), (16.25, 5.75), (16.4, 5.9), (20.45, 5.9), (21.1, 6.55), (21.1, 10.8), (21.0, 10.9), (.9, 10.9), (.8, 10.8), (.8, 10.42), (1.12, 10.42), (1.12, 9.8), (.8, 9.8), (.8, 6.55), (1.3, 5.9), (5.6, 5.9), (5.75, 5.75)]
    SC = ((6.12, 1.1), (15.9, 1.1), (2.05, 10.6), (19.2, 10.6), (5.28, 10.55), (13.82, 10.55)); plate(out, .02, .14, P.pcb(tex, 'lap2', BW, BD, (BX, BY)), [(x, y, .12) for x, y in SC], .012)
    for x, y in SC: cyl(x, y, Z-.01, .24, .02, M('goldcap'), .005, 48); screw(x, y, Z-.02, .15)
    # Місця під кристали: рамка й поле контактів, видно, коли кристал піднято
    h = Heap()
    for (cx, cy), (w, d) in ((CPU, (3.2, 1.7)), (GPU, (2.5, 2.5))):
        x, y = cx-w/2, cy-d/2; frame(rrect(x-.1, y-.1, w+.2, d+.2, .08), rrect(x, y, w, d, .04), Z-.005, .07, M('slotb'), .012); box(x, y, Z-.01, w, d, .015, M('slotb'), 0)
        for i in range(int((w-.2)/.12)):
            for j in range(int((d-.2)/.12)):
                if not (abs(x+.14+i*.12-cx) < .28 and abs(y+.14+j*.12-cy) < .28): h.box(x+.12+i*.12, y+.12+j*.12, Z+.004, .055, .055, .008, M('gold'))
    # Памʼять відеокарти, дроселі й ключі живлення
    def mem(x, y): h.box(x, y, Z, .52, .74, .1, M('gloss')); h.box(x+.1, y+.16, Z+.1, .3, .03, .003, M('chipt')); h.box(x+.1, y+.24, Z+.1, .2, .03, .003, M('chipt'))
    for y in (2.05, 3.05): mem(11.42, y); mem(14.88, y)
    for k in range(4): x = 12.12+k*.58; h.box(x, 1.14, Z, .5, .42, .26, M('slotb')); label('R22', x+.25, 1.35, Z+.262, .15, M('chipt')); h.box(x+.07, .9, Z, .34, .16, .07, M('gloss'))
    for k in range(5): x = 7.0+k*.62; h.box(x, .95, Z, .46, .4, .26, M('slotb')); label('R22', x+.23, 1.15, Z+.262, .15, M('chipt'))
    for k in range(3): x = 11.75+k*.56; h.box(x, 5.92, Z, .48, .46, .3, M('slotb')); label('1R0', x+.24, 6.15, Z+.302, .16, M('chipt'))
    # Чип керування: ніжки з чотирьох боків
    h.box(4.02, 7.52, Z+.02, .86, .86, .1, M('gloss')); h.box(4.2, 7.8, Z+.12, .5, .04, .003, M('chipt')); h.box(4.2, 7.95, Z+.12, .34, .04, .003, M('chipt'))
    for k in range(10): [h.box(4.08+k*.08, q, Z, .035, .07, .04, M('tin')) for q in (7.46, 8.37)]; [h.box(q, 7.58+k*.08, Z, .07, .035, .04, M('tin')) for q in (3.96, 4.87)]
    # Гнізда памʼяті: чорний корпус, ніжки; сталеві бічні тримачі — рухомі
    for i, y in enumerate(RAMY):
        box(RAMX+.2, y, Z, 5.0, .4, .36, M('slotb'), .03); box(RAMX+.28, y+.36, Z+.18, 4.84, .05, .1, M('dark'), 0); [(h.box(RAMX+.32+k*.1, y-.05, Z, .05, .1, .035, M('tin')), h.box(RAMX+.33+k*.1, y+.27, Z+.355, .035, .11, .008, M('dark')), h.box(RAMX+.325+k*.1, y+.385, Z+.2, .04, .03, .05, M('gold'))) for k in range(48)]; label('DDR', RAMX+4.75, y+.13, Z+.362, .13, M('line'))
        for s in (0, 1): x = RAMX+(.02 if not s else 5.2); box(x, y, Z, .18, 1.9, .12, M('slotb'), .02); box(x, y, Z, .18, .5, .36, M('slotb'), .03); box(x+.03, y+1.72, Z, .12, .14, .14, M('silver'), .01)
    # Гнізда накопичувачів зі стійками
    for y in NVY:
        box(NVX, y-.04, Z, .42, 1.43, .32, M('slotb'), .03); box(NVX+.39, y+.02, Z+.18, .035, 1.31, .1, M('dark'), 0); [h.box(NVX-.05, y+.03+k*.07, Z, .1, .035, .035, M('tin')) for k in range(19)]; [h.box(NVX+.24, y+.035+k*.07, Z+.315, .15, .025, .008, M('dark')) for k in range(19)]
        stand(NVX+5.33, y+.675, Z, .36, .17)
    # Стійки охолодження: на платі й на дні біля вентиляторів
    for x, y in COOL[:8]: stand(x, y, Z, .475, .15)
    for x, y in COOL[8:]: cyl(x, y, 0, .24, .1, M('mat2'), .02, 40); stand(x, y, .08, .475, .15)
    # Мережева карта: екран, наклейка, два дроти антени вздовж краю до завіси
    x, y = 2.05, 6.42; box(x-.02, y, Z, 1.42, .34, .3, M('slotb'), .03); box(x, y+.2, .32, 1.38, 1.62, .06, M('pcbk'), .01); box(x+.1, y+.42, .38, 1.18, .96, .1, M('silver'), .03); box(x+.2, y+.54, .48, .74, .7, .006, M('sticker'), .002)
    [h.box(x+.26, y+.6+k*.1, .486, .36-.1*(k % 3 == 1), .04, .002, M('dark')) for k in range(5)]; [h.box(x+.7+(k % 3)*.06, y+.98+(k//3)*.06, .486, .045, .045, .002, M('dark')) for k in range(9) if k not in (4, 5)]
    screw(x+.69, y+1.68, .36, .11)
    for k, m in ((0, 'wire'), (1, 'wire2')): a = x+.24+k*.3; cyl(a, y+1.5, .38, .07, .05, M('gold'), .01, 32); cyl(a, y+1.5, .42, .055, .05, M('silver'), .01, 32); tube([(a, y+1.5, .47), (a-.05, y+1.75, .55), (1.82-.1*k, y+1.62, .5), (1.72-.05*k, 7.0, .72), (1.55-.06*k, 6.42, .66), (.78-.08*k, 5.6, .4), (.7-.08*k, 4.0, .4), (.7-.08*k, 1.6, .4), (.75-.08*k, 1.2, .5)], .03, M(m))
    # Батарейка годинника в плівці
    cyl(2.45, 9.97, Z, .48, .2, M('gloss'), .05); cyl(2.45, 9.97, Z+.19, .36, .012, M('blk2'), .003, 64); tube([(2.9, 10.0, .28), (3.05, 10.2, .32), (3.1, 10.55, .26)], .025, M('wirer')); tube([(2.9, 10.1, .28), (3.0, 10.3, .32), (3.0, 10.58, .26)], .025, M('wire')); h.box(2.92, 10.5, Z, .3, .2, .16, M('pcbw'))
    # Мостовий чип під плоскою пластиною зі знаком
    plate([(12.25, 8.08), (13.2, 8.08), (13.42, 8.3), (13.42, 9.72), (12.47, 9.72), (12.25, 9.5)], Z, .26, M('blk'), (), .04); plate([(12.34, 8.17), (13.16, 8.17), (13.33, 8.34), (13.33, 9.63), (12.51, 9.63), (12.34, 9.46)], Z+.25, .04, M('metal'), (), .012); eyemark(12.83, 8.8, Z+.295, .78, M('line'), 0, .045); box(12.6, 9.36, Z+.285, .5, .05, .01, M('cyan'), .003)
    # Гніздо батареї, шлейфові розʼєми клавіатури й панелі, динаміки
    box(11.42, 10.34, Z, 1.5, .4, .16, M('slotb'), .02); [h.box(11.52+k*.17, 10.42, Z+.16, .08, .24, .012, M('gold')) for k in range(8)]
    for x, w in ((14.35, 1.9), (16.75, 1.3)):
        h.box(x, 10.48, Z, w, .2, .14, M('pcbw')); h.box(x+.04, 10.66, Z, w-.08, .13, .1, M('gloss')); [h.box(x+.08+k*.07, 10.42, Z, .03, .08, .03, M('tin')) for k in range(int((w-.1)/.07))]
    for x in (1.2, 20.2): h.box(x, 10.52, Z, .3, .22, .16, M('pcbw'))
    h.make(); b = set(P.COL.objects); Q.SCORE = SCORE; Q.score(' 98' if PREVIEW else '   '); moved(b, Matrix.Translation((0, 0, Z)))
    # Шлейф екрана: від плати через проріз до завіси
    box(10.5, 1.0, Z, .8, .3, .16, M('slotb'), .02); tube([(10.9, 1.1, .36), (10.9, .85, .72), (10.9, .5, .92), (10.9, .22, 1.02), (10.9, .02, 1.2)], .11, M('hose')); box(10.6, .98, Z+.16, .6, .24, .08, M('dark'), .02)
    bits()

def bits():
    # Дрібнота плати між великими деталями й поза доріжками
    random.seed(5); taken = []; heap = Heap(); hb = lambda x, y, z, *a: heap.box(x, y, z+Z, *a)
    big = [(CPU[0]-1.75, CPU[1]-1, 3.5, 2), (GPU[0]-1.4, GPU[1]-1.4, 2.8, 2.8), (11.4, 2, .6, 1.85), (14.85, 2, .6, 1.85), (12, .8, 2.8, .8), (6.9, .85, 3.2, .6), (11.7, 5.85, 1.75, .6), (3.9, 7.4, 1.1, 1.1), (.4, 6.4, 1.2, 3.2), (.5, 9.7, .72, .8), (11.55, .8, .5, 1.2), (2, 6.35, 1.5, 2.05), (1.4, 6, .7, 2.5), (1.9, 9.4, 1.4, 1.4), (12.2, 8, 1.3, 1.8), (11.3, 10.25, 1.7, .6), (14.3, 10.35, 2, .5), (16.7, 10.35, 1.4, .5), (1.15, 10.45, .4, .4), (20.1, 10.45, .5, .4), (3.3, 9.7, 1.9, .85), (10.4, .8, 1, .6), (20.4, 6, .8, 4.2)]
    big += [(RAMX-.25, y-.06, 5.9, 2.15) for y in RAMY]+[(NVX-.06, y-.06, 5.8, 1.48) for y in NVY]+[(x-.28, y-.28, .56, .56) for x, y in COOL[:8]]+[(x-.26, y-.26, .52, .52) for x, y in ((6.12, 1.1), (15.9, 1.1), (2.05, 10.6), (19.2, 10.6), (5.28, 10.55), (13.82, 10.55))]
    def free(x, y, w, d, g=.045):
        if not ((x > 5.85 and x+w < 16.15 and y > .85 or x > .95 and x+w < 20.95 and y > 6.05) and y+d < 10.82): return False
        if any(x < a+c+g and x+w > a-g and y < b+e+g and y+d > b-g for a, b, c, e in big+taken): return False
        n, m = int(w/.1)+1, int(d/.1)+1; return not any(near(x+w*i/n, y+d*j/m, .07, 'lap2') for i in range(n+1) for j in range(m+1))
    def two(x, y, l, w, h, body, turn):
        a, b = (w, l) if turn else (l, w); hb(x, y, 0, a, b, h, M(body)); e = l*.22
        for k in (0, l-e): hb(x-.004+(0 if turn else k), y-.004+(k if turn else 0), 0, (a if turn else e)+.008, (e if turn else b)+.008, h+.008, M('tin'))
    def chip(x, y, w, d):
        hb(x, y, .02, w, d, .09, M('gloss')); hb(x+.05, y+.05, .11, .04, .04, .003, M('pcbw'))
        for k in range(int(w/.085)-1): [hb(x+.06+k*.085, q, 0, .035, .06, .04, M('tin')) for q in (y-.05, y+d-.01)]
        for k in range(2): hb(x+w*.25, y+d*(.42+k*.2), .11, w*(.5-.14*k), .03, .003, M('chipt'))
    def some(w, d, f, n, area=(.9, .8, 20.2, 10)):
        for _ in range(900):
            if n <= 0: return
            x, y = random.uniform(area[0], area[0]+area[2]), random.uniform(area[1], area[1]+area[3])
            if free(x, y, w, d): taken.append((x, y, w, d)); f(x, y); n -= 1
    for w, d, n in ((.62, .5, 3), (.46, .4, 6), (.34, .34, 8)): some(w+.12, d+.14, lambda x, y: chip(x+.06, y+.07, w, d), n)
    some(.44, .4, lambda x, y: (hb(x+.02, y+.02, 0, .4, .36, .2, M('slotb')), hb(x+.13, y+.11, .2, .18, .18, .01, M('edge'))), 7)
    some(.42, .2, lambda x, y: hb(x, y, 0, .4, .18, .1, M('silver')), 4); some(.09, .09, lambda x, y: hb(x, y, 0, .08, .08, .05, M('cyan')), 4)
    for _ in range(12000):
        n, turn, l = random.choice((2, 3, 4, 6)), random.random() < .5, random.choice((.11, .14, .19)); w = l*.55; st = w+.06; body = random.choice(('ceram', 'ceram', 'gloss', 'dark')); W2, D2 = (st*n, l) if turn else (l, st*n); x, y = random.uniform(.9, 21), random.uniform(.8, 10.8)
        if free(x, y, W2, D2, .025): taken.append((x, y, W2, D2)); [two(x+(k*st if turn else 0), y+(0 if turn else k*st), l, w, l*.42, body, turn) for k in range(n)]
    heap.make()

# ——— Екран ———
LH, TILT = 11.8, -14  # висота кришки й нахил
def lid(art=None):
    coll('lid'); T = Matrix.Translation((0, .13, 1.03)) @ Matrix.Rotation(R(90+TILT), 4, 'X') @ Matrix.Translation((0, LH, 0)); b = set(P.COL.objects)
    plate(rrect(0, 0, W, LH, 1, 32), 0, .26, M('blk'), (), .07); frame(rrect(.03, .03, W-.06, LH-.06, .97, 32), rrect(.12, .12, W-.24, LH-.24, .88, 32), .25, .03, M('metal'), .01); frame(rrect(.14, .14, W-.28, LH-.28, .86), rrect(.24, .24, W-.48, LH-.48, .76), .25, .055, M('membr'), .02)
    plate(rrect(.26, .26, W-.52, LH-.52, .74), .25, .035, M('gloss'), (), .01)
    x, y, w, h = SCR; me = bpy.data.meshes.new('screen'); o = rrect(x, y, w, h, SCR_R, 24); me.from_pydata([(a, -b, .29) for a, b in o], [], [tuple(range(len(o)))[::-1]]); uv = me.uv_layers.new()
    for l in me.loops: q = o[l.vertex_index]; uv.data[l.index].uv = ((q[0]-x)/w, 1-(q[1]-y)/h)
    s = bpy.data.objects.new('screen', me); P.COL.objects.link(s); me.materials.append(Q.screen())
    p = s.data.materials[0].node_tree.nodes; p['art'].image = bpy.data.images.load(art) if art else bpy.data.images.new('black', 4, 4); p['Principled BSDF'].inputs['Emission Strength'].default_value = .95 if art else 0; p['Principled BSDF'].inputs['Base Color'].default_value = P.hexc('07090d'); p['Principled BSDF'].inputs['Roughness'].default_value = .3
    cyl(W/2, .37, .285, .055, .008, M('glass'), .002, 40); cyl(W/2, .37, .29, .028, .006, M('blk2'), 0, 24); cyl(W/2+.3, .37, .285, .018, .006, M('led'), 0, 16); [cyl(W/2+q, .37, .285, .016, .004, M('dark'), 0, 12) for q in (-1.2, -1.12, 1.12, 1.2)]
    label('OPTI', W/2, LH-.34, .29, .14, M('line'))
    for q in (.6, W-1.1): box(q, .24, .29, .5, .05, .02, M('membr'), .008); box(q, LH-.31, .29, .5, .05, .02, M('membr'), .008)
    moved(b, T); quad = [T @ Vector((a, -b, .29)) for a, b in ((x, y), (x+w, y), (x+w, y+h), (x, y+h))]
    for q, l in HINGE: cyl(q+l/2, .19, .86, .26, l, M('blk2'), .04, 64, axis='x'); [cyl(q+a, .19, .86, .268, .05, M('metal'), .008, 64, axis='x') for a in (.35, l-.35)]
    return [(round(v.x, 3), round(-v.y, 3), round(v.z, 3)) for v in quad]

# ——— Охолодження: один вузол на процесор і відеокарту ———
COOL = [(7.2, 1.72), (9.7, 1.72), (7.2, 4.42), (9.7, 4.42), (11.78, 1.72), (14.74, 1.66), (11.78, 4.75), (15.05, 4.75), (1.33, 5.57), (5.17, 5.57), (16.83, 5.57), (20.67, 5.57)]
def impeller(x, y, z, r, name):
    # Відцентрове колесо: 36 тонких лопатей довкола широкої маточини; повторює себе що 10°
    import bmesh
    bm = bmesh.new(); n = 36; h = .52
    for k in range(n):
        g = []
        for i in range(9): t = i/8; q = r*(.55+.42*t); a = k*math.tau/n-.5*t*t; g.append([bm.verts.new((q*math.cos(a), q*math.sin(a), v)) for v in (0, h-.06*(1-t))])
        for i in range(8): bm.faces.new((g[i][0], g[i+1][0], g[i+1][1], g[i][1]))
    me = bpy.data.meshes.new(name); bm.to_mesh(me); bm.free(); o = bpy.data.objects.new(name, me); P.COL.objects.link(o); me.materials.append(M('bladeb')); o.location = (x, -y, z); s = o.modifiers.new('s', 'SOLIDIFY'); s.thickness = .035; s.offset = 0
    for p in me.polygons: p.use_smooth = True
    b = set(P.COL.objects); cyl(x, y, z-.01, r*.585, h+.02, M('blk'), .09); cyl(x, y, z+h+.005, r*.44, .02, M('gloss'), .006, 96); arc(x, y, z+h+.025, r*.44, 0, 359.9, .016, M('silver'), 64); eyemark(x, y, z+h+.03, .66, M('sticker'), 0, .06)
    cyl(x, y, z-.015, r*.97, .03, M('bladeb'), .01, 96)
    for q in set(P.COL.objects)-b: q.parent = o; q.matrix_parent_inverse = Matrix.Translation(-Vector(o.location))
    return o
def cooler():
    coll('lcool'); fans = []; f = Heap()
    for i, cx in enumerate((3.25, 18.75)):
        x0, x1, y0, y1, r = cx-2.2, cx+2.2, 1.88, 5.84, 1.72; cy = 3.95
        shape = lambda e: [(x0+e, y0+e), (x1-e, y0+e)]+[(x1-r+(r-e)*math.cos(R(a)), y1-r+(r-e)*math.sin(R(a))) for a in range(0, 91, 6)]+[(x0+r+(r-e)*math.cos(R(a)), y1-r+(r-e)*math.sin(R(a))) for a in range(90, 181, 6)]
        plate(shape(0), .07, .06, M('blk2'), (), .015); frame(shape(0), shape(.09), .12, .7, M('blk'), .02); plate(shape(-.02), .8, .09, M('blk'), [(cx, cy, 1.62)], .025)
        # Накладка кожуха з канавкою, кільце підсвітки, дрібні гвинти
        frame(shape(.14), [(cx+1.86*math.cos(a), cy+1.86*math.sin(a)) for a in [k*math.tau/120 for k in range(120)]], .885, .02, M('blk2'), .006)
        arc(cx, cy, .895, 1.7, 0, 359.9, .075, M('gloss'), 96)
        for j in range(12): arc(cx, cy, .945, 1.7, j*30, j*30+19, .036, M('cyan')); arc(cx, cy, .945, 1.7, j*30+21.5, j*30+27.5, .036, M('mag'))
        for a, b in ((x0+.28, y0+.28), (x1-.28, y0+.28)): screw(a, b, .84, .085)
        label('OPTI', x0+.92, y0+.3, .908, .2, M('line')); fans.append(impeller(cx, cy, .18, 1.56, f'fan_lap{i}'))
        # Вуха кріплення
        for a in (x0+.28, x1-.28):
            s = 1 if a < cx else -1; plate(rrect(a-.24, y1-.51, .48, .48, .23), .478, .07, M('blk2'), [(a, y1-.27, .1)], .012); box(a+s*.25-.24, y1-.27-.25-.24, .478, .48, .48, .07, M('blk2'), .012, 45)
        # Ребра видуву
        a = 1.42 if not i else 16.42; [(f.box(a+k*.1, .53, .09, .03, 1.32, .47, M('fin')), f.box(a+k*.1, 1.46, .5, .03, .39, .3, M('fin'))) for k in range(42)]; box(a-.03, .53, .05, 4.24, 1.32, .035, M('metal'), .01)
    f.make()
    # Чорні штамповані пластини з вухами під гвинти; номери — порядок відкручування
    cp = [(6.95, 1.42), (7.5, 1.42), (7.7, 1.62), (9.2, 1.62), (9.4, 1.42), (9.95, 1.42), (10.1, 1.57), (10.1, 4.6), (9.95, 4.75), (6.95, 4.75), (6.8, 4.6), (6.8, 1.57)]
    gp = [(11.5, 1.42), (12.1, 1.42), (12.3, 1.62), (14.25, 1.62), (14.45, 1.36), (15.0, 1.36), (15.5, 1.95), (15.5, 4.95), (15.35, 5.1), (11.5, 5.1), (11.35, 4.95), (11.35, 1.57)]
    for o, n, idx in ((cp, 'CPU', (0, 1, 2, 3)), (gp, 'GPU', (4, 5, 6, 7))):
        plate(o, .478, .09, M('mat2'), [(*COOL[k], .1) for k in idx], .015); [arc(*COOL[k], .568, .2, 0, 359.9, .012, M('metal'), 48) for k in idx]
        cx = CPU[0] if n == 'CPU' else GPU[0]; label(n, cx, 4.46 if n == 'CPU' else 4.83, .57, .3, M('ink'))
        for j, k in enumerate(idx): x, y = COOL[k]; label(str(k+1), x+(.34 if j % 2 == 0 else -.34), y, .57, .2, M('line'))
        strip(cx-.72, 1.78, .565, 1.44, .15, .05, .32 if n == 'CPU' else .43, 'cool_on')
        for s in (-1, 1): box(cx+s*(1.32 if n == 'CPU' else 1.6)-.02, 2.15, .565, .04, 1.9, .015, M('blk2'), .005)
    box(CPU[0]-1.15, CPU[1]-.55, .405, 2.3, 1.1, .08, M('copper'), .015); box(GPU[0]-.8, GPU[1]-.8, .405, 1.6, 1.6, .08, M('copper'), .015)
    # Дві довгі трубки через обидва кристали, третя — коротка перемичка
    p = bent([(1.3, .75), (6.1, .75), (7.25, 2.72), (14.85, 2.72), (16.0, .75), (20.7, .75)], .75); flat(p, .43, .2, .67, M('pipe')); flat(p, .43, .2, .67, M('pipe'), .48)
    flat(bent([(7.1, 3.88), (10.2, 3.88), (10.75, 4.28), (15.2, 4.28)], .5), .43, .2, .67, M('pipe'))
    # Стяжки поверх трубок
    for x in (10.72,): plate([(x-.3, 2.44), (x+.3, 2.44), (x+.3, 3.48), (x-.3, 3.48)], .768, .03, M('blk2'), (), .01); eyemark(x, 2.96, .803, .44, M('line'), 0, .06)
    P.COL = bpy.data.collections['lcool']; group('lcool', set())
    for k, (x, y) in enumerate(COOL): bolt(f'cb{k}', x, y, .57 if k < 8 else .55, .15)
    return fans
def chips():
    # Кристали на підкладках. У процесора два: обчислення й вбудована графіка
    h = Heap(); coll('lcpu'); (cx, cy), w, d = CPU, 3.12, 1.62; x, y = cx-w/2, cy-d/2; plate([(x+.1, y), (x+w, y), (x+w, y+d), (x, y+d), (x, y+.1)], .185, .09, M('subs'), (), .012)
    frame(rrect(x+.07, y+.07, w-.14, d-.14, .06), rrect(x+.2, y+.2, w-.4, d-.4, .04), .27, .035, M('steel2'), .01); box(cx-1.05, cy-.45, .27, 1.3, .9, .13, M('nickel'), .015); box(cx+.32, cy-.45, .27, .7, .9, .13, M('nickel'), .015)
    for k in range(8): [h.box(cx-1.1+k*.28, q, .275, .12, .07, .05, M('ceram')) for q in (y+.24, y+d-.31)]
    h.box(x+.04, y+d-.12, .275, .08, .08, .003, M('gold')); h.make(); group('lcpu', set())
    h = Heap(); coll('lgpu'); (cx, cy), w = GPU, 2.42; x, y = cx-w/2, cy-w/2; plate([(x+.1, y), (x+w, y), (x+w, y+w), (x, y+w), (x, y+.1)], .185, .09, M('subs'), (), .012); frame(rrect(x+.06, y+.06, w-.12, w-.12, .06), rrect(x+.2, y+.2, w-.4, w-.4, .04), .27, .035, M('steel2'), .01)
    box(cx-.65, cy-.65, .27, 1.3, 1.3, .13, M('nickel'), .015)
    for k in range(7): [h.box(cx-.8+k*.25, q, .275, .13, .07, .05, M('ceram')) for q in (y+.28, y+w-.35)]; [h.box(q, cy-.8+k*.25, .275, .07, .13, .05, M('ceram')) for q in (x+.28, x+w-.35)]
    h.make(); group('lgpu', set())

# ——— Памʼять, накопичувачі, батарея ———
def ram(i):
    y0 = RAMY[i]
    for s in (0, 1):  # сталеві тримачі: пружина й гачок за край модуля
        coll(f'clip{i}_{s}'); x = RAMX+.21 if not s else RAMX+5.19; e = 1 if not s else -1; X = lambda a, w: x+a if e > 0 else x-a-w
        box(X(-.1, .045), y0+.52, Z+.125, .045, 1.36, .2, M('shell'), .01); box(X(-.1, .2), y0+1.42, .455, .2, .26, .03, M('shell'), .01); box(X(-.1, .045), y0+1.42, Z+.2, .045, .26, .12, M('shell'), .01); group(f'clip{i}_{s}', set())
    coll(f'lram{i}'); x, y, L, d = RAMX+.25, y0+.22, 4.9, 1.8; h = Heap(); hx = x+2.1
    plate([(x, y), (hx, y), (hx, y+.2), (hx+.1, y+.2), (hx+.1, y), (x+L, y), (x+L, y+d), (x, y+d)], .38, .055, M('pcbk'), (), .008); [h.box(x+.1+k*.083, y+.01, .434, .05, .2, .004, M('gold')) for k in range(57) if not 1.96 < .1+k*.083 < 2.22]
    for a in (.0, L-.17): [h.box(x+a+.03, y+.42+k*.13, .434, .1, .055, .035, M('ceram')) for k in range(4)]
    # Пластина тепловідводу: чорна основа, біла й срібна грані, напис і смуга рівня — як на великій памʼяті
    X, Y = x+.24, y+.27; w = L-.48; q = lambda *p: [(X+a, Y+b) for a, b in p]
    plate(q((.0, .0), (w, .0), (w, 1.32), (w-.12, 1.44), (.12, 1.44), (0, 1.32)), .43, .12, M('blk'), (), .025)
    plate(q((.06, .06), (2.0, .06), (1.2, .92), (.06, .92)), .545, .03, M('wht'), (), .008); plate(q((2.1, .06), (2.42, .06), (1.62, .92), (1.3, .92)), .545, .025, M('steel2'), (), .008); plate(q((2.52, .06), (2.6, .06), (1.8, .92), (1.72, .92)), .545, .025, M('cyan'), (), .006)
    [plate(q((.2+k*.13, .2), (.25+k*.13, .2), (.25+k*.13, .62-k*.05), (.2+k*.13, .62-k*.05)), .57, .012, M('blk2'), (), .002) for k in range(6)]; label('OPTI', X+.44, Y+.78, .578, .17, M('dark'))
    label('RAM', X+3.35, Y+.5, .556, .66, M('glow')); strip(X+.14, Y+1.1, .54, w-.28, .17, .05, .62, 'ram_on'); h.make(); group(f'lram{i}', set())
def nvme(i):
    coll(f'lnvme{i}'); x, y, L, d = NVX+.2, NVY[i], 5.13, 1.35; m = y+d/2; e = x+L; h = Heap()
    notch = [(e+.17*math.cos(a), m+.17*math.sin(a)) for a in [R(270-k*180/16) for k in range(17)]]
    plate([(x, y), (e, y), *notch, (e, y+d), (x, y+d), (x, y+.98), (x+.22, y+.98), (x+.22, y+.9), (x, y+.9)], .365, .055, M('pcbk'), (), .008); arc(e, m, .418, .2, 90, 270, .018, M('gold')); [h.box(x+.01, y+.05+k*.068, .419, .22, .038, .004, M('gold')) for k in range(19) if k not in (12, 13, 14)]
    # Гранований радіатор
    q = lambda *p: [(x+a, y+b) for a, b in p]
    plate(q((.42, .03), (4.2, .03), (4.55, .33), (4.55, 1.02), (4.2, 1.32), (.42, 1.32)), .42, .18, M('blk'), (), .04)
    plate(q((.5, .1), (2.7, .1), (1.95, 1.25), (.5, 1.25)), .59, .06, M('blk2'), (), .018); plate(q((2.9, .1), (4.12, .1), (4.45, .38), (4.45, .97), (4.12, 1.25), (2.15, 1.25)), .59, .05, M('metal'), (), .018)
    [plate(q((.62, .2+k*.14), (2.5-k*.092, .2+k*.14), (2.46-k*.092, .26+k*.14), (.62, .26+k*.14)), .645, .025, M('mag' if k == 6 else 'silver'), (), .005) for k in range(7)]
    label('NVMe', x+3.42, m, .643, .36, M('sticker')); h.box(e-.34, y+.12, .42, .1, .14, .06, M('led')); [h.box(e-.36, y+.95+k*.12, .42, .14, .06, .05, M('ceram')) for k in range(3)]; h.make(); group(f'lnvme{i}', set()); bolt(f'lnvme{i}_bolt', e, m, .42, .19)
BAT = (3.05, 11.12, 15.9, 2.86)
def battery():
    coll('lbat'); x, y, w, d = BAT; h = Heap(); ears = [(x+.62, y+.2), (x+w-.62, y+.2), (x+.62, y+d-.2), (x+w-.62, y+d-.2)]
    # Рамка-лоток із вухами, чотири комірки в чорній плівці
    out = [(x, y), (x+w, y), (x+w, y+d), (x, y+d)]; plate(out, .07, .12, M('mat2'), [(a, b, .22) for a, b in ears], .03)
    [box(a-.21, b-.18, .17, .42, .36, .27, M('mat2'), .04) for a, b in ears]
    left = [(x+1.0, y+.1), (x+4.0, y+.1), (x+4.0, y+d-.1), (x+1.0, y+d-.1), (x+1.0, y+d-.45), (x+.12, y+d-.45), (x+.12, y+.45), (x+1.0, y+.45)]; cells = [left, None, None, [(2*x+w-a, b) for a, b in left[::-1]]]
    for k, o in enumerate(cells): plate(o or rrect(x+4.06+(k-1)*3.92, y+.1, 3.86, d-.2, .08), .15, .43, M('mat2'), (), .07)
    # Друк на плівці: знак, назва, дрібні рядки, позначки
    t = .583; eyemark(x+1.62, y+.98, t, 1.0, M('print'), 0, .05); label('OPTI', x+2.95, y+1.0, t, .5, M('print')); label('Li-ion', x+5.35, y+.92, t, .56, M('print')); label('15.4 V   90 Wh', x+6.95, y+.93, t, .3, M('ink'))
    def lines(a, b, s, *rows):
        # Дрібний друк, вирівняний ліворуч
        for k, r in enumerate(rows): o = label(r, a, y+b+k*s*1.35, t, s, M('chipt')); bpy.context.view_layer.update(); o.location.x += o.dimensions.x/2
    lines(x+1.2, 1.62, .14, 'Rechargeable battery pack', 'Rated capacity 5840 mAh', 'Charge limit 17.4 V', 'Unplug the cable first')
    lines(x+4.6, 1.42, .14, 'Do not open, crush or heat above 60 °C', 'Keep away from water and sharp tools', 'Remove four screws before lifting', 'Replace only with the same type', 'Recycle at a battery collection point')
    lines(x+8.55, .55, .14, 'CELL 1   3.85 V   5840 mAh', 'CELL 2   3.85 V   5840 mAh', 'CELL 3   3.85 V   5840 mAh', 'CELL 4   3.85 V   5840 mAh', 'Pack  4S1P   90 Wh   typical 92 Wh', 'Cycle count is shown in the app')
    random.seed(3); q0, q1 = x+13.0, y+.62; h.box(q0-.12, q1-.12, t-.005, 1.14, 1.14, .006, M('sticker'))
    for a in range(15):
        for b in range(15):
            eye = any(a in range(u, u+4) and b in range(v, v+4) for u, v in ((0, 0), (11, 0), (0, 11))); on = random.random() < .48 if not eye else not ((a % 11) in (1, 2) and (b % 11) in (1, 2) and (a+b) % 2)
            if on: h.box(q0+a*.06, q1+b*.06, t, .061, .061, .004, M('dark'))
    label('+', x+12.2, y+.75, t, .5, M('ink')); label('–', x+12.2, y+1.25, t, .5, M('ink'))
    strip(x+1.3, y+d-.42, .565, w-2.6, .13, .035, .74, 'bar')
    # Плата захисту вздовж заднього краю й колодка, що сідає зверху на гніздо
    h.box(x+7.0, y+.0, .3, 3.4, .1, .22, M('pcbk')); h.make(); box(11.45, 10.33, .335, 1.44, .42, .17, M('slotb'), .03); box(11.55, 10.42, .5, 1.24, .24, .012, M('pcbw'), .003); box(11.62, 10.7, .37, 1.1, .5, .07, M('dark'), .02); [tube([(11.7+k*.16, 10.7, .47), (11.7+k*.16, 10.95, .52), (11.7+k*.16, 11.2, .5)], .045, M('wirer' if k < 3 else 'wire')) for k in range(6)]
    group('lbat', set())
    for k, (a, b) in enumerate(ears): bolt(f'bb{k}', a, b, .44, .15)
def trays():
    coll('board2'); x, y, w, d = BAT  # стійки під батареєю
    for a, b in ((x+.62, y+.2), (x+w-.62, y+.2), (x+.62, y+d-.2), (x+w-.62, y+d-.2)): cyl(a, b, 0, .3, .05, M('mat2'), .015, 48); stand(a, b, .04, .32, .14)

# ——— Як деталі виймаються ———
UP = dict(cool=4.2, chip=1.0, ram=2.5, nvme=2.3, bat=1.9)
def pose(part=None, t=0):
    # t: 0 — на місці, 1 — вийнято; кілька деталей разом — через «+». Спершу гвинти чи тримачі, далі сама деталь
    a = span(t, 0, .38); spin = 900*a
    for n in G: put(n)
    for p in (part or '').split('+'): take(p, t, a, spin)
def take(part, t, a, spin):
    if part in ('cpu', 'gpu'):  # охолодження спільне: піднімається цілим, а під ним — вибраний кристал
        h = UP['cool']*span(t, .32, .82); dy = -.5*span(t, .5, .82); put('lcool', (0, dy, h)); [put(f'cb{k}', (0, dy, .3*a+h), spin) for k in range(len(COOL))]; put('l'+part, (0, 0, UP['chip']*span(t, .68, 1)))
    elif part[:3] == 'ram':
        i = part[3]; o = .16*span(t, 0, .3); put(f'clip{i}_0', (-o, 0, 0)); put(f'clip{i}_1', (o, 0, 0)); put(f'lram{i}', (0, .24*span(t, .25, .5), UP['ram']*span(t, .42, 1)))
    elif part[:4] == 'nvme':
        i = part[4]; put(f'lnvme{i}_bolt', (.5*span(t, .34, .6), 0, .5*a), spin); put(f'lnvme{i}', (.36*span(t, .42, .68), 0, UP['nvme']*span(t, .58, 1)))
    elif part == 'bat': h = UP['bat']*span(t, .38, 1); put('lbat', (0, 0, h)); [put(f'bb{k}', (0, 0, .3*a+h), spin) for k in range(4)]
G = Q.G; PREVIEW = True
P.MATS['cool_on'] = P.MATS['bar']
def build(tex, art=None):
    chassis(); board(tex); trays(); quad = lid(art); chips(); fans = cooler(); [ram(i) for i in (0, 1)]; [nvme(i) for i in (0, 1)]; battery(); return quad, fans

def check(moved_only=()):
    from mathutils.bvhtree import BVHTree
    bpy.context.view_layer.update(); g = bpy.context.evaluated_depsgraph_get(); trees = {}
    for c in bpy.data.collections:
        for o in c.objects:
            e = o.evaluated_get(g); me = e.to_mesh()
            if not me or not me.polygons: continue
            vs = [e.matrix_world @ v.co for v in me.vertices]; trees.setdefault(c.name, []).append((o, vs, BVHTree.FromPolygons(vs, [p.vertices for p in me.polygons]), Vector(map(min, zip(*vs))), Vector(map(max, zip(*vs)))))
    names = list(trees)
    for i, a in enumerate(names):
        for b in names[i+1:]:
            if moved_only and (a.startswith(moved_only) == b.startswith(moved_only) or 'floor' in (a, b)): continue
            for oa, _, ta, la, ha in trees[a]:
                for ob, _, tb, lb, hb in trees[b]:
                    if any(la[k] > hb[k] or lb[k] > ha[k] for k in range(3)): continue
                    hit = ta.overlap(tb)
                    if hit: q = [max(la[k], lb[k]) for k in range(3)]; r = [min(ha[k], hb[k]) for k in range(3)]; print('CUT', a, b, oa.data.materials[0].name, ob.data.materials[0].name, len(hit), [round(v*(-1 if k == 1 else 1), 2) for k, v in enumerate(q)], [round(r[k]-q[k], 3) for k in range(3)])
    if moved_only: return
    # Деталі на доріжках: усе, що лежить на платі, крім кінців
    seen = {}
    for c in ('board', 'lcpu', 'lgpu'):
        for o, vs, *_ in trees[c]:
            if any(m and m.name.startswith('pcb_') for m in o.data.materials): continue
            for v in ([[q.co for q in o.data.vertices[k:k+8]] for k in range(0, len(o.data.vertices), 8)] if o.name.startswith('bits_') else [vs]):
                x0, x1, y0, y1, z = min(p.x for p in v), max(p.x for p in v), min(-p.y for p in v), max(-p.y for p in v), min(p.z for p in v)
                if z > .3 or x1-x0 > 12: continue
                for l in lanes.L['lap2']:
                    p = l['p']; tot = sum(math.dist(a, b) for a, b in zip(p, p[1:])); s = n = 0
                    for a, b in zip(p, p[1:]):
                        L = math.dist(a, b)
                        for k in range(int(L/.05)): t = k*.05/L; d = s+k*.05; n += .45 < d < tot-.45 and x0 < a[0]+(b[0]-a[0])*t < x1 and y0 < a[1]+(b[1]-a[1])*t < y1
                        s += L
                    if n > 1: seen.setdefault((o.name.split('.')[0], *(round(q, 2) for q in (x0, y0, x1, y1, z))), set()).add(l['g'])
    [print('LANE', *k, v) for k, v in seen.items()]; print('CHECKED', len(seen))

if __name__ == '__main__' and '--' in sys.argv:
    out, shots, samples, wide = sys.argv[-4:]; wide = int(wide); s = S.reset(); s.render.use_persistent_data = True; S.light(); art = f'{out}/tex/screen.png'
    quad, fans = build(f'{out}/tex', None if os.environ.get('CLEAN') else art); print('QUAD', quad, 'RADIUS', SCR_R)
    for k, c, e in (('ram_on', '3fe0ff', .9), ('bar', '3fe0ff', .9), ('cool_on', '3fe0ff', .9)): p = M(k).node_tree.nodes['Principled BSDF']; p.inputs['Emission Color'].default_value = p.inputs['Base Color'].default_value = P.hexc(c); p.inputs['Emission Strength'].default_value = e
    P.coll('floor'); bpy.ops.mesh.primitive_plane_add(size=300, location=(10, -8, -.36)); f = P.add(bpy.context.object, M('white')); f.is_shadow_catcher = True
    VIEW = dict(all=(8.9, 5.2, 4.9, 36, .8), cpu=(9.2, 5.4, 4.2, 33, .8), gpu=(9.2, 5.4, 4.2, 33, .8), ram0=(8.4, 7.4, 1.4, 17, .75), ram1=(8.4, 8.6, 1.4, 17, .75), nvme0=(16.6, 7.6, 1.2, 15, .75), nvme1=(16.6, 9, 1.2, 15, .75), bat=(10.4, 9, 1.8, 29, .75))
    for name in shots.split(','):
        if name == 'check':
            pose(); check()
            for part, own in (('cpu', ('lcool', 'cb', 'lcpu')), ('gpu', ('lcool', 'cb', 'lgpu')), ('ram0', ('lram0', 'clip0')), ('ram1', ('lram1', 'clip1')), ('nvme0', ('lnvme0',)), ('nvme1', ('lnvme1',)), ('bat', ('lbat', 'bb'))):
                for t in (.35, .5, .6, .7, .8, 1): print('POSE', part, t); pose(part, t); check(own)
            continue
        if name[:5] == 'film:':  # кіно: деталі по черзі, вентилятори крутяться; film:перший:останній кадр
            order, n = ('cpu', 'gpu', 'ram1', 'nvme1', 'bat'), 64; a, b = map(int, name.split(':')[1:]); S.cam(*VIEW['all'][:4], wide, int(wide*.8))
            for k in range(a, b):
                q = k % n; pose(order[k//n % len(order)], min(1, q/27) if q < 36 else 1-(q-36)/27); [setattr(f, 'matrix_basis', f.matrix_basis @ Matrix.Rotation(-R(3*k), 4, 'Z')) for f in fans]; S.shoot(f'{out}/film/{k:04}.png', int(samples))
            continue
        part, _, t = name.partition(':'); pose(part if t else None, float(t or 0)); x, y, z, w, k = VIEW.get(part, VIEW['all'])
        if os.environ.get('CAM'): x, y, z, w = map(float, os.environ['CAM'].split(','))
        S.cam(x, y, z, w, wide, int(wide*k)); S.shoot(f'{out}/{os.environ.get("AS") or name.replace(":", "-")}.png', int(samples))
