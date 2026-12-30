# Речі для вкладки «Очищення»: blender -b --factory-startup -P things.py -- <вихід> <назви через кому> <якість>
# Вигляд зверху або спереду: x праворуч, y униз, z до глядача. Розміри — за справжніми: M.2 2280 (22×80 мм), диск 3,5″ (101,6×147 мм), шредер, ваги з циферблатом.
import sys, os, math, random; sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), '../../ui-variants/3d'))
import setup as S, parts as P, bpy
from parts import box, cyl, mat, tube, plate, rrect, screw, label, M, R, coll
from mathutils import Vector
out, want, q = sys.argv[-3:]; os.makedirs(out, exist_ok=True); q = int(q); random.seed(7)
P.MATS.update(base=('2a323d', .5, .34, .3), knurl=('56616f', .95, .3), alum=('b9c3cf', 1, .3), satin=('dfe5ec', .35, .42, .1), rubberk=('1c2027', 0, .62, 0, 0, 0, .1), slotk=('0c1016', 0, .6),
 pcbn=('0f1a26', .1, .38, .6), trace=('16273a', .3, .34, .6), epoxy=('12161c', 0, .46, .1), die=('0a1018', .2, .12, .9), silk=('c9d6e4', 0, .6), tan=('a98e6c', 0, .5), tin=('d4dae1', 1, .28), goldp=('e6b95a', 1, .24),
 cast=('a6b0bc', .9, .46, 0, 0, 0, .18), mirror=('dfe5ea', 1, .13), polish=('cfd6de', 1, .16), kapton=('b5762a', .2, .35, .4), magnet=('e6e8ea', 1, .2),
 shell=('262c35', .1, .36, .35), shell2=('151a21', .1, .5, .1), enam=('eef2f6', 0, .24, .7), face=('fbfcfd', 0, .6), chrome=('e8edf2', 1, .1), paper=('f4f6f8', 0, .8), paperb=('dfe6ee', 0, .8))
def fresh(k=1):
    s = S.reset(); s.render.use_persistent_data = True; coll('d'); w = bpy.data.worlds.new('w'); s.world = w; w.use_nodes = True; b = w.node_tree.nodes['Background'].inputs; b['Color'].default_value = P.hexc('e6eef7'); b['Strength'].default_value = .75
    for loc, sz, e in (((-26, 26, 30), 22, 15000), ((30, 8, 26), 14, 7000), ((0, -34, 22), 18, 5000), ((-10, 10, 60), 16, 3600)):
        d = bpy.data.lights.new('a', 'AREA'); d.size = sz; d.energy = e*k; o = bpy.data.objects.new('a', d); s.collection.objects.link(o); o.location = loc; o.rotation_euler = (-Vector(loc)).to_track_quat('-Z', 'Y').to_euler()
    return s
def shot(s, name, w, h, px, cx=0, cy=0):
    c = bpy.data.cameras.new('c'); c.type = 'ORTHO'; c.ortho_scale = max(w, h); c.clip_end = 400; o = bpy.data.objects.new('c', c); s.collection.objects.link(o); o.location = (cx, -cy, 80); s.camera = o; s.render.resolution_x, s.render.resolution_y = round(w*px), round(h*px); S.shoot(f'{out}/{name}.png', q)
def brushed(name, kind='RADIAL', axis='Z'):
    m = M(name); n = m.node_tree.nodes; p = n['Principled BSDF']; p.inputs['Anisotropic'].default_value = .85; t = n.new('ShaderNodeTangent'); t.direction_type = kind; t.axis = axis; m.node_tree.links.new(t.outputs[0], p.inputs['Tangent']); return m
def smd(x, y, z, l=.34, w=.17, m='tan', up=False):
    a, b = (w, l) if up else (l, w); box(x-a/2, y-b/2, z, a, b, .12, M(m), .02)
    for k in (-1, 1): box(x-(a if up else a*.24)/2+(0 if up else k*a*.38), y-(b*.24 if up else b)/2+(k*b*.38 if up else 0), z-.005, a if up else a*.24, b*.24 if up else b, .135, M('tin'), .015)
