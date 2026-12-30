# Стіл для «Ігор і сцен»: blender -b --factory-startup -P desk.py -- <тека картинок монітора> <вихід> <сцени через кому|mask> <ширина> <якість>
# ПК — справжня модель програми (ui-variants/3d/real.py); решта в тих самих одиницях, 1 ≈ 1,5 см.
import sys, os, math, json; D3 = os.path.join(os.path.dirname(os.path.abspath(__file__)), '../../ui-variants/3d'); sys.path.insert(0, D3)
import setup as S, parts as P, real as Q, bpy
from parts import box, cyl, tube, plate, rrect, M, R, add, coll
from mathutils import Vector, Matrix
art, out, want, wide, samples = sys.argv[-5:]; os.makedirs(out, exist_ok=True); W = int(wide); HH = int(W*.88); s = S.reset(); s.render.use_persistent_data = True; C = bpy.data.collections
P.MATS.update(wall=('dbe7f3', 0, .8), wall2=('cfdeed', 0, .8), slab=('f1f5fa', 0, .5), pot=('f2f5f9', 0, .4, .3), leaf=('4d9a78', 0, .55), leaf2=('3a8268', 0, .55), shell=('272c35', 0, .45, .25), cone=('12151b', 0, .6), capk=('eef2f7', 0, .5), capd=('5b6d86', 0, .5),
 padw=('f4f6fa', 0, .4, .3), mug=('2e78c8', 0, .3, .6), brassy=('d9a860', 1, .3), paper=('fbfdff', 0, .7), blueb=('2b7fd8', 0, .5), pin=('ff5a4a', 0, .3, .6), mat_=('33435c', 0, .9))
T = -1.5  # верх стільниці
# ——— кімната ———
def wood():
    m = bpy.data.materials.new('wood'); m.use_nodes = True; n = m.node_tree.nodes; l = m.node_tree.links; p = n['Principled BSDF']; t = n.new('ShaderNodeTexCoord'); mp = n.new('ShaderNodeMapping'); mp.inputs['Scale'].default_value = (.03, .34, .3); z = n.new('ShaderNodeTexNoise'); z.inputs['Scale'].default_value = 3; z.inputs['Detail'].default_value = 8; z.inputs['Distortion'].default_value = .6
    r = n.new('ShaderNodeValToRGB'); r.color_ramp.elements[0].position = .32; r.color_ramp.elements[1].position = .7; r.color_ramp.elements[0].color = P.hexc('b98a5e'); r.color_ramp.elements[1].color = P.hexc('dcb487'); l.new(t.outputs['Object'], mp.inputs['Vector']); l.new(mp.outputs['Vector'], z.inputs['Vector']); l.new(z.outputs[0], r.inputs['Fac']); l.new(r.outputs['Color'], p.inputs['Base Color']); p.inputs['Roughness'].default_value = .42; p.inputs['Coat Weight'].default_value = .15; return m
X0, X1, Y0, Y1, TOP = -52, 27, -11, 31, 28
coll('room'); w = wood()
box(X0, Y0, T-.9, X1-X0, Y1-Y0, .9, w, .3); box(X0, Y0, T-2.4, X1-X0-.5, Y1-Y0-.5, 1.6, M('slab'), .3)
box(X0-2, Y0-2, T-2.2, X1-X0+2, 2, TOP-T+2.2, M('wall'), .5)
# бокова стіна з вікном
wy0, wy1, wz0, wz1 = 1, 21, 8, 23
for a in ((X0-2, Y0-.6, T-2.2, 2, Y1-Y0+.6, wz0-T+2.2), (X0-2, Y0-.6, wz1, 2, Y1-Y0+.6, TOP-wz1), (X0-2, Y0-.6, wz0, 2, wy0-Y0+.6, wz1-wz0), (X0-2, wy1, wz0, 2, Y1-wy1, wz1-wz0)): box(*a, M('wall2'), .04)
for a in ((X0-.5, wy0-.6, wz0-.7, 1, wy1-wy0+1.2, .8), (X0-.5, wy0-.6, wz1-.1, 1, wy1-wy0+1.2, .8), (X0-.5, wy0-.6, wz0, 1, .7, wz1-wz0), (X0-.5, wy1-.1, wz0, 1, .7, wz1-wz0), (X0-.6, (wy0+wy1)/2-.25, wz0, .7, .5, wz1-wz0)): box(*a, M('slab'), .12)
bpy.ops.mesh.primitive_plane_add(size=1, location=(X0-1.6, -(wy0+wy1)/2, (wz0+wz1)/2), rotation=(0, R(90), 0)); o = bpy.context.object; o.scale = (wz1-wz0, wy1-wy0, 1)
def emit(name, col='ffffff', e=1.0, img=None):
    m = bpy.data.materials.new(name); m.use_nodes = True; n = m.node_tree.nodes; p = n['Principled BSDF']; p.inputs['Base Color'].default_value = (0, 0, 0, 1); p.inputs['Roughness'].default_value = .2; p.inputs['Emission Color'].default_value = P.hexc(col); p.inputs['Emission Strength'].default_value = e
    if img: i = n.new('ShaderNodeTexImage'); i.name = 'art'; m.node_tree.links.new(i.outputs['Color'], p.inputs['Emission Color'])
    return m
