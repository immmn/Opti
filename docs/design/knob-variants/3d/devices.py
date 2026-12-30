# Прилади для вибору сцени, вигляд спереду: blender -b --factory-startup -P devices.py -- <вихід> <назви через кому> <якість>
# Усе лежить у площині екрана: x праворуч, y униз, z до глядача. Кадри руху: lever 33 (−32…32°), valve 24 (5 спиць, 72°), wheel і drum 8 (крок насічки 6°).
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
def pivot(before, at):
    e = bpy.data.objects.new('e', None); bpy.context.scene.collection.objects.link(e); e.location = (at[0], -at[1], at[2]); bpy.context.view_layer.update()
    for o in set(P.COL.objects)-before: o.parent = e; o.matrix_parent_inverse = e.matrix_world.inverted()
    return e
def only(objs, on):   # показати лише ці деталі або всі, крім них
    for o in P.COL.objects: o.hide_render = (o in objs) != on
def bezel(outer, inner, z, h, m, bev=.18):
    c = bpy.data.curves.new('p', 'CURVE'); c.dimensions = '2D'; c.fill_mode = 'BOTH'; c.extrude = h/2-bev; c.bevel_depth = bev; c.bevel_resolution = 4; c.offset = -bev
    for ring in (outer, inner):
        s = c.splines.new('POLY'); s.points.add(len(ring)-1); s.use_cyclic_u = True
        for a, (x, y) in zip(s.points, ring): a.co = (x, -y, 0, 1)
    o = bpy.data.objects.new('p', c); o.location.z = z+h/2; P.COL.objects.link(o); c.materials.append(m); return o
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
    cyl(0, 0, 3.7, 7.75, .55, M('alum'), .4, 256); cyl(0, 0, 4.2, 7.2, .5, M('knurl'), .12, 256); cyl(0, 0, 4.25, 6.95, .62, brushed('alum'), .22, 256); shot(s, 'knob', 21, 21, 34)
def collar():
    s = fresh(); cyl(0, 0, 0, 1.02, 3.6, M('alum'), .14, 96, 'x'); cyl(-.55, 0, 0, 1.62, 1.5, M('knurl'), .16, 6, 'x'); cyl(.85, 0, 0, 1.28, .55, M('alum'), .14, 96, 'x'); cyl(1.55, 0, 0, 1.16, .3, M('rubberk'), .1, 96, 'x'); shot(s, 'collar', 4.2, 4.2, 40)
Zp = -12
def lever():
    s = fresh(); bezel(rrect(-6.4, -12.4, 12.8, 24.8, 2.2), rrect(-4.6, -10.2, 9.2, 20.4, 1.0), 0, 1.3, M('panelk'), .3); box(-5, -11, -9, 10, 22, .4, M('slotk'), 0)
    [screw(x, y, 1.28, .34) for x in (-5.5, 5.5) for y in (-11.1, 11.1)]; cyl(0, 0, Zp, 12, 9.0, brushed('alum', 'X'), .1, 256, 'x'); cyl(0, 0, Zp, 12.03, 1.9, M('slotk'), .02, 256, 'x'); [cyl(x, 0, Zp, 12.09, .16, M('knurl'), .04, 256, 'x') for x in (-1, 1)]
    b = set(P.COL.objects); box(-.5, -.32, -11, 1.0, .64, 14.6, M('alum'), .14); cyl(0, 0, 3.4, 1.0, 1.3, M('knurl'), .2, 64); cyl(0, 0, 4.6, 1.25, 6.4, M('rubberk'), .3, 96, 'x'); [cyl(x, 0, 4.6, 1.31, .22, M('rubberk'), .1, 96, 'x') for x in [-2.6+k*.52 for k in range(11)]]
    [cyl(x, 0, 4.6, 1.42, .75, M('alum'), .2, 96, 'x') for x in (-3.5, 3.5)]; e = pivot(b, (0, 0, Zp)); arm = set(P.COL.objects)-b; only(arm, False); shot(s, 'plate', 14, 25.6, 26); only(arm, True); shot(s, 'lever', 14, 25.6, 26, n=33, move=lambda i: setattr(e, 'rotation_euler', (R(-32+i*2), 0, 0)))
