# Звукові речі для вкладки «Звук», вигляд спереду: blender -b --factory-startup -P audio.py -- <вихід> <назви через кому> <якість>
# record — диск із платівкою, arm — тонарм (вісь у середині кадру), cap — ручка фейдера, desk — панель пульта, low/mid/high — динаміки.
import sys, os, math; H = os.path.dirname(os.path.abspath(__file__)); sys.path.insert(0, H+'/../../ui-variants/3d')
import setup as S, parts as P, bpy
from parts import cyl, box, tube, plate, rrect, screw, M, R, add, coll
from mathutils import Vector
out, want, q = sys.argv[-3:]; os.makedirs(out, exist_ok=True); q = int(q)
NEW = dict(vinyl=('07080b', 0, .27, .4), knurl=('56616f', .95, .3), alum=('b9c3cf', 1, .3), satin=('dfe5ec', .35, .42, .1), base=('2a323d', .5, .34, .3), rubberk=('15181d', 0, .5, 0, 0, 0, .06), slotk=('06080b', 0, .6),
    panelk=('2c343f', .6, .4, .15, 0, 0, .03), panelw=('d3dae2', .55, .4, .15, 0, 0, .03), white=('f3f6fa', 0, .38, .3), capk=('20262f', 0, .42, .25, 0, 0, .02), paper=('20242b', 0, .72, 0, 0, 0, .22), dust=('2b313a', 0, .38, .5), dome=('c9d2dc', 1, .16), basket=('39434f', .8, .32, .3), copperish=('c98a58', 1, .25))
def fresh():
    s = S.reset(); s.render.use_persistent_data = True; P.MATS.update(NEW); coll('d'); w = bpy.data.worlds.new('w'); s.world = w; w.use_nodes = True; b = w.node_tree.nodes['Background'].inputs; b['Color'].default_value = P.hexc('e6eef7'); b['Strength'].default_value = .7
    for loc, sz, e in (((-26, 26, 30), 20, 15000), ((30, 8, 26), 14, 6500), ((0, -34, 22), 18, 4500), ((-10, 10, 60), 16, 3000)):
        d = bpy.data.lights.new('a', 'AREA'); d.size = sz; d.energy = e; o = bpy.data.objects.new('a', d); s.collection.objects.link(o); o.location = loc; o.rotation_euler = (-Vector(loc)).to_track_quat('-Z', 'Y').to_euler()
    return s
def shot(s, name, w, h, px, cx=0, cy=0):
    c = bpy.data.cameras.new('c'); c.type = 'ORTHO'; c.ortho_scale = max(w, h); c.clip_end = 400; o = bpy.data.objects.new('c', c); s.collection.objects.link(o); o.location = (cx, -cy, 80); s.camera = o; s.render.resolution_x, s.render.resolution_y = round(w*px), round(h*px); S.shoot(f'{out}/{name}.png', q)
def lathe(prof, m, n=256, smooth=True):   # тіло обертання: [(радіус, висота), …] від середини назовні
    v = [(r*math.cos(a*math.tau/n), r*math.sin(a*math.tau/n), z) for r, z in prof for a in range(n)]; f = [(i*n+a, (i+1)*n+a, (i+1)*n+(a+1) % n, i*n+(a+1) % n) for i in range(len(prof)-1) for a in range(n)]
    d = bpy.data.meshes.new('l'); d.from_pydata(v, [], f); o = bpy.data.objects.new('l', d); P.COL.objects.link(o); d.materials.append(m); d.update()
    for p in d.polygons: p.use_smooth = smooth
    return o
def aniso(m, k, axis='Z'):
    n = m.node_tree.nodes; p = n['Principled BSDF']; p.inputs['Anisotropic'].default_value = k; t = n.new('ShaderNodeTangent'); t.direction_type = 'RADIAL'; t.axis = axis; m.node_tree.links.new(t.outputs[0], p.inputs['Tangent']); return m
def record():
    s = fresh(); cyl(0, 0, -.9, 10.6, .9, M('alum'), .12, 256); cyl(0, 0, -1.6, 10.3, .8, M('slotk'), .1, 256)
    for i in range(150): a = i*math.tau/150; P.cyl(10.42*math.cos(a), 10.42*math.sin(a), -.06, .1, .1, M('slotk'), .02, 10)   # стробоскопічні мітки на краю диска
    v = aniso(M('vinyl'), .92); n = v.node_tree.nodes; l = v.node_tree.links; tc = n.new('ShaderNodeTexCoord'); w = n.new('ShaderNodeTexWave'); w.wave_type = 'RINGS'; w.rings_direction = 'Z'; w.inputs['Scale'].default_value = 5.2; b = n.new('ShaderNodeBump'); b.inputs['Strength'].default_value = .22; b.inputs['Distance'].default_value = .02
    l.new(tc.outputs['Object'], w.inputs['Vector']); l.new(w.outputs['Fac'], b.inputs['Height']); l.new(b.outputs['Normal'], n['Principled BSDF'].inputs['Normal'])
    pr = [(0, .3), (3.5, .3)]; r = 3.5   # гладкі проміжки між доріжками
    for g in (3.62, 5.3, 6.6, 7.9, 9.35): pr += [(g-.02, .3), (g, .275), (g+.09, .275), (g+.11, .3)]
    lathe(pr+[(9.9, .3), (10.08, .26), (10.14, .15), (10.1, 0)], v, 720, False); shot(s, 'record', 21.6, 21.6, 44)