add(o, emit('sky'))
# ——— монітор ———
coll('monitor'); MX, MW, MH, MY, MZ = -26, 33, 33*9/16, -2, 4.6
box(MX-6, MY-4, T, 12, 8.5, .7, M('metal'), .3); box(MX-1.4, MY-3.2, T+.5, 2.8, 1.3, 14, M('metal'), .3); box(MX-MW/2-.5, MY-1.6, MZ-.9, MW+1, 1.7, MH+1.4, M('shell'), .4); box(MX-MW/2-.35, MY+.02, MZ-.75, MW+.7, .12, MH+1.1, M('glass'), .1)
bpy.ops.mesh.primitive_plane_add(size=1, location=(MX, -(MY+.16), MZ+MH/2), rotation=(R(90), 0, 0)); o = bpy.context.object; o.scale = (MW, MH, 1); add(o, emit('art', img=1)); o.name = 'tv'
# стрічка за монітором світить на стіну
coll('bias'); bpy.ops.mesh.primitive_plane_add(size=1, location=(MX, -(MY-1.75), MZ+MH/2), rotation=(R(-90), 0, 0)); o = bpy.context.object; o.scale = (MW*.86, MH*.8, 1); add(o, emit('bias'))
# ——— колонки ———
coll('speakers')
for x in (MX-MW/2-7.6, MX+MW/2+1.9):
    box(x, -3.4, T+.5, 5.8, 6.6, 11, M('shell'), .7); box(x+.5, -2.9, T, 4.8, 5.6, .6, M('cone'), .1)
    for z, r in ((T+4.1, 2.05), (T+8.6, 1.25)):
        cx = x+2.9; cyl(cx, 3.22, z, r+.32, .12, M('metal'), .04, axis='y'); cyl(cx, 3.28, z, r, .1, M('cone'), .03, axis='y')
        bpy.ops.mesh.primitive_torus_add(major_radius=r*.8, minor_radius=r*.13, major_segments=64, location=(cx, -3.32, z), rotation=(R(90), 0, 0)); P.finish(add(bpy.context.object, M('soft')), 0)
        bpy.ops.mesh.primitive_uv_sphere_add(radius=r*.42, location=(cx, -3.2, z)); q = bpy.context.object; q.scale = (1, .45, 1); P.finish(add(q, M('blueb')), 0)
# ——— ПК ———
have = set(C)
Q.board('D:/opti-3d/out'); Q.radiator(); Q.pump(); Q.rails(); [Q.ram(i) for i in (1, 3)]; Q.gpu(); Q.post(); [Q.nvme(i, f'n{i}') for i in (0, 1)]; Q.tubes(0)
coll('pcfeet'); [cyl(x, y, T, .8, 1.2, M('metal'), .1) for x in (1.4, 19) for y in (1.6, 15.4)]
PC = [c for c in C if c not in have]
bpy.data.materials['screen'].node_tree.nodes['art'].image = bpy.data.images.load('D:/opti-3d/out/eye1/00.png')
# ——— клавіатура, миша, геймпад ———
coll('desk'); plate(rrect(-40.5, 13.6, 38, 14.6, 1.2), T, .12, M('mat_'), (), .04)
kx, ky = -38.6, 16; box(kx, ky, T+.1, 24, 9.4, .8, M('padw'), .35)
rows = [(1,)*15, (1.5,)+(1,)*12+(1.5,), (1.8,)+(1,)*11+(2.2,), (2.3,)+(1,)*10+(2.7,), (1.3, 1.3, 1.3, 6.2, 1.3, 1.3, 1.3, 1)]
for j, row in enumerate(rows):
    x = kx+.9; k = 22.2/sum(row)
    for i, u in enumerate(row): box(x+.09, ky+.75+j*1.62, T+.8, u*k-.18, 1.42, .55, M('capd' if (j, i) in ((0, 0), (2, 0), (3, 0), (3, len(row)-1), (2, len(row)-1), (0, 14)) else 'capk'), .16); x += u*k