def ssd():   # одиниця — 4 мм; кришки з чотирьох чипів пам'яті знято: під ними кристал, клітинки домальовує сторінка
    s = fresh(); W, H = 20, 5.5; half = lambda r: [(W+r*math.cos(R(a)), 2.75+r*math.sin(R(a))) for a in range(270, 89, -6)]   # півкруглий виріз під гвинт і виріз ключа M
    plate([(.1, 0), (W-.1, 0), (W, .1), *half(.5), (W, H-.1), (W-.1, H), (.1, H), (0, H-.1), (0, 1.32), (.8, 1.32), (.9, 1.17), (.8, 1.02), (0, 1.02), (0, .1)], -.2, .2, M('pcbn'), (), .02)
    plate(half(.86)+half(.52)[::-1], -.01, .03, M('goldp'), (), .005)
    for k in range(38):
        y = .22+k*.1335
        if not .9 < y < 1.42: box(.04, y, .0, .8, .085, .012, M('goldp'), 0)
    for i in range(16): y = 1.75+i*.13; P.tube([(1.0, y, 0), (1.4, y, 0), (1.75, 1.9+i*.11, 0), (2.4, 1.9+i*.11, 0)], .022, M('trace'), 4)
    for i in range(22): x = 5.9+i*.62; P.tube([(x, .1, 0), (x, .3, 0), (x+.2, .5, 0)], .02, M('trace'), 4); P.tube([(x, 5.4, 0), (x, 5.2, 0), (x+.2, 5.0, 0)], .02, M('trace'), 4)
    box(2.35, 1.45, 0, 2.7, 2.7, .1, M('epoxy'), .02); box(2.5, 1.6, .09, 2.4, 2.4, .16, brushed('alum', 'RADIAL', 'X'), .05); label('OPTI', 3.7, 2.62, .255, .62, M('base')); label('NVMe CONTROLLER', 3.7, 3.25, .255, .17, M('base'))
    box(5.45, 3.0, 0, .0001, .0001, .0001, M('epoxy'), 0)
    for i in range(4):   # пам'ять: 12×18 мм
        x = 5.75+i*3.42; box(x, .5, 0, 3.12, 4.5, .26, M('epoxy'), .05); box(x+.17, .67, .2, 2.78, 4.16, .062, M('slotk'), .01); box(x+.21, .71, .2, 2.70, 4.08, .066, M('die'), .008)
    for i, (x, y) in enumerate(((1.25, .45), (1.75, .45), (2.25, .45), (2.75, .45), (3.4, .45), (3.9, .45), (4.4, .45), (4.95, .45), (2.6, 4.5), (3.1, 4.5), (3.6, 4.5), (4.3, 4.5), (4.8, 4.5), (2.6, 4.95), (3.3, 4.95), (4.0, 4.95), (4.7, 4.95), (1.4, 4.85), (1.95, 4.85))): smd(x, y, 0, .36 if i % 3 else .3, .19, 'tan' if i % 4 else 'epoxy')
    for y in (1.6, 2.1, 2.6, 3.1, 3.6, 4.0): smd(5.36, y, 0, .32, .16, 'tan', True); smd(2.02, y, 0, .3, .15, 'epoxy' if y > 3 else 'tan', True)
    box(2.9, .75, 0, .95, .42, .16, M('epoxy'), .02); box(4.1, .78, 0, .5, .4, .2, M('knurl'), .04); label('C:', 4.95, 1.05, .01, .34, M('silk')); [cyl(19.55, y, .0, .07, .02, M('goldp'), 0, 24) for y in (.6, 4.9)]
    shot(s, 'ssd', 20.8, 6.3, 100, 10, 2.75)