def arm():   # вісь у (0, 0), головка праворуч унизу; сторінка обертає картинку навколо середини
    s = fresh(); cyl(0, 0, 0, 1.9, .7, M('base'), .15, 128); cyl(0, 0, .7, 1.35, .9, M('knurl'), .12, 128); cyl(0, 0, 1.6, .75, .7, M('alum'), .1, 96)
    tube([(0, -1.2, 2.3), (0, 3.5, 2.3), (0, 9.2, 2.2), (-.55, 11.3, 2.05)], .21, M('alum')); cyl(0, -2.5, 2.3, 1.02, 1.9, M('base'), .16, 128, 'y'); cyl(0, -1.35, 2.3, 1.04, .3, M('knurl'), .06, 128, 'y'); cyl(0, -.6, 2.3, .4, 1.3, M('knurl'), .08, 64, 'y')
    for y in (10.9, ): cyl(-.44, y, 2.08, .33, .5, M('knurl'), .06, 64, 'y')
    box(-1.12, 11.2, 1.75, 1.0, 2.0, .42, M('capk'), .12, 14); box(-1.0, 12.3, 1.5, .72, .8, .3, M('white'), .06, 14); tube([(-.25, 11.8, 2.1), (.35, 12.1, 2.2), (.6, 12.6, 2.5)], .07, M('alum')); [screw(-.72-.13*k, 11.65+.55*k, 2.14, .1) for k in (0, 1)]
    shot(s, 'arm', 28, 28, 40)
def cap():   # ручка моторного фейдера: 2 × 4, увігнута посередині
    s = fresh(); m = M('capk'); box(-1, -2, 0, 2, 4, .5, m, .16)
    n = 40; w = 1.86; prof = [(-1.86+3.72*i/n, .5+1.0*(1-.62*math.exp(-((-1+2*i/n)/.42)**2))*min(1, (1-abs(-1+2*i/n))*9)) for i in range(n+1)]
    v = [(x, -y, z) for y, z in prof for x in (-w/2, w/2)]; f = [(2*i, 2*i+1, 2*i+3, 2*i+2) for i in range(n)]; v += [(x, -y, .3) for y, _ in prof for x in (-w/2, w/2)]; k = 2*(n+1); f += [(2*i, 2*i+2, k+2*i+2, k+2*i) for i in range(n)]+[(2*i+3, 2*i+1, k+2*i+1, k+2*i+3) for i in range(n)]
    d = bpy.data.meshes.new('c'); d.from_pydata(v, [], f); o = bpy.data.objects.new('c', d); P.COL.objects.link(o); d.materials.append(m); P.finish(o, .06)
    for y in (-1.5, -1.25, -1.0, 1.0, 1.25, 1.5): box(-.86, y-.04, 1.36, 1.72, .08, .16, m, .03)
    box(-.94, -.09, .82, 1.88, .18, .1, M('white'), .02); shot(s, 'cap', 2.3, 4.3, 60)
def desk(k):   # панель: 10 прорізів, гвинти по кутах; 40 × 21
    s = fresh(); W, D = 40, 21; plate(rrect(-W/2, -D/2, W, D, 1.0), -1.2, 1.2, M('panel'+k), [], .12); xs = [-16.65+3.7*i for i in range(10)]
    for x in xs: plate(rrect(x-.3, -7.2, .6, 14.4, .28), -.06, .09, M('slotk'), (), .01); plate(rrect(x-.46, -7.4, .92, 14.8, .4), -.05, .07, M('alum'), (), .02)
    [screw(x, y, -.02, .3) for x in (-19, 19) for y in (-9.6, 9.6)]; shot(s, 'desk'+k, W, D, 36)
def driver(name, r, cone, px):
    s = fresh(); b = M('basket'); lathe([(r*.86, -.5), (r*.87, .35), (r*.9, .5), (r*.985, .5), (r, .38), (r, -.5)], b); [screw(r*.935*math.cos(a), r*.935*math.sin(a), .47, r*.026) for a in (math.tau*(i+.5)/8 for i in range(8))]
    n = 24; lathe([(r*(.755+.105*i/n), .12+r*.052*math.sin(math.pi*i/n)) for i in range(n+1)]+[(r*.875, .1)], M('rubberk'))
    if cone:
        d = r*.36; pr = [(r*(.2+.56*i/30), .1-d*(1-i/30)**1.35) for i in range(31)]
        for i in range(4, 28, 4): pr[i] = (pr[i][0], pr[i][1]+r*.006)
        lathe(pr, M('paper')); lathe([(r*.245*math.sin(R(90*i/16)), .1-d*.93+r*.1*math.cos(R(90*i/16))) for i in range(17)], M('dust')); lathe([(r*.245, .1-d*.93), (r*.262, .1-d*.88), (r*.275, .1-d*.93)], M('alum'))
    else:
        lathe([(r*.42, -.1), (r*.56, -.12), (r*.76, .14)], M('basket')); lathe([(r*.42, .0), (r*.47, r*.05), (r*.52, 0)], M('rubberk')); lathe([(r*.42*math.sin(R(90*i/20)), r*.2*math.cos(R(90*i/20))) for i in range(21)], M('dome'))
    shot(s, name, r*2.06, r*2.06, px)
F = dict(record=record, arm=arm, cap=cap, deskk=lambda: desk('k'), deskw=lambda: desk('w'), low=lambda: driver('low', 10, 1, 34), mid=lambda: driver('mid', 7, 1, 36), high=lambda: driver('high', 5, 0, 40))
for n in want.split(','): F[n]()