bpy.ops.mesh.primitive_uv_sphere_add(radius=1, segments=64, ring_count=32, location=(-7.8, -20.6, T+.35)); q = bpy.context.object; q.scale = (2.1, 3.4, 1.75); P.finish(add(q, M('padw')), 0); box(-7.92, 17.5, T+1.4, .24, 2.2, .62, M('capd'), .1)
coll('pad')
def pad():
    b = set(P.COL.objects); half = [(0, -2.5), (2.6, -2.7), (4.4, -3), (6, -2.6), (7.1, -1.2), (7.9, 1.2), (8.3, 3.6), (7.9, 5), (6.7, 5.4), (5.4, 4.5), (4.2, 2.7), (3, 2), (0, 1.9)]
    pts = half+[(-x, y) for x, y in half[-2:0:-1]]
    # згладити контур
    for _ in range(3): pts = [q for a, c in zip(pts, pts[1:]+pts[:1]) for q in ((a[0]*.75+c[0]*.25, a[1]*.75+c[1]*.25), (a[0]*.25+c[0]*.75, a[1]*.25+c[1]*.75))]
    plate(pts, 0, 2.3, M('padw'), (), .95)
    for x, y in ((-2.6, 1), (2.6, 1)): cyl(x, y, 2.15, 1.25, .25, M('soft'), .1); cyl(x, y, 2.3, .5, .6, M('cone'), .05); cyl(x, y, 2.8, .95, .35, M('cone'), .14)
    box(-5.9, -1.35, 2.2, 2.1, .7, .35, M('soft'), .12); box(-5.2, -2.05, 2.2, .7, 2.1, .35, M('soft'), .12)
    for dx, dy, m in ((0, -.95, 'blueb'), (.95, 0, 'pin'), (0, .95, 'leaf'), (-.95, 0, 'brassy')): cyl(4.85+dx, -1+dy, 2.2, .42, .4, M(m), .12)
    cyl(0, -1.2, 2.2, .6, .2, M('glow'), .06)
    for x in (-5, 5): box(x-1.4, -3.4, .9, 2.8, 1, 1, M('soft'), .4)
    Q.moved(b, Matrix.Translation((8.5, -24.6, T)) @ Matrix.Rotation(R(-14), 4, 'Z'))
pad()
# ——— лампа: стоїть у лівому куті ———
coll('lamp'); lx, ly = -47, 13.5; cyl(lx, ly, T, 3.1, .7, M('padw'), .2); tube([(lx, ly, T+.6), (lx-.2, ly, 7), (lx+.6, ly-.4, 14), (lx+4, ly-1.6, 18.6), (lx+7.4, ly-2.8, 18.2)], .34, M('brassy'))
hx, hy, hz = lx+8.4, ly-3.1, 15.6; bpy.ops.mesh.primitive_cone_add(vertices=96, radius1=3.6, radius2=1.3, depth=3.4, end_fill_type='NOTHING', location=(hx, -hy, hz+1.2)); q = add(bpy.context.object, M('padw')); P.finish(q, 0); z = q.modifiers.new('s', 'SOLIDIFY'); z.thickness = .16
cyl(hx, hy, hz+2.8, 1.2, .9, M('brassy'), .2); bpy.ops.mesh.primitive_uv_sphere_add(radius=1.25, location=(hx, -hy, hz+.8)); P.finish(add(bpy.context.object, emit('bulb')), 0)
# ——— горнятко й рослина ———
coll('small'); cyl(-46.6, 26, T, 2.5, 3.6, M('pot'), .3); import random; random.seed(5)
for i in range(17):
    a, l, h = i*2.4, 2.2+random.random()*2.6, 4+random.random()*5; pts = [(-46.6, 26, T+3.2), (-46.6+l*.45*math.cos(a), 26+l*.45*math.sin(a), T+3.2+h*.8), (-46.6+l*math.cos(a), 26+l*math.sin(a), T+3.2+h)]
    tube(pts, .07, M('leaf2')); bpy.ops.mesh.primitive_uv_sphere_add(radius=1, segments=24, ring_count=12, location=(pts[2][0], -pts[2][1], pts[2][2]), rotation=(R(20*math.sin(a)), R(35*math.cos(a)), -a)); q = bpy.context.object; q.scale = (1.7, .85, .12); P.finish(add(q, M('leaf' if i % 3 else 'leaf2')), 0)