def hdd():   # одиниця — 1 см; без кришки, вигляд зверху. hdd — корпус із пластиною, arm — голівка окремо
    s = fresh(); W, H = 10.16, 14.7; cx, cy, px, py = 5.08, 5.1, 8.25, 10.85
    plate(rrect(0, 0, W, H, .35), -1.2, 1.2, M('cast'), (), .08); plate(rrect(.12, .12, W-.24, H-.24, .3), -.05, .45, M('cast'), [(cx, cy, 4.86)], .05)
    plate(rrect(.5, 9.6, W-1.0, 4.5, .5), .38, .03, M('slotk'), (), .01); plate(rrect(.62, 9.72, W-1.24, 4.26, .45), .4, .04, M('base'), (), .01)
    cyl(cx, cy, -.02, 4.78, .03, M('slotk'), 0, 256); cyl(cx, cy, .1, 4.72, .1, brushed('mirror'), .02, 256)
    cyl(cx, cy, .18, 1.36, .16, M('polish'), .05, 128); cyl(cx, cy, .3, 1.18, .12, brushed('alum'), .04, 128); [cyl(cx+.86*math.cos(a), cy+.86*math.sin(a), .41, .14, .05, M('steel'), .02, 24) or cyl(cx+.86*math.cos(a), cy+.86*math.sin(a), .455, .07, .02, M('slotk'), 0, 6) for a in [k*math.tau/6+.3 for k in range(6)]]
    for x, y in ((.55, .55), (W-.55, .55), (.55, 7.4+.0), (W-.55, 7.4), (.55, H-.55), (W-.55, H-.55)): cyl(x, y, .36, .3, .1, M('polish'), .03, 48); screw(x, y, .42, .2)
    # магніт приводу, шлейф, контакти
    plate([(px+r*math.cos(a), py+r*math.sin(a)) for r, a in [(2.75, R(t)) for t in range(58, 163, 3)]+[(1.25, R(t)) for t in range(162, 57, -6)]], .42, .34, brushed('magnet', 'RADIAL', 'X'), (), .05)
    for a in (72, 110, 148): screw(px+2.2*math.cos(R(a)), py+2.2*math.sin(R(a)), .74, .15)
    box(1.0, 10.3, .42, 2.5, 3.1, .1, M('epoxy'), .05); [box(1.2+k*.27, 10.55, .5, .13, .5, .03, M('goldp'), 0) for k in range(8)]; box(1.35, 11.5, .5, 1.1, 1.1, .12, M('epoxy'), .03); label('OPTI', 1.9, 12.05, .63, .3, M('silk')); [smd(2.85, 11.5+k*.32, .5, .26, .14) for k in range(5)]
    tube([(3.4, 11.3, .62), (4.6, 11.0, .8), (5.6, 11.9, .8), (6.9, 11.9, .75), (7.6, 11.35, .7)], .045, M('kapton')); tube([(3.4, 11.45, .62), (4.6, 11.15, .8), (5.6, 12.05, .8), (6.9, 12.02, .75), (7.7, 11.45, .7)], .045, M('kapton'))
    b = set(P.COL.objects); L = 6.0   # голівка дивиться вліво вздовж осі x; кут задає сторінка
    cyl(px, py, .5, .72, .4, M('alum'), .06, 96); cyl(px, py, .88, .46, .08, brushed('polish'), .03, 96); cyl(px, py, .95, .16, .03, M('slotk'), 0, 6)
    plate([(px-.2, py-.62), (px-L*.62, py-.2), (px-L*.62, py+.2), (px-.2, py+.62)], .58, .16, M('alum'), [(px-1.35, py, .24), (px-2.1, py, .17), (px-2.75, py, .12)], .03)
    plate([(px-L*.58, py-.17), (px-L+.12, py-.07), (px-L+.12, py+.07), (px-L*.58, py+.17)], .7, .03, M('polish'), (), .008); box(px-L, py-.14, .62, .3, .28, .1, M('epoxy'), .02); box(px-L-.12, py-.05, .69, .3, .1, .02, M('goldp'), 0)
    plate([(px+.4, py-.45), (px+1.05, py-.8), (px+1.25, py-.6), (px+1.25, py+.6), (px+1.05, py+.8), (px+.4, py+.45)], .58, .12, M('kapton'), (), .02)
    a = set(P.COL.objects)-b
    for name, hide in (('hdd', a), ('arm', b)):
        for o in P.COL.objects: o.hide_render = o in hide
        shot(s, name, *((10.6, 15.14, 90, W/2, H/2) if name == 'hdd' else (13.2, 13.2, 90, px, py)))
def shredder():   # вигляд спереду: голова зі щілиною (папір заходить за верхній край), нижче кошик із вікном
    s = fresh(.9); W = 34
    plate(rrect(-15.4, 6.2, 30.8, 15.6, 1.4), -9, 7, M('shell2'), (), .4)
    c = P.plate(rrect(-15.4, 6.2, 30.8, 15.6, 1.4), -2.4, 1.0, M('shell'), (), .35); 
    plate(rrect(-12.6, 8.9, 25.2, 10.7, .9), -1.45, .1, M('slotk'), (), .03)
    plate(rrect(-17, 0, W, 7.2, 1.5), -4, 5, M('shell'), (), .5); box(-13.6, -.0, -3.6, 27.2, .5, 3.9, M('rubberk'), .2); box(-13.2, .02, .9, 26.4, .22, .18, brushed('alum', 'RADIAL', 'X'), .06)
    plate(rrect(-16.2, 5.2, 32.4, .5, .22), .96, .08, M('alum'), (), .03)
    label('OPTI', -13.2, 3.0, 1.03, 1.35, M('chipt')); cyl(13.4, 2.95, .95, 1.25, .28, M('knurl'), .08, 128); cyl(13.4, 2.95, 1.15, 1.02, .18, brushed('alum'), .08, 128)
    shot(s, 'shred', 35, 22.4, 38, 0, 10.9)
