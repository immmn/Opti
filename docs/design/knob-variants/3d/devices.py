# Прилади для вибору сцени, вигляд спереду: blender -b --factory-startup -P devices.py -- <вихід> <назви через кому> <якість>
# Усе лежить у площині екрана: x праворуч, y униз, z до глядача.
import sys, os, math; sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), '../../ui-variants/3d'))
import setup as S, parts as P, bpy
from parts import cyl, box, tube, plate, rrect, screw, M, R, add, coll
from mathutils import Vector, Matrix
out, want, q = sys.argv[-3:]; os.makedirs(out, exist_ok=True); q = int(q)
NEW = dict(base=('2a323d', .5, .34, .3), knurl=('56616f', .95, .3), alum=('b9c3cf', 1, .3), satin=('dfe5ec', .35, .42, .1), enamelb=('3b4a5e', .1, .3, .6), rubberk=('1c2027', 0, .62, 0, 0, 0, .1), slotk=('0c1016', 0, .6), tick=('f3f7fb', 0, .5), panelk=('39434f', .55, .36, .25, 0, 0, .04))
def fresh():
    s = S.reset(); s.render.use_persistent_data = True; assert not set(NEW) & set(P.MATS) or set(NEW) <= set(P.MATS); P.MATS.update(NEW); coll('d'); s.render.film_transparent = True
    w = bpy.data.worlds.new('w'); s.world = w; w.use_nodes = True; b = w.node_tree.nodes['Background'].inputs; b['Color'].default_value = P.hexc('e6eef7'); b['Strength'].default_value = .75
    # великі м'які світильники: метал без них чорніє
    for loc, sz, e in (((-26, 26, 30), 22, 15000), ((30, 8, 26), 14, 7000), ((0, -34, 22), 18, 5000), ((-10, 10, 60), 16, 3600)):
        d = bpy.data.lights.new('a', 'AREA'); d.size = sz; d.energy = e; o = bpy.data.objects.new('a', d); s.collection.objects.link(o); o.location = loc; o.rotation_euler = (-Vector(loc)).to_track_quat('-Z', 'Y').to_euler()
    return s
def shot(s, name, w, h, px, cx=0, cy=0, n=1, move=None):
    c = bpy.data.cameras.new('c'); c.type = 'ORTHO'; c.ortho_scale = max(w, h); c.clip_end = 400; o = bpy.data.objects.new('c', c); s.collection.objects.link(o); o.location = (cx, -cy, 80); s.camera = o; s.render.resolution_x, s.render.resolution_y = round(w*px), round(h*px)
    for i in range(n):
        if move: move(i)
        S.shoot(f'{out}/{name}{f"-{i:02d}" if n > 1 else ""}.png', q)
def brushed(name, axis='Z', kind='RADIAL'):
    m = M(name); n = m.node_tree.nodes; p = n['Principled BSDF']; p.inputs['Anisotropic'].default_value = .8; t = n.new('ShaderNodeTangent'); t.direction_type = kind; t.axis = axis; m.node_tree.links.new(t.outputs[0], p.inputs['Tangent']); return m
def glass():
    m = bpy.data.materials.new('gl'); m.use_nodes = True; n = m.node_tree.nodes; l = m.node_tree.links; n.clear(); a, b, x, f, o = (n.new('ShaderNode'+k) for k in ('BsdfTransparent', 'BsdfGlossy', 'MixShader', 'LayerWeight', 'OutputMaterial')); b.inputs['Roughness'].default_value = .04; b.inputs['Color'].default_value = (.9, .95, 1, 1); f.inputs['Blend'].default_value = .1; l.new(f.outputs['Fresnel'], x.inputs[0]); l.new(a.outputs[0], x.inputs[1]); l.new(b.outputs[0], x.inputs[2]); l.new(x.outputs[0], o.inputs[0]); return m
def gtube(r, l, m):
    bpy.ops.mesh.primitive_cylinder_add(vertices=160, radius=r, depth=l, end_fill_type='NOTHING', rotation=(R(90), 0, 0)); o = add(bpy.context.object, m); return P.finish(o, 0)
def knob():
    s = fresh(); cyl(0, 0, 0, 10, 1.0, M('base'), .45, 256); cyl(0, 0, .95, 8.9, .25, M('slotk'), .05, 256)
    for i in range(6): a = i*math.tau/6+.52; screw(9.42*math.cos(a), 9.42*math.sin(a), .98, .24)
    cyl(0, 0, 1.0, 8.3, 3.0, M('knurl'), .3, 256)
    for i in range(120): a = i*math.tau/120; P.cyl(8.33*math.cos(a), 8.33*math.sin(a), 1.2, .15, 2.5, M('knurl'), .06, 10)
    cyl(0, 0, 3.7, 7.75, .55, M('alum'), .4, 256); cyl(0, 0, 4.2, 7.2, .5, M('knurl'), .12, 256); cyl(0, 0, 4.25, 6.95, .62, brushed('alum'), .22, 256); shot(s, 'knob', 21, 21, 44)