cyl(22.5, 23.5, T, 1.7, 3.6, M('mug'), .18); cyl(22.5, 23.5, T+3.4, 1.42, .24, M('cone'), 0)
bpy.ops.mesh.primitive_torus_add(major_radius=1.05, minor_radius=.28, location=(20.7, -23.5, T+1.9), rotation=(R(90), 0, 0)); P.finish(add(bpy.context.object, M('mug')), 0)
# ——— вікно, приколоте до стіни ———
coll('note'); b = set(P.COL.objects); nx, nz = 12, 18.5; box(nx-7, Y0+.02, nz-5, 14, .35, 10, M('paper'), .15); box(nx-7, Y0+.36, nz+3, 14, .06, 2, M('blueb'), .03); [cyl(nx+3.4+k*1.2, Y0+.46, nz+4, .32, .05, M('paper'), .01, 32, axis='y') for k in range(3)]
for k, l in enumerate((9.5, 11, 7)): box(nx-5.6, Y0+.36, nz+1-k*1.7, l, .05, .6, M('wall2'), .02)
cyl(nx, Y0+1.1, nz+5.1, .3, 1.4, M('silver'), .05, axis='y'); cyl(nx, Y0+2, nz+5.1, .95, .8, M('pin'), .25, axis='y'); cyl(nx, Y0+1.4, nz+5.1, 1.25, .3, M('pin'), .12, axis='y')
OBJ = dict(monitor=['monitor'], pc=[c.name for c in PC], speakers=['speakers'], pad=['pad'], note=['note'], lamp=['lamp'])
# ——— світло ———
nodes = lambda k: bpy.data.materials[k].node_tree.nodes['Principled BSDF'].inputs
wd = bpy.data.worlds.new('w'); s.world = wd; wd.use_nodes = True; bg = wd.node_tree.nodes['Background'].inputs
def area(name, loc, to, size, kind='AREA'):
    d = bpy.data.lights.new(name, kind); o = bpy.data.objects.new(name, d); s.collection.objects.link(o); o.location = loc; o.rotation_euler = (Vector(to)-Vector(loc)).to_track_quat('-Z', 'Y').to_euler()
    if kind == 'AREA': d.size = size
    else: d.spot_size = R(118); d.spot_blend = .7; d.shadow_soft_size = size
    return d
key = area('key', (30, -70, 90), (-16, -8, 4), 40); fill = area('fill', (90, -10, 40), (-10, -8, 4), 50); lamp = area('lampl', (hx, -hy, hz+.2), (hx+1.5, -hy, 0), 1.6, 'SPOT'); sun = area('win', (X0-34, 6, 44), (-26, -16, 0), 10)
for m in bpy.data.materials:  # сяйво кольору ока, як у програмі
    if m.name.startswith(('g_', 'd_', 'k_')) or m.name in ('ringglow',):
        for q in [q for q in m.node_tree.nodes if q.type == 'VALTORGB']:
            e = q.color_ramp.elements; dark = m.name.startswith('d_')
            for i, x in enumerate(e): x.color = P.hexc((('0b3a66', '0d4f86', '0a3560', '0b4a74') if dark else ('35c8ff', '1f8bff', '3fb0ff', '6fe0ff'))[i % 4])
GLOW = [m for m in bpy.data.materials if m.name.startswith(('g_', 'd_', 'k_')) or m.name in ('glow', 'ring', 'bar', 'ram_on', 'cyan', 'mag', 'pump')]; base = {m.name: nodes(m.name)['Emission Strength'].default_value for m in GLOW}
#        світло кімнати      ключове           бокове    лампа            вікно (колір, сила, сонце)     монітор  стрічка            ПК
L = dict(
 idle=(('eaf3fc', .95), ('fffaf2', 46000), 14000, ('ffe2b8', 0), ('d8efff', 2.6, 'fff0d6', 30000), .95, ('ffffff', 0), 1),
 game=(('34489a', .55), ('9ab0ff', 8000), 6500, ('ffb070', 0), ('3a4f9a', .7, '5c84ff', 3000), 1.5, ('1f6dff', 5), 2.6),
 work=(('f2f7fd', 1.1), ('ffffff', 60000), 18000, ('fff4e2', 5000), ('f6fbff', 4.2, 'fff4e0', 80000), 1.05, ('ffffff', 0), .8),
 movie=(('24384e', .42), ('9ab4d4', 3600), 2200, ('ffb070', 0), ('1a2c48', .3, '4a6a9a', 400), 2.6, ('ff9a50', 2.2), .4),
 night=(('343c78', .5), ('8e9ce0', 3600), 2600, ('ffa95c', 11000), ('2c3e80', .6, '8fa4ff', 3600), 1.5, ('ff8a3c', 0), .15))