def strips():   # купа смужок паперу за вікном кошика, знизу догори
    s = fresh(1)
    for i in range(520):
        x, y = random.uniform(-13, 13), 11-abs(random.gauss(0, 1))*1.0-random.random()*10.4; z = random.uniform(-3.5, 0); a = random.uniform(-.9, .9) if random.random() < .75 else random.uniform(-3, 3); l = random.uniform(2.5, 6); k = random.uniform(-.9, .9); pts = []
        for t in range(5): u = (t/4-.5)*l; b = k*(u*u/l*1.6); pts.append((x+u*math.cos(a)-b*math.sin(a), min(y+u*math.sin(a)+b*math.cos(a), 10.9), z+.4*math.sin(t*1.7+i)))
        c = tube(pts, .02, M('paper' if i % 3 else 'paperb'), 6); c.data.bevel_depth = 0; c.data.extrude = .17; c.data.twist_mode = 'Z_UP'
        for bp in c.data.splines[0].bezier_points: bp.tilt = R(90)+random.uniform(-.5, .5)
    shot(s, 'strips', 25.2, 11.6, 44, 0, 5.4)
def scale():   # ваги з циферблатом: корпус, хромоване кільце, біле поле; шкалу й стрілку малює сторінка. Платформа окремо — вона осідає
    s = fresh(.95); W = 30
    plate([(-11.4, 3.2), (11.4, 3.2), (14.6, 25.6), (14.2, 26.6), (-14.2, 26.6), (-14.6, 25.6)], -5, 5, M('enam'), (), .7); [box(x, 26.4, -3, 3.4, .9, 2.4, M('rubberk'), .3) for x in (-12.6, 9.2)]
    cyl(0, 15.2, -.1, 9.7, .9, brushed('chrome'), .32, 256); cyl(0, 15.2, .5, 8.9, .4, M('slotk'), .05, 256); cyl(0, 15.2, .6, 8.72, .38, M('face'), .02, 256)
    b = set(P.COL.objects); box(-2.3, 1.0, -3.4, 4.6, 3.2, 1.6, M('knurl'), .2); plate(rrect(-15, -.2, 30, 1.7, .8), -4, 5, brushed('polish', 'RADIAL', 'X'), (), .35); a = set(P.COL.objects)-b
    for name, hide in (('scale', a), ('pan', b)):
        for o in P.COL.objects: o.hide_render = o in hide
        shot(s, name, *((32, 25.2, 36, 0, 15) if name == 'scale' else (32, 5.4, 36, 0, 1.9)))
def weight():   # гиря: точене тіло, шийка, головка
    s = fresh(.9)
    def lathe(prof, m):
        import bmesh; v = [(r*math.cos(k*math.tau/160), z, r*math.sin(k*math.tau/160)) for r, z in prof for k in range(160)]; f = [(i*160+k, i*160+(k+1) % 160, (i+1)*160+(k+1) % 160, (i+1)*160+k) for i in range(len(prof)-1) for k in range(160)]
        me = bpy.data.meshes.new('w'); me.from_pydata(v, [], f); me.update(); o = bpy.data.objects.new('w', me); P.COL.objects.link(o); me.materials.append(m); bm = bmesh.new(); bm.from_mesh(me); bmesh.ops.recalc_face_normals(bm, faces=bm.faces); bm.to_mesh(me); return P.finish(o, 0)
    def arc(cx, cy, r, a, b, n=10): return [(cx+r*math.cos(R(a+(b-a)*i/n)), cy+r*math.sin(R(a+(b-a)*i/n))) for i in range(n+1)]
    prof = [(0, 0), (4.0, 0), *arc(4.1, .4, .4, -90, 0), (4.5, 6.6), *arc(3.9, 6.6, .6, 0, 90), (2.6, 7.35), *arc(2.6, 8.0, .65, -90, -180), *arc(2.35, 9.3, .9, 200, 360, 16)[0:0], (1.95, 8.4), *arc(0, 10.2, 2.5, -42, 90, 24)]
    for x in (-13, 13): o = box(x-1.5, -14, -6, 3, 16, 22, M('rubberk'), 0); o.visible_camera = False   # темні щити з боків: без них латунь пласка
    lathe(prof, mat('brassw', 'e2b45c', 1, .2)); shot(s, 'weight', 9.6, 13.2, 40, 0, -6.35)
def slab():   # основа стосу: SSD 2,5″ в ізометрії, як модель ПК
    s = S.reset(); s.render.film_transparent = True; coll('d'); S.light(); W, D = 10, 7
    plate(rrect(0, 0, W, D, .35), 0, .95, brushed('alum', 'RADIAL', 'X'), (), .09); plate(rrect(.35, .35, W-.7, D-.7, .25), .945, .02, M('base'), (), .008); [screw(x, y, .93, .13) for x in (.18+.02, W-.2) for y in (.2, D-.2)]
    box(W-.02, 1.2, .18, .04, 4.6, .45, M('slotk'), 0); S.cam(W/2, D/2, 0, 15.2, 1400, 900); s.render.resolution_y = 900; S.shoot(f'{out}/slab.png', q)
for n in want.split(','): globals()[n]()