def valve():
    s = fresh(); cyl(0, 0, -3, 6.4, 1.2, M('base'), .35, 128); cyl(0, 0, -1.9, 4.2, 1.2, M('alum'), .3, 128); [cyl(5.3*math.cos(a), 5.3*math.sin(a), -1.9, .52, .55, M('alum'), .1, 6) for a in [k*math.tau/8+.39 for k in range(8)]]
    b = set(P.COL.objects); cyl(0, 0, -.8, 1.1, 3.4, M('knurl'), .1, 64)
    bpy.ops.mesh.primitive_torus_add(major_radius=8, minor_radius=.82, major_segments=160, minor_segments=32, location=(0, 0, 2.4)); P.finish(add(bpy.context.object, M('enamelb')), 0)
    for k in range(15): a = k*math.tau/15+.2094; bpy.ops.mesh.primitive_uv_sphere_add(radius=.98, location=(8.1*math.cos(a), 8.1*math.sin(a), 2.4)); o = bpy.context.object; o.scale = (1, 1, .9); P.finish(add(o, M('enamelb')), 0)
    for k in range(5): a = R(90+72*k); tube([(1.4*math.cos(a), -1.4*math.sin(a), 2.0), (4.6*math.cos(a), -4.6*math.sin(a), 1.7), (7.7*math.cos(a), -7.7*math.sin(a), 2.4)], .5, M('enamelb'), 16)
    cyl(0, 0, 1.4, 2.1, 1.5, M('enamelb'), .4, 96); cyl(0, 0, 2.8, 1.35, .3, M('alum'), .1, 96); cyl(0, 0, 3.0, .85, .75, M('alum'), .12, 6); e = pivot(b, (0, 0, 0)); top = set(P.COL.objects)-b; only(top, False); shot(s, 'flange', 19.6, 19.6, 24); only(top, True); shot(s, 'valve', 19.6, 19.6, 24, n=24, move=lambda i: setattr(e, 'rotation_euler', (0, 0, R(-3*i))))
def ribs(r, h, z, axis, m, x=0, n=60, w=.42):
    for k in range(n):
        a = k*math.tau/n
        if axis == 'y': o = box(-w/2, -h/2, r-.12, w, h, .34, m, .1); o.matrix_basis = Matrix.Translation((0, 0, z)) @ Matrix.Rotation(a, 4, 'Y') @ o.matrix_basis
        else: o = box(x-h/2, -w/2, r-.12, h, w, .34, m, .1); o.matrix_basis = Matrix.Translation((0, 0, z)) @ Matrix.Rotation(a, 4, 'X') @ o.matrix_basis
def wheel():
    s = fresh(); bezel(rrect(-11, -3.6, 22, 7.2, 1.6), rrect(-9.6, -2.5, 19.2, 5.0, .7), 0, 1.0, M('panelk'), .25); box(-10, -3, -8, 20, 6, .3, M('slotk'), 0); [screw(x, 0, .98, .26) for x in (-10.3, 10.3)]
    b = set(P.COL.objects); cyl(0, 0, -9, 9.9, 4.7, M('knurl'), .3, 256, 'y'); ribs(9.9, 4.3, -9, 'y', M('alum')); e = pivot(b, (0, 0, -9)); shot(s, 'wheel', 23, 8.4, 30, n=8, move=lambda i: setattr(e, 'rotation_euler', (0, R(i*.75), 0)))
def drum():
    s = fresh(); bezel(rrect(-11, -11.5, 22, 23, 2.4), rrect(-9.3, -9.8, 18.6, 19.6, 1.2), 0, 1.4, M('panelk'), .32); box(-10, -10.6, -12, 20, 21.2, .3, M('slotk'), 0); [screw(x, y, 1.38, .34) for x in (-10.1, 10.1) for y in (-10.6, 10.6)]
    cyl(0, 0, -10.6, 11, 14.4, M('satin'), .15, 256, 'x'); [cyl(x, 0, -10.6, 11.15, .22, M('alum'), .05, 256, 'x') for x in (-7.1, 7.1)]
    b = set(P.COL.objects); [cyl(x, 0, -10.6, 10.8, 1.5, M('knurl'), .15, 256, 'x') for x in (-8.15, 8.15)]; [ribs(10.8, 1.4, -10.6, 'x', M('alum'), x) for x in (-8.15, 8.15)]; e = pivot(b, (0, 0, -10.6)); shot(s, 'drum', 23, 24, 26, n=8, move=lambda i: setattr(e, 'rotation_euler', (R(i*.75), 0, 0)))
def vial(name, r, l, px, port):   # скляна колба з металевими кришками; рідину домальовує сторінка
    s = fresh(); g = glass(); gtube(r, l, g)
    for q_ in (-1, 1): cyl(0, q_*(l/2+.35), 0, r*1.07, 1.3, M('alum'), .2, 160, 'y'); cyl(0, q_*(l/2-.42), 0, r*1.05, .3, M('rubberk'), .1, 160, 'y'); cyl(0, q_*(l/2+.35), 0, r*1.09, .26, M('knurl'), .06, 160, 'y'); cyl(0, q_*(l/2+1.3), 0, r*port, .9, M('knurl'), .14, 96, 'y')
    shot(s, name, r*2.3, l+4, px)
def capsule(): vial('capsule', 2.3, 10, 40, .5)
def tank(): vial('tank', 5.2, 5.4, 30, .22)
def dock():
    s = fresh(); plate(rrect(-5.2, -10.4, 10.4, 20.8, 2.0), -4, 1.2, M('panelk'), (), .3); plate(rrect(-3.1, -8.1, 6.2, 16.2, 1.6), -2.82, .06, M('slotk'), (), .01); [screw(x, y, -2.84, .32) for x in (-4.2, 4.2) for y in (-9.4, 9.4)]
    for y in (-8.9, 8.9): cyl(0, y, -1.2, 1.9, 1.6, M('alum'), .25, 128, 'y'); cyl(0, y, -1.2, 2.15, .5, M('knurl'), .12, 128, 'y')
    shot(s, 'dock', 11.4, 21.8, 30)
for n in want.split(','): globals()[n]()