if want != 'mask': bpy.data.materials['art'].node_tree.nodes['art'].image = bpy.data.images.load(f'{art}/idle.png')
v = Vector((1, -1, 1)).normalized(); cam = bpy.data.cameras.new('c'); cam.type = 'ORTHO'; cam.clip_end = 900; cam.ortho_scale = 92; co = bpy.data.objects.new('c', cam); s.collection.objects.link(co); s.camera = co; CC = Vector((-12.6, -10, 12.9)); co.location = CC+v*300; co.rotation_euler = v.to_track_quat('Z', 'Y').to_euler()
s.render.resolution_x, s.render.resolution_y = W, HH; k = W/92
def scr(x, y, z): dx, dy, dz = x-CC.x, y+CC.y, z-CC.z; return [round(((dx-dy)*.70710678*k+W/2)/W, 5), round((((dx+dy)*.40824829-dz*.81649658)*k+HH/2)/HH, 5)]
json.dump(dict(tv=[scr(MX-MW/2, MY+.16, MZ+MH), scr(MX+MW/2, MY+.16, MZ+MH), scr(MX-MW/2, MY+.16, MZ)], ratio=HH/W), open(f'{out}/geo.json', 'w'))
if os.environ.get('PC'):  # сам ПК більшим, для другого варіанта
    for o in bpy.data.objects: o.hide_render = o.type in ('MESH', 'CURVE', 'FONT') and not any(c in PC for c in o.users_collection) and not (o.parent and any(c in PC for c in o.parent.users_collection))
    cam.ortho_scale = 33; co.location = Vector((10.3, -7.2, 1.6))+v*300; s.render.resolution_y = int(W*.76)
if want == 'mask':
    s.cycles.use_denoising = False; s.view_settings.view_transform = 'Raw'; bg['Strength'].default_value = 0; e = emit('one'); h = bpy.data.materials.new('hold'); h.use_nodes = True; h.node_tree.nodes.clear(); q = h.node_tree.nodes.new('ShaderNodeHoldout'); h.node_tree.links.new(q.outputs[0], h.node_tree.nodes.new('ShaderNodeOutputMaterial').inputs[0])
    for d in (key, fill, lamp, sun): d.energy = 0
    for name, cs in OBJ.items():
        for o in bpy.data.objects:
            if o.type not in ('MESH', 'CURVE', 'FONT'): continue
            m = e if any(c.name in cs for c in o.users_collection) or (o.parent and any(c.name in cs for c in o.parent.users_collection)) else h
            for sl in o.material_slots: sl.link = 'OBJECT'; sl.material = m
        S.shoot(f'{out}/mask-{name}.png', 16)
else:
    for n in want.split(','):
        (wc, we), (kc, ke), fe, (lc, le), (sc, se, uc, ue), te, (bc, be), pc = L[n]
        bg['Color'].default_value = P.hexc(wc); bg['Strength'].default_value = we; key.color = P.hexc(kc)[:3]; key.energy = ke; fill.color = P.hexc(kc)[:3]; fill.energy = fe; lamp.color = P.hexc(lc)[:3]; lamp.energy = le; sun.color = P.hexc(uc)[:3]; sun.energy = ue
        nodes('sky')['Emission Color'].default_value = P.hexc(sc); nodes('sky')['Emission Strength'].default_value = se; nodes('bulb')['Emission Color'].default_value = P.hexc(lc); nodes('bulb')['Emission Strength'].default_value = 9 if le else .25
        bpy.data.materials['art'].node_tree.nodes['art'].image = bpy.data.images.load(f'{art}/{n}.png'); nodes('art')['Emission Strength'].default_value = te; nodes('bias')['Emission Color'].default_value = P.hexc(bc); nodes('bias')['Emission Strength'].default_value = be
        nodes('screen')['Emission Strength'].default_value = min(1.2, .4+pc*.3)
        for m in GLOW: nodes(m.name)['Emission Strength'].default_value = base[m.name]*pc
        S.shoot(f'{out}/{n}.png', int(samples))