def collar():
    s = fresh(); cyl(0, 0, 0, 1.02, 3.6, M('alum'), .14, 96, 'x'); cyl(-.55, 0, 0, 1.62, 1.5, M('knurl'), .16, 6, 'x'); cyl(.85, 0, 0, 1.28, .55, M('alum'), .14, 96, 'x'); cyl(1.55, 0, 0, 1.16, .3, M('rubberk'), .1, 96, 'x'); shot(s, 'collar', 4.2, 4.2, 44)
def port():   # штуцер: муфта на трубці, гайка й фланець, на який сідає скло
    s = fresh(); cyl(-1.75, 0, 0, 2.2, 1.7, M('alum'), .16, 128, 'x'); cyl(-1.75, 0, 0, 2.27, .3, M('knurl'), .06, 128, 'x'); cyl(-.25, 0, 0, 2.55, 1.5, M('knurl'), .18, 6, 'x'); cyl(.7, 0, 0, 1.9, .6, M('alum'), .08, 128, 'x'); cyl(1.3, 0, 0, 2.5, .7, M('alum'), .18, 128, 'x'); cyl(1.8, 0, 0, 2.3, .35, M('rubberk'), .1, 128, 'x'); shot(s, 'port', 5.6, 5.6, 40)
def vial(name, r, l, px, port):   # скляна колба з металевими кришками; рідину домальовує сторінка
    s = fresh(); g = glass(); gtube(r, l, g)
    for q_ in (-1, 1): cyl(0, q_*(l/2+.35), 0, r*1.07, 1.3, M('alum'), .2, 160, 'y'); cyl(0, q_*(l/2-.42), 0, r*1.05, .3, M('rubberk'), .1, 160, 'y'); cyl(0, q_*(l/2+.35), 0, r*1.09, .26, M('knurl'), .06, 160, 'y'); cyl(0, q_*(l/2+1.3), 0, r*port, .9, M('knurl'), .14, 96, 'y')
    shot(s, name, r*2.3, l+4, px)
def capsule(): vial('capsule', 2.3, 10, 40, .5)
def dock():
    s = fresh(); plate(rrect(-5.2, -10.4, 10.4, 20.8, 2.0), -4, 1.2, M('panelk'), (), .3); plate(rrect(-3.1, -8.1, 6.2, 16.2, 1.6), -2.82, .06, M('slotk'), (), .01); [screw(x, y, -2.84, .32) for x in (-4.2, 4.2) for y in (-9.4, 9.4)]
    for y in (-8.9, 8.9): cyl(0, y, -1.2, 1.9, 1.6, M('alum'), .25, 128, 'y'); cyl(0, y, -1.2, 2.15, .5, M('knurl'), .12, 128, 'y')
    shot(s, 'dock', 11.4, 21.8, 30)
def cell():   # капсула на кріпленні: cellb — усе позаду рідини, cellf — скло й кришки перед нею
    s = fresh(); plate(rrect(-4.2, -10.6, 9.3, 21.2, 1.7), -4.4, 1.2, M('panelk'), (), .3); plate(rrect(-3.0, -6.6, 6.0, 13.2, 1.2), -3.24, .06, M('alum'), (), .01); [screw(x, y, -3.24, .32) for x in (-3.3, 4.2) for y in (-9.7, 9.7)]
    for y in (-7.0, 7.0): box(-3.5, y-.75, -3.3, 7.0, 1.5, 2.6, M('knurl'), .25); [screw(x, y, -.72, .2) for x in (-3.12, 3.12)]
    box(3.2, -4.3, -3.3, 1.5, 8.6, 3.0, M('alum'), .3); [screw(3.95, y, -.32, .26) for y in (-3.7, -1.35, 1.35, 3.7)]
    for y in (-2.7, 0, 2.7): cyl(3.0, y, -1.5, .62, .9, M('knurl'), .1, 64, 'x'); cyl(5.0, y, -1.5, .8, .9, M('knurl'), .12, 6, 'x')
    cyl(0, 9.6, -1.2, .75, 3.4, M('alum'), .1, 96, 'y'); cyl(0, 9.2, -1.2, 1.15, .9, M('knurl'), .14, 6, 'y')
    b = set(P.COL.objects); gtube(2.7, 12.6, glass())
    for q_ in (-1, 1): cyl(0, q_*6.7, 0, 2.9, 1.5, M('alum'), .22, 160, 'y'); cyl(0, q_*5.8, 0, 2.84, .32, M('rubberk'), .1, 160, 'y'); cyl(0, q_*6.7, 0, 2.96, .3, M('knurl'), .06, 160, 'y'); cyl(0, q_*7.75, 0, 1.5, .8, M('knurl'), .14, 96, 'y')
    f = set(P.COL.objects)-b
    for name, hide in (('cellb', f), ('cellf', b)):   # сховане від камери далі дає тіні й відблиски
        for o in P.COL.objects: o.visible_camera = o not in hide
        shot(s, name, 10.4, 23, 44, .55, .3)
for n in want.split(','): globals()[n]()
