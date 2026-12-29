# Деталі ПК для Opti: усе збудовано кодом, без чужих моделей. x — праворуч-униз, y — ліворуч-униз, z — угору.
import bpy, bmesh, math, os, random
from mathutils import Vector
R = math.radians
COL = None  # куди складати нові обʼєкти

def coll(name):
    global COL
    COL = bpy.data.collections.new(name); bpy.context.scene.collection.children.link(COL); return COL
def add(o, mat=None):
    for c in list(o.users_collection): c.objects.unlink(o)
    COL.objects.link(o)
    if mat: o.data.materials.append(mat)
    return o
def hexc(h): return tuple(((int(h[i:i+2], 16)/255+.055)/1.055)**2.4 if int(h[i:i+2], 16) > 10 else int(h[i:i+2], 16)/255/12.92 for i in (0, 2, 4)) + (1,)
def mat(name, color, metal=0, rough=.45, coat=0, emit=0, brushed=0, grain=0, alpha=1, trans=0):
    m = bpy.data.materials.get(name)
    if m: return m
    m = bpy.data.materials.new(name); m.use_nodes = True; n = m.node_tree.nodes; l = m.node_tree.links; p = n['Principled BSDF']
    p.inputs['Base Color'].default_value = hexc(color); p.inputs['Metallic'].default_value = metal; p.inputs['Roughness'].default_value = rough
    p.inputs['Coat Weight'].default_value = coat; p.inputs['Coat Roughness'].default_value = .12; p.inputs['Transmission Weight'].default_value = trans
    if emit: p.inputs['Emission Color'].default_value = hexc(color); p.inputs['Emission Strength'].default_value = emit
    if brushed or grain:
        t = n.new('ShaderNodeTexCoord'); mp = n.new('ShaderNodeMapping'); nz = n.new('ShaderNodeTexNoise'); bp = n.new('ShaderNodeBump')
        mp.inputs['Scale'].default_value = (1.2, 60, 60) if brushed else (1, 1, 1); nz.inputs['Scale'].default_value = 3 if brushed else 55; nz.inputs['Detail'].default_value = 4
        l.new(t.outputs['Object'], mp.inputs['Vector']); l.new(mp.outputs['Vector'], nz.inputs['Vector']); l.new(nz.outputs[0], bp.inputs['Height'])
        bp.inputs['Strength'].default_value = brushed or grain; bp.inputs['Distance'].default_value = .02; l.new(bp.outputs['Normal'], p.inputs['Normal'])
    return m
def finish(o, bev, seg=3):
    if bev:
        b = o.modifiers.new('b', 'BEVEL'); b.width = bev; b.segments = seg; b.limit_method = 'ANGLE'; b.angle_limit = R(35); b.harden_normals = True
    for p in o.data.polygons: p.use_smooth = True
    return o
def box(x, y, z, w, d, h, m, bev=.05, rot=0):
    bpy.ops.mesh.primitive_cube_add(size=1, location=(x+w/2, -(y+d/2), z+h/2), rotation=(0, 0, -R(rot))); o = bpy.context.object; o.scale = (w, d, h)
    bpy.ops.object.transform_apply(location=False, rotation=False, scale=True); return finish(add(o, m), min(bev, w*.45, d*.45, h*.45))
def cyl(x, y, z, r, h, m, bev=.04, v=64, axis='z'):
    rot = {'z': (0, 0, 0), 'x': (0, R(90), 0), 'y': (R(90), 0, 0)}[axis]; bpy.ops.mesh.primitive_cylinder_add(vertices=v, radius=r, depth=h, rotation=rot, location=(x, -y, z+h/2) if axis == 'z' else (x, -y, z)); o = add(bpy.context.object, m)
    return finish(o, min(bev, r*.4, h*.4))
def tube(pts, r, m, res=12):
    c = bpy.data.curves.new('t', 'CURVE'); c.dimensions = '3D'; c.bevel_depth = r; c.bevel_resolution = 6; s = c.splines.new('BEZIER'); s.bezier_points.add(len(pts)-1)
    for bp, p in zip(s.bezier_points, pts): bp.co = (p[0], -p[1], p[2]); bp.handle_left_type = bp.handle_right_type = 'AUTO'
    c.resolution_u = res; c.use_fill_caps = True; o = bpy.data.objects.new('t', c); COL.objects.link(o); c.materials.append(m); return o
def plate(outline, z, h, m, holes=(), bev=.05):
    # Пластина за контуром із круглими отворами (cx, cy, r)
    c = bpy.data.curves.new('p', 'CURVE'); c.dimensions = '2D'; c.fill_mode = 'BOTH'; c.extrude = h/2-bev; c.bevel_depth = bev; c.bevel_resolution = 2; c.offset = -bev
    def ring(pts):
        s = c.splines.new('POLY'); s.points.add(len(pts)-1); s.use_cyclic_u = True
        for q, (x, y) in zip(s.points, pts): q.co = (x, -y, 0, 1)
    ring(outline)
    for cx, cy, r in holes: ring([(cx+r*math.cos(a*math.tau/96), cy+r*math.sin(a*math.tau/96)) for a in range(96)])
    o = bpy.data.objects.new('p', c); o.location.z = z+h/2; COL.objects.link(o); c.materials.append(m); return o
def rrect(x, y, w, d, r, n=8):
    out = []
    for cx, cy, a0 in ((x+w-r, y+d-r, 0), (x+r, y+d-r, 90), (x+r, y+r, 180), (x+w-r, y+r, 270)): out += [(cx+r*math.cos(R(a0+90*i/n)), cy+r*math.sin(R(a0+90*i/n))) for i in range(n+1)]
    return out
def label(t, x, y, z, s, m, rot=0, lie='z'):
    c = bpy.data.curves.new('l', 'FONT'); c.body = t; c.size = s; c.extrude = .004; c.font = bpy.data.fonts.load('C:/Windows/Fonts/bahnschrift.ttf', check_existing=True); o = bpy.data.objects.new('l', c); COL.objects.link(o); c.materials.append(m)
    # Точка (x, y, z) — середина напису, а не його початок.
    bpy.context.view_layer.update(); b = o.bound_box; c.offset_x, c.offset_y = -(b[0][0]+b[6][0])/2, -(b[0][1]+b[6][1])/2
    o.location = (x, -y, z); o.rotation_euler = {'z': (0, 0, -R(rot)), 'y': (R(90), 0, 0), 'x': (R(90), 0, R(90))}[lie]; return o
def screw(x, y, z, r=.16):
    cyl(x, y, z, r, .1, M('steel'), .03, 32); box(x-r*.7, y-.025, z+.085, r*1.4, .05, .03, M('dark'), 0, 45); box(x-r*.7, y-.025, z+.085, r*1.4, .05, .03, M('dark'), 0, -45)

MATS = dict(
 white=('f3f6fa', 0, .38, .3), alu=('d5dbe3', 1, .3, 0, 0, .25), fin=('dfe5ec', 1, .26), steel=('b9c1cc', 1, .22), copper=('e39a6c', 1, .2), nickel=('e4e4e2', 1, .12), gold=('eabf63', 1, .25), brass=('d9b56a', 1, .3),
 dark=('1a2230', 0, .5), black=('10151e', 0, .42, .2), soft=('232d3d', 0, .62, 0, 0, 0, .1), blade=('27374b', 0, .34, .35), blade2=('2b3646', 0, .3, .5),
 coral=('ff7a45', 0, .36, .6, 0, 0, .05), coral2=('d9501f', 0, .42, .4), teal=('27a9c9', .75, .32, .3, 0, .22), teal2=('157f9c', .7, .36, .2), frost=('eafcff', 0, .35, .2), slot=('1d2736', 0, .5), slotw=('dfe6ee', 0, .4, .2),
 pcbk=('16202e', 0, .4, .4), chip=('0e131b', 0, .5), chipt=('9fb0c4', 0, .6), sticker=('fbfcfe', 0, .55), yellow=('ffc93d', 0, .45), tag=('0f2740', 0, .5), ring=('eafcff', 0, .35, .2), bar=('eafcff', 0, .35, .2), ram_on=('eafcff', 0, .35, .2), led=('3ddc84', 0, .4, 0, 6), usb=('2f7de0', 0, .45), green=('7fd1a6', 0, .5))
def M(k): return mat(k, *MATS[k])

def fan(x, y, z, r, n=9, m='blade', h=.7, ring=False, hub=.3, name='fan', cap='sticker'):
    # Крильчатка: лопаті з круткою, серпом і товщиною. Обертається навколо власної осі z.
    bm = bmesh.new(); RS, CS = 14, 9; r0, r1 = r*hub*.96, r*(.985 if not ring else .95)
    for k in range(n):
        g = []
        for i in range(RS+1):
            t = i/RS; rr = r0+(r1-r0)*t; sweep = .42*t**1.5; ch = (1.02-.16*t)*math.tau/n*(.98 if t < .9 else .98-.5*(t-.9)/.1*.35); pitch = h*(.98-.35*t); row = []
            for j in range(CS+1):
                s = j/CS-.5; a = k*math.tau/n + sweep + s*ch; zz = -s*pitch + .10*h*math.cos(s*math.pi); row.append(bm.verts.new((rr*math.cos(a), rr*math.sin(a), zz)))
            g.append(row)
        for i in range(RS):
            for j in range(CS): bm.faces.new((g[i][j], g[i+1][j], g[i+1][j+1], g[i][j+1]))
    me = bpy.data.meshes.new(name); bm.to_mesh(me); bm.free(); o = bpy.data.objects.new(name, me); COL.objects.link(o); me.materials.append(M(m)); o.location = (x, -y, z)
    for p in me.polygons: p.use_smooth = True
    s = o.modifiers.new('s', 'SOLIDIFY'); s.thickness = .055; s.offset = 0; b = o.modifiers.new('b', 'BEVEL'); b.width = .02; b.segments = 2
    kids = [cyl(x, y, z-h*.45, r*hub, h*.98, M(m), .07), cyl(x, y, z+h*.53, r*hub*.74, .02, M(cap), .005)]
    if ring:
        bpy.ops.mesh.primitive_torus_add(major_radius=r*.965, minor_radius=.05, major_segments=128, location=(x, -y, z)); t = add(bpy.context.object, M(m)); t.scale.z = h*4.2; kids.append(t); finish(t, 0)
    for q in kids: q.parent = o; q.matrix_parent_inverse = o.matrix_world.inverted() if False else __import__('mathutils').Matrix.Translation(-Vector(o.location))
    return o

import lanes
def near(x, y, d, kit='desk'):
    for l in lanes.L[kit]:
        for (a, b), (c, e) in zip(l['p'], l['p'][1:]):
            L2 = (c-a)**2+(e-b)**2 or 1; t = max(0, min(1, ((x-a)*(c-a)+(y-b)*(e-b))/L2))
            if math.hypot(x-a-t*(c-a), y-b-t*(e-b)) < d: return True
    return False
def pcb(tex, name, w, h, at=(0, 0)):
    m = bpy.data.materials.new('pcb_'+name); m.use_nodes = True; n = m.node_tree.nodes; l = m.node_tree.links; p = n['Principled BSDF']
    t = n.new('ShaderNodeTexCoord'); mp = n.new('ShaderNodeMapping'); mp.inputs['Scale'].default_value = (1/w, 1/h, 1); mp.inputs['Location'].default_value = (-at[0]/w, 1+at[1]/h, 0); l.new(t.outputs['Object'], mp.inputs['Vector'])
    for f, cs in ((name+'.png', 'sRGB'), (name+'-bump.png', 'Non-Color')):
        i = n.new('ShaderNodeTexImage'); i.image = bpy.data.images.load(os.path.join(tex, f)); i.image.colorspace_settings.name = cs; l.new(mp.outputs['Vector'], i.inputs['Vector'])
        if cs == 'sRGB': l.new(i.outputs['Color'], p.inputs['Base Color'])
        else: b = n.new('ShaderNodeBump'); b.inputs['Strength'].default_value = .5; b.inputs['Distance'].default_value = .02; l.new(i.outputs['Color'], b.inputs['Height']); l.new(b.outputs['Normal'], p.inputs['Normal'])
    p.inputs['Roughness'].default_value = .36; p.inputs['Coat Weight'].default_value = .5; p.inputs['Coat Roughness'].default_value = .15; return m
def board(tex):
    coll('board'); m = pcb(tex, 'board', 20.4, 17)
    plate(rrect(0, 0, 20.4, 17, .45), -.3, .3, m, [(.6, .6, .2), (19.8, .6, .2), (.6, 16.4, .2), (19.8, 16.4, .2)], .03)
    for x, y in ((.6, .6), (19.8, .6), (.6, 16.4), (19.8, 16.4)): cyl(x, y, 0, .3, .03, M('gold'), .01); screw(x, y, .02, .2)
    # Порти на задньому краї
    box(-.25, 1.5, 0, 2.3, 7.4, 2.1, M('alu'), .1)
    for y, w, h, z, k in ((1.8, 1.2, .5, 1.2, 'usb'), (1.8, 1.2, .5, .4, 'usb'), (3.4, 1.2, .5, 1.2, 'dark'), (3.4, 1.2, .5, .4, 'dark'), (5, 1.4, 1.2, .4, 'dark'), (6.8, 1.6, .4, .5, 'dark'), (6.8, 1.6, .4, 1.2, 'dark')): box(-.3, y, z, .2, w, h, M(k), .02)
    box(.1, 1.8, 2.05, 1.7, 6.8, .1, M('white'), .06); label('OPTI', .95, 5.2, 2.16, .8, M('chipt'), -90)
    # Радіатори живлення
    for i in range(9): box(4.1+i*.62, .5, 0, .5, 1.35, 1.25-.05*(i % 2), M('alu'), .05)
    box(4, .75, 0, 5.6, .8, .95, M('white'), .06)
    for i in range(8): box(2.35, 2.5+i*.72, 0, 1.0, .58, 1.2, M('alu'), .05)
    box(2.5, 2.4, 0, .6, 5.8, .95, M('white'), .06)
    for i in range(7): box(4.4+i*.72, 2.02, 0, .52, .42, .34, M('soft'), .05)
    for i in range(6): cyl(9.8, 2.9+i*.62, 0, .19, .55, M('alu'), .04); cyl(9.8, 2.9+i*.62, .54, .15, .02, M('dark'), .005)
    # Сокет, памʼять, живлення
    box(4.9, 3.3, 0, 4.2, 4.2, .22, M('steel'), .06); box(5.4, 3.8, .2, 3.2, 3.2, .16, M('nickel'), .1)
    for i in range(4):
        x = 12.35+i*1.0; box(x, 1.1, 0, .52, 8, .42, M('slotw' if i % 2 else 'slot'), .05); box(x+.16, 1.4, .4, .2, 7.4, .04, M('dark'), 0); box(x+.05, .95, 0, .42, .4, .85, M('slotw'), .06); box(x+.05, 8.85, 0, .42, .4, .85, M('slotw'), .06)
    box(17.4, 1.7, 0, 1.0, 4.6, 1.0, M('slotw'), .06)
    for i in range(12):
        for j in range(2): box(17.52+j*.42, 1.85+i*.365, .95, .32, .28, .08, M('dark'), .02)
    # PCIe, чипсет, батарейка, SATA
    for y in (11.2, 14.7): box(2.6, y, 0, 8.6, .5, .55, M('steel'), .06); box(2.75, y+.16, .5, 8.3, .18, .06, M('dark'), 0); box(11.2, y+.05, 0, .4, .4, .7, M('slotw'), .05)
    box(2.6, 13.1, 0, 2.4, .42, .5, M('slot'), .05)
    box(12.3, 11.6, 0, 2.6, 2.6, .55, M('alu'), .12); [box(12.5, 11.85+i*.36, .5, 2.2, .18, .22, M('white'), .04) for i in range(6)]
    cyl(8.6, 13, 0, .72, .14, M('dark'), .03); cyl(8.6, 13, .1, .62, .14, M('nickel'), .04)
    for i in range(3): box(19.1, 5.4+i*1.25, 0, 1.1, 1.0, .6, M('slot'), .05); box(20.1, 5.6+i*1.25, .15, .14, .6, .12, M('dark'), 0)
    for x in (16.1, 18.1): box(x, 10.15, 0, 1.45, .55, .42, M('slot'), .04); cyl(x+.72, 15.35, 0, .2, .3, M('brass'), .03)
    random.seed(3)
    for _ in range(130):
        x, y = random.uniform(2.4, 19.6), random.uniform(.5, 16.4)
        if any(a < x < a+w and b < y < b+d for a, b, w, d in ((2, 2, 8.8, 7), (12, .7, 4, 8.7), (17.2, 1.5, 1.5, 5), (2.4, 11, 9.4, .9), (2.4, 14.5, 9.4, .9), (2.4, 12.9, 2.8, .8), (12.1, 11.4, 3, 3), (15.9, 10, 4, 5.8), (18.9, 5.2, 1.5, 4), (3.8, .3, 6, 1.8), (7.7, 12, 1.8, 2), (10.2, 15.7, 3.6, 1))): continue
        if near(x+.12, y+.12, .3): continue
        k = random.random(); r = random.random() < .5
        if k < .7: w, d = (.24, .12) if r else (.12, .24); box(x, y, 0, w, d, .09, M(random.choice(['chip', 'brass', 'chipt'])), .01)
        elif k < .9: box(x, y, 0, .5, .5, .12, M('chip'), .02); cyl(x+.1, y+.1, .12, .035, .004, M('chipt'), 0, 12)
        else: cyl(x, y, 0, .17, .42, M('alu'), .04)

def cpu():
    coll('cpu'); X, Y, S = 3.7, 2.2, 6.6; cx, cy = X+S/2, Y+S/2
    box(cx-1.5, cy-1.5, .4, 3, 3, .3, M('copper'), .05)
    for i in range(4):  # мідні трубки: від основи вгору й крізь ребра
        y = cy-1.65+i*1.1; tube([(cx-1.2, y, .6), (cx+1.4, y, .6), (cx+3.2, y, .85), (cx+3.72, y, 1.5), (cx+3.2, y, 2.2), (cx+2.2, y, 2.35), (cx-2.6, y, 2.35)], .17, M('copper'))
    for i in range(34): box(X+.35+i*.176, Y+.25, 1.35, .05, S-.5, 1.75, M('fin'), 0)
    for i in range(4): cyl(X+.3, cy-1.65+i*1.1, 2.35, .2, .16, M('copper'), .05, axis='x')
    z = 3.12; c = .75; plate(rrect(X, Y, S, S, .55), z, .22, M('white'), [(cx, cy, 3.02)], .06); plate(rrect(X, Y, S, S, .55), z+1.03, .22, M('white'), [(cx, cy, 3.02)], .06)
    bpy.ops.mesh.primitive_cylinder_add(vertices=128, radius=3.14, depth=1.0, end_fill_type='NOTHING', location=(cx, -cy, z+.62)); o = add(bpy.context.object, M('white')); finish(o, 0); s = o.modifiers.new('s', 'SOLIDIFY'); s.thickness = .12
    for dx in (.5, S-.5):
        for dy in (.5, S-.5): cyl(X+dx, Y+dy, z+.1, .32, 1.05, M('white'), .02); cyl(X+dx, Y+dy, z+1.24, .27, .05, M('soft'), .02); cyl(X+dx, Y+dy, z+1.27, .13, .05, M('steel'), .02)
    bpy.ops.mesh.primitive_torus_add(major_radius=3.12, minor_radius=.085, major_segments=128, minor_segments=16, location=(cx, -cy, z+1.23)); finish(add(bpy.context.object, M('ring')), 0)
    for a in (45, 135, 225, 315): r = 2; o = box(cx-.09+math.cos(R(a))*2.0, cy-1.1+math.sin(R(a))*2.0, z+.05, .18, 2.2, .14, M('white'), .03, a-90)
    f = fan(cx, cy, z+.72, 2.9, 9, 'blade', .82, name='fan_cpu'); return [f]

def stand(S, at, facing, name, D=1.25, blade='blade'):
    # Вентилятор у рамці, що стоїть: робимо лежачим біля початку координат і повертаємо. facing: 'x' — праворуч-униз, 'y' — ліворуч-униз.
    from mathutils import Matrix
    old = set(COL.objects); c = S/2; r = c-.28; t = .2
    for z in (0, D-t): plate(rrect(-c, -c, S, S, .5), z, t, M('white'), [(0, 0, r)], .05)
    bpy.ops.mesh.primitive_cylinder_add(vertices=128, radius=r+.1, depth=D-.05, end_fill_type='NOTHING', location=(0, 0, D/2)); o = add(bpy.context.object, M('white')); finish(o, 0); m = o.modifiers.new('s', 'SOLIDIFY'); m.thickness = .1
    e = c-.45
    for x in (-e, e):
        for y in (-e, e): cyl(x, y, .05, .29, D-.1, M('white'), .02); cyl(x, y, D-.01, .24, .05, M('soft'), .02); cyl(x, y, D+.03, .12, .05, M('steel'), .02)
    bpy.ops.mesh.primitive_torus_add(major_radius=r+.08, minor_radius=.08, major_segments=128, minor_segments=16, location=(0, 0, D)); finish(add(bpy.context.object, M('ring')), 0)
    for a in (45, 135, 225, 315): box(-.08+math.cos(R(a))*r*.68, -r*.35+math.sin(R(a))*r*.68, .02, .16, r*.7, .12, M('white'), .03, a-90)
    f = fan(0, 0, D*.52, r-.12, 9, blade, D*.66, name=name); f.rotation_mode = 'ZYX'
    T = Matrix.Translation((at[0], -at[1], at[2])) @ Matrix.Rotation(R(90), 4, 'Y' if facing == 'x' else 'X')
    for o in set(COL.objects)-old:
        if not o.parent: o.matrix_basis = T @ o.matrix_basis
    return f

def tower():
    # Баштовий кулер: ребра лежать стосом, трубки йдуть крізь них угору, вентилятор жене повітря вздовж плати.
    coll('cpu'); S = 5.5; cy = 5.5; X, W = 4.95, 3.0; Y = cy-S/2; z0 = 1.15
    box(5.5, cy-1.5, .4, 3, 3, .32, M('copper'), .05); box(5.75, cy-1.75, .7, 2.5, 3.5, .3, M('nickel'), .06)
    for i in range(4):
        x = X+.5+i*.67
        for s in (-1, 1): y = cy+s*(1.75 if i % 2 else 2.15); tube([(x, cy+s*.4, .62), (x, cy+s*1.3, .62), (x, y, 1.15), (x, y, 2.2), (x, y, z0+S+.12)], .16, M('copper')); cyl(x, y, z0+S+.05, .16, .2, M('copper'), .07)
    for i in range(25): plate([(X, Y+.12), (X+.35, Y), (X+W, Y), (X+W, Y+S), (X+.35, Y+S), (X, Y+S-.12)], z0+i*.212, .055, M('fin'), (), 0)
    plate(rrect(X-.03, Y-.03, W+.06, S+.06, .16), z0+S-.14, .14, M('white'), (), .04); label('OPTI', X+W/2, cy, z0+S+.012, .95, M('chipt'), -90)
    return [stand(S, (X+W+.05, cy, z0+S/2), 'x', 'fan_cpu')]

AIO = dict(cx=7, cy=5.5, x=4.7, y=-2.75, l=12.2, h=6.1, z=.1)
AIO_TUBES = (-.45, 1.15), (.45, 1.75)  # збоку від середини помпи, висота штуцера
def aio():
    # Водяне охолодження: помпа на процесорі, радіатор із двома вентиляторами за платою. Трубки — окремо.
    pump(); return radiator()
def pump():
    coll('cpu'); cx, cy = AIO['cx'], AIO['cy']
    box(cx-1.6, cy-1.6, .4, 3.2, 3.2, .3, M('copper'), .05); plate(rrect(cx-1.95, cy-1.95, 3.9, 3.9, .6), .68, .3, M('steel'), (), .06)
    cyl(cx, cy, .95, 1.8, 1.15, M('white'), .12, 128); cyl(cx, cy, 2.08, 1.52, .06, M('soft'), .02, 128)
    bpy.ops.mesh.primitive_torus_add(major_radius=1.62, minor_radius=.09, major_segments=128, minor_segments=16, location=(cx, -cy, 2.12)); finish(add(bpy.context.object, M('ring')), 0)
    label('OPTI', cx, cy, 2.15, .8, M('sticker'), -90)
    for dy, z in AIO_TUBES: cyl(cx+1.85, cy+dy, z, .27, .5, M('steel'), .05, axis='x')
def radiator():
    coll('rad'); RX, RY, L, H, z0 = (AIO[k] for k in 'xylhz')
    box(RX, RY, z0, L, .95, .3, M('soft'), .05); box(RX, RY, z0+H-.3, L, .95, .3, M('soft'), .05); box(RX-.55, RY, z0, .6, .95, H, M('soft'), .1); box(RX+L-.05, RY, z0, .9, .95, H, M('soft'), .1)
    for i in range(58): box(RX+.1+i*.207, RY+.08, z0+.3, .05, .8, H-.6, M('fin'), 0)
    for k in range(2): cyl(RX+L+.4, RY+1.05, AIO_TUBES[k][1]+.3+k*.35, .3, .35, M('steel'), .05, axis='y')
    return [stand(6.0, (RX+3.05+i*6.1, RY+.95, z0+H/2), 'y', f'fan_rad{i}', 1.15) for i in range(2)]
def aio_tubes(up=0):
    # Трубки, коли помпу піднято на up: кінець біля помпи йде за нею, кінець біля радіатора стоїть, між ними згин.
    coll('tubes'); cx, cy = AIO['cx'], AIO['cy']; ex, RY = AIO['x']+AIO['l']+.4, AIO['y']
    for k, (dy, z) in enumerate(AIO_TUBES):
        pts = [(cx+1.8, cy+dy, z, 1), (cx+2.7, cy+dy-.1, z, 1), (cx+3.9, cy-2.2+dy*.6, z+.5, .86), (cx+4.7, .35+dy*.7, z+.75, .5), (cx+7.2, -.45+dy*.6, z+.6, .16), (ex-.6, -.5+dy*.45, z+.35+k*.3, .02), (ex, -1.1, z+.3+k*.35, 0), (ex, RY+.8, z+.3+k*.35, 0)]
        tube([(x, y, q+up*w) for x, y, q, w in pts], .23, M('black'))

def ram(i, name=None):
    c = coll(name or f'ram{i}'); x = 12.35+i*1.0+.05; y, L, z = 1.35, 7.5, .42
    box(x+.16, y+.1, z, .1, L-.2, 1.5, M('pcbk'), .01); [box(x+.14, y+.35+k*.21, z+.02, .14, .13, .28, M('gold'), 0) for k in range(33) if k != 17]
    # Радіатор зі скошеним профілем
    prof = [(0, 0), (L, 0), (L, 1.75), (L-.7, 2.15), (L*.62, 2.15), (L*.56, 1.95), (L*.44, 1.95), (L*.38, 2.15), (.7, 2.15), (0, 1.75)]
    for dx, k in ((0, 'teal'), (.24, 'teal')):
        me = bpy.data.meshes.new('hs'); bm = bmesh.new(); a = [bm.verts.new((x+dx, -(y+u), z+.42+v)) for u, v in prof]; b = [bm.verts.new((x+dx+.18, -(y+u), z+.42+v)) for u, v in prof]; bm.faces.new(a); bm.faces.new(b[::-1]); [bm.faces.new((a[q], b[q], b[(q+1) % len(prof)], a[(q+1) % len(prof)])) for q in range(len(prof))]
        bmesh.ops.recalc_face_normals(bm, faces=bm.faces); bm.to_mesh(me); bm.free(); o = bpy.data.objects.new('hs', me); COL.objects.link(o); me.materials.append(M(k)); finish(o, .035)
    fx = x+.42
    for u in (.8, 1.15, 1.5, 5.75, 6.1, 6.45): o = box(fx-.005, y+u, z+.75, .03, .13, 1.05, M('teal2'), .01)
    box(fx-.01, y+2.35, z+.8, .03, 2.8, .72, M('tag'), .02); label('RAM', fx+.025, y+3.75, z+1.16, .42, M('sticker'), lie='x')
    box(x+.04, y+.75, z+2.42, .34, L-1.5, .34, M('ram_on'), .08)
    return []

def gpu(name='gpu'):
    coll(name); X, Y, W, D, Z = .7, 10.5, 14.8, 5.6, .95; cs = [(X+2.75+i*4.55, Y+D/2) for i in range(3)]; r = 2.08
    box(X+.1, Y+.1, Z, W-.2, D-.2, .14, M('pcbk'), .03); box(X+.05, Y+.1, Z-.16, W-.1, D-.2, .14, M('soft'), .05)
    for i in range(70): box(X+.35+i*.203, Y+.22, Z+.2, .05, D-.44, 1.0, M('fin'), 0)
    for i in range(3): tube([(X+.6, Y+D-.32-i*.0, Z+.45+i*.3), (X+W-.8, Y+D-.32, Z+.45+i*.3)], .11, M('copper'))
    out = [(X, Y+.5), (X+.5, Y), (X+W-1.4, Y), (X+W, Y+1.1), (X+W, Y+D-1.1), (X+W-1.4, Y+D), (X+9.6, Y+D), (X+9.2, Y+D-.25), (X+5.6, Y+D-.25), (X+5.2, Y+D), (X+.5, Y+D), (X, Y+D-.5)]
    H = [(x, y, r+.1) for x, y in cs]
    plate(out, Z+1.02, .72, M('coral'), H, .09)
    for x, y in cs:  # темне кільце й бортик отвору
        bpy.ops.mesh.primitive_cylinder_add(vertices=128, radius=r+.09, depth=.8, end_fill_type='NOTHING', location=(x, -y, Z+1.36)); o = add(bpy.context.object, M('soft')); finish(o, 0); s = o.modifiers.new('s', 'SOLIDIFY'); s.thickness = .09; s.offset = -1
        for a in range(0, 360, 120): box(x-.08+math.cos(R(a+20))*1.2, y-.95+math.sin(R(a+20))*1.2, Z+1.0, .16, 1.9, .1, M('soft'), .02, a+20-90)
    # Панелі, жолобки, гвинти
    for a, b in ((cs[0], cs[1]), (cs[1], cs[2])):
        mx = (a[0]+b[0])/2
        for s in (-1, 1): my = Y+D/2+s*2.0; plate([(mx-.75, my+s*.55), (mx+.75, my+s*.55), (mx+.12, my-s*.75), (mx-.12, my-s*.75)][::s], Z+1.7, .1, M('soft'), (), .02)
    for i in range(5): box(X+W-1.05+i*.0, Y+1.55+i*.52, Z+1.72, .62, .16, .05, M('soft'), .02, 18)
    for i in range(4): box(X+.22, Y+1.5+i*.62, Z+1.72, .34, .3, .05, M('soft'), .02)
    for x, y in ((X+.55, Y+.55), (X+.55, Y+D-.55), (X+5.02, Y+.35), (X+9.58, Y+.35), (X+W-1.3, Y+.45), (X+W-1.3, Y+D-.45)): screw(x, y, Z+1.72, .13)
    box(X+5.7, Y+D-.27, Z+1.12, 3.4, .1, .42, M('bar'), .03)
    # Планка з виходами, контакти, живлення
    box(X-.22, Y-.25, Z-.35, .12, D+.5, 2.35, M('steel'), .03); [box(X-.27, Y+.6+i*1.15, Z+.3, .1, .85, .38, M('dark'), .02) for i in range(4)]
    box(X+2, Y+1.05, Z-.55, 7.6, .14, .5, M('pcbk'), 0); [box(X+2.1+i*.2, Y+1.17, Z-.53, .12, .05, .34, M('gold'), 0) for i in range(37) if i != 7]
    box(X+W-3.4, Y+.02, Z+.3, 1.7, .5, .62, M('black'), .04)
    return [fan(x, y, Z+1.42, r-.04, 9, 'blade2', .5, ring=True, hub=.33, name=f'fan_{name}{i}', cap='coral2') for i, (x, y) in enumerate(cs)]

def nvme(i, name=None):
    coll(name or f'nvme{i}'); x, y, z = 16.1+i*2.0, 10.45, .3
    box(x, y, z, 1.45, 5.1, .08, M('pcbk'), .01); [box(x+.1+k*.1, y+.02, z+.07, .06, .3, .02, M('gold'), 0) for k in range(13) if k != 9]
    box(x+.25, y+.55, z+.08, .95, .95, .13, M('nickel'), .03); box(x+.2, y+1.65, z+.08, 1.05, .62, .13, M('chip'), .03)
    for k in range(2): box(x+.16, y+2.42+k*1.22, z+.08, 1.13, 1.08, .16, M('chip'), .03)
    box(x+.09, y+2.3, z+.235, 1.27, 2.45, .015, M('yellow'), .003); box(x+.09, y+2.3, z+.25, 1.27, .5, .006, M('tag'), 0); label('NVMe', x+.725, y+3.775, z+.256, .56, M('tag'), -90)
    box(x+.12, y+4.72, z+.08, .16, .1, .07, M('led'), .01)
    for a, b in ((.1, 1.55), (1.28, 1.7), (.08, 2.05), (1.3, .7)): box(x+a, y+b, z+.08, .08, .14, .06, M('brass'), .01)
    cyl(x+.725, y+4.95, z+.08, .26, .07, M('steel'), .03); return []

def ssd(name='ssd'):
    coll(name); x, y = 22.2, 2; box(x, y, 0, 4.6, 6.6, .55, M('soft'), .16); box(x+.45, y+.5, .55, 3.7, 4.4, .02, M('sticker'), .005); box(x+.45, y+.5, .57, 3.7, 1.0, .008, M('yellow'), 0); label('SATA SSD', x+2.3, y+3.2, .585, .62, M('tag'), -90); box(x+.8, y+6.45, .12, 3, .25, .28, M('black'), .03); [screw(x+a, y+b, .52, .13) for a in (.3, 4.3) for b in (.3, 6.3)]; return []

PORT = 5.9, 7.15  # середина роз'ємів SATA на платі
CABLES = dict(cab_ssd=(5.2, 0), cab_hdd=(6.0, 0), cab2_ssd=(5.2+7.8, 1), cab2_hdd=(6.0+7.8, 1), cab3_hdd=(6.0+9.6, 1))
def cable(name):
    # Плаский кабель SATA зі штекерами: від роз'єму на платі до диска. Другий диск лежить далі, його кабель іде вздовж плати.
    y, i = CABLES[name]; py = PORT[i]; coll(name)
    path = [(20.5, py), (21.0, py), (21.45, py+(.9 if i else (y-py)*.5)), *([(21.5, (py+y)/2)] if i else []), (21.65, y-(.6 if i else (y-py)*.1)), (22.15, y), (22.4, y)]
    zs = [.3, .24, *[.08]*(len(path)-4), .2, .3]
    for k in range(-1, 2):
        pts = []
        for n, (x, q) in enumerate(path):
            a, b = path[max(n-1, 0)], path[min(n+1, len(path)-1)]; dx, dy = b[0]-a[0], b[1]-a[1]; l = math.hypot(dx, dy); pts.append((x-dy/l*k*.1, q+dx/l*k*.1, zs[n]))
        tube(pts, .07, M('coral2'))
    box(20.12, py-.28, .1, .42, .56, .36, M('black'), .05); box(21.95, y-.28, .12, .32, .56, .36, M('black'), .05); return []
def riser():
    # Шлейф другої відеокарти: від слота PCIE_2 до карти, що лежить поруч із платою
    coll('riser'); box(2.7, 14.62, .5, 8.4, .66, .45, M('black'), .05)
    for k in range(40): tube([(2.95+k*.205, 15.1, .72), (2.95+k*.205, 16.2, .8), (2.95+k*.205, 17.3, .3), (2.95+k*.205, 18.6, .1)], .085, M('soft' if k % 8 else 'coral2'), 8)
def battery(name='battery'):
    coll(name); x, y = 22.2, 2; box(x, y, 0, 5.4, 9.2, .75, M('soft'), .2)
    for i in range(3): box(x+.35, y+.4+i*2.85, .7, 4.7, 2.65, .1, M('pcbk'), .08)
    box(x+.7, y+3.4, .8, 4.0, 2.3, .015, M('sticker'), .004); label('Li-ion', x+2.7, y+4.55, .82, .95, M('tag')); box(x+.35, y+9.0, .25, 4.7, .28, .3, M('bar'), .04)
    tube([(20.2, 8.4, .3), (20.9, 8.4, .3), (21.7, 6.2, .1), (22.4, 6.0, .4)], .12, M('coral2')); return []
def hdd(name='hdd'):
    # Диск зі знятою кришкою: пластина крутиться, голівка ходить
    coll(name); x, y, W, D = 22.2, 1.4, 6.2, 8.8; cx, cy = x+W/2, y+3.2
    box(x, y, 0, W, D, .7, M('alu'), .12); plate(rrect(x, y, W, D, .4), .7, .5, M('alu'), [(cx, cy, 2.86)], .06)
    box(x+.35, y+6.2, 1.18, W-.7, 2.2, .06, M('soft'), .04); label('HDD', x+W/2, y+7.3, 1.25, 1.0, M('chipt'))
    p = cyl(cx, cy, .86, 2.75, .07, M('nickel'), .02, 128); p.name = 'platter'; cyl(cx, cy, .92, .75, .12, M('steel'), .04); [cyl(cx+.5*math.cos(a), cy+.5*math.sin(a), 1.03, .09, .03, M('dark'), 0, 16) for a in [k*math.tau/6 for k in range(6)]]
    a = box(cx+1.9, cy-.1, 1.0, .28, 3.0, .08, M('steel'), .03, 28); a.name = 'arm'; cyl(cx+2.35, cy+2.35, .9, .42, .26, M('steel'), .05); return []

# ——— Ноутбук: корпус зі знятою клавіатурою. Завіса — край y = 0, екран дивиться на глядача. ———
def lap(tex):
    coll('lap'); W, D = 22, 15; plate(rrect(0, 0, W, D, .9), -.3, .3, M('alu'), (), .06)
    o = plate(rrect(0, 0, W, D, .9), -.02, .72, M('alu')); c = o.data; s = c.splines.new('POLY'); q = rrect(.4, .4, W-.8, D-.8, .6); s.points.add(len(q)-1); s.use_cyclic_u = True
    for a, (x, y) in zip(s.points, q): a.co = (x, -y, 0, 1)
    plate(rrect(.8, .8, 20.4, 9, .25), .02, .14, pcb(tex, 'lap', 20.4, 9, (.8, .8)), (), .02)
    for y, w in ((6.2, 1.1), (7.7, 1.1), (10.6, .9)): box(-.03, y, .12, .2, w, .34, M('dark'), .02); box(W-.17, y, .12, .2, w, .34, M('dark'), .02)
    # кристали процесора й відеокарти
    for x, k in ((7.6, 'tag'), (11.8, 'teal2')): box(x, 2.6, .16, 2.6, 2.0, .1, M(k), .02); box(x+.55, 3.0, .26, 1.5, 1.15, .07, M('nickel'), .02)
    for x in (10.45, 11.1, 14.6, 15.2): box(x, 2.6, .16, .5, .85, .12, M('chip'), .02); box(x, 3.7, .16, .5, .85, .12, M('chip'), .02)
    box(4.55, 9.15, .16, 6.9, .4, .34, M('slot'), .04); box(14.5, 7.3, .16, .4, 1.6, .34, M('slot'), .04); cyl(19.95, 8.1, .16, .17, .2, M('brass'), .03); box(12, 9.2, .16, .95, .4, .3, M('slotw'), .04)
    random.seed(5)
    for _ in range(150):
        x, y = random.uniform(1, 20.6), random.uniform(5, 9.5)
        if near(x+.1, y+.1, .27, 'lap') or 4.3 < x < 11.7 and y > 6.5 or 14.2 < x < 20.2 and 7 < y < 9.1 or 11.8 < x < 13.1 and y > 9: continue
        k = random.random(); r = random.random() < .5
        if k < .75: w, d = (.22, .11) if r else (.11, .22); box(x, y, .16, w, d, .08, M(random.choice(['chip', 'brass', 'chipt'])), .01)
        else: box(x, y, .16, .42, .42, .1, M('chip'), .02)
def lid(tex, night):
    coll('lid'); W, H, a = 22, 11.2, -14; plate(rrect(0, 0, W, H, .8), 0, .3, M('alu'), (), .06); plate(rrect(.12, .12, W-.24, H-.24, .7), .28, .06, M('black'), (), .02)
    bpy.ops.mesh.primitive_plane_add(size=1, location=(W/2, -H/2+.1, .36)); o = bpy.context.object; o.scale = (W-1.1, H-1.35, 1); m = bpy.data.materials.new('scr'); m.use_nodes = True; n = m.node_tree.nodes; p = n['Principled BSDF']; i = n.new('ShaderNodeTexImage'); i.image = bpy.data.images.load(os.path.join(tex, f'screen-{"night" if night else "day"}.png'))
    m.node_tree.links.new(i.outputs['Color'], p.inputs['Emission Color']); p.inputs['Emission Strength'].default_value = .85; p.inputs['Base Color'].default_value = (.01, .01, .01, 1); p.inputs['Roughness'].default_value = .25; add(o, m); cyl(W/2, .3, .34, .08, .02, M('dark'), 0, 24)
    # лежачу кришку ставимо на завісу: низ — біля корпусу, верх — угорі, з нахилом назад
    from mathutils import Matrix; bpy.context.view_layer.update(); T = Matrix.Translation((0, .12, .55)) @ Matrix.Rotation(R(90+a), 4, 'X') @ Matrix.Translation((0, H, 0))
    for o in COL.objects: o.matrix_world = T @ o.matrix_world
    for x in (3, W-5.4): cyl(x+1.2, -.02, .5, .3, 2.4, M('soft'), .05, axis='x')
def blower(x, y, z, r, name):
    n = 26; bm = bmesh.new()
    for k in range(n):
        g = []
        for i in range(9): t = i/8; q = r*(.5+.47*t); a = k*math.tau/n+.42*t*t; g.append([bm.verts.new((q*math.cos(a), q*math.sin(a), h)) for h in (0, .5)])
        for i in range(8): bm.faces.new((g[i][0], g[i+1][0], g[i+1][1], g[i][1]))
    me = bpy.data.meshes.new(name); bm.to_mesh(me); bm.free(); o = bpy.data.objects.new(name, me); COL.objects.link(o); me.materials.append(M('blade')); o.location = (x, -y, z); s = o.modifiers.new('s', 'SOLIDIFY'); s.thickness = .06; s.offset = 0
    for q in (cyl(x, y, z-.02, r*.52, .5, M('blade2'), .08), cyl(x, y, z+.47, r*.34, .03, M('coral2'), .01)): q.parent = o; q.matrix_parent_inverse = __import__('mathutils').Matrix.Translation(-Vector(o.location))
    return o
def lcool():
    # Охолодження одним вузлом: дві турбіни, трубки, пластини над процесором і відеокартою
    coll('lcool'); fans = []; z = .4
    for i, X in enumerate((1.1, 16.7)):
        cx, cy = X+2.1, 3.2; plate(rrect(X, 1.1, 4.2, 4.2, .5), z, .1, M('soft'), (), .03); plate(rrect(X, 1.1, 4.2, 4.2, .5), z+.6, .1, M('soft'), [(cx, cy, 1.72)], .03)
        o = plate(rrect(X, 1.1, 4.2, 4.2, .5), z+.05, .6, M('soft'), [(cx, cy, 1.95)], .02); fans.append(blower(cx, cy, z+.1, 1.68, f'fan_lap{i}'))
        for k in range(26): box(X+.12+k*.154, .62, z+.02, .05, .5, .66, M('copper'), 0)
        [screw(X+a, 1.1+b, z+.68, .11) for a in (.35, 3.85) for b in (.35, 3.85)]
    for k, y in enumerate((1.75, 2.15)): tube([(1.6, .85+k*.12, z+.62), (5.2, .95+k*.25, z+.66), (6.6, y+.6, z+.5), (9, y+1.1, z+.42), (13, y+1.1, z+.42), (15.4, y+.6, z+.5), (16.8, .95+k*.25, z+.66), (20.4, .85+k*.12, z+.62)], .17, M('copper'))
    for x in (7.4, 11.6):
        plate(rrect(x, 2.3, 3, 2.6, .25), z-.06, .16, M('alu'), (), .03); box(x+.45, 2.7, z+.08, 2.1, .35, .2, M('white'), .05); box(x+.1, 4.55, z+.1, 2.8, .26, .13, M('ring'), .04); [screw(x+a, 2.3+b, z+.08, .12) for a in (.28, 2.72) for b in (.28, 2.0)]
    return fans
def lram():
    coll('lram'); x, y, z = 4.6, 6.85, .42; box(x, y, z, 6.8, 2.5, .09, M('pcbk'), .02); [box(x+.1+k*.165, y+2.32, z+.075, .1, .2, .03, M('gold'), 0) for k in range(40) if k != 17]
    [box(x+.3+k*1.62, y+.5, z+.09, 1.32, 1.05, .13, M('chip'), .03) for k in range(4)]; box(x+.25, y+.42, z+.225, 6.3, 1.2, .02, M('teal'), .005); label('RAM', x+3.4, y+1.02, z+.25, .62, M('sticker')); box(x+.2, y+1.85, z+.09, 6.4, .24, .12, M('ram_on'), .04)
    return []
def lnvme():
    coll('lnvme'); x, y, z = 14.8, 7.4, .42; box(x, y, z, 5.1, 1.45, .08, M('pcbk'), .01); box(x+.5, y+.25, z+.08, .95, .95, .13, M('nickel'), .03); box(x+1.6, y+.2, z+.08, .62, 1.05, .13, M('chip'), .03); [box(x+2.38+k*1.2, y+.16, z+.08, 1.08, 1.13, .16, M('chip'), .03) for k in range(2)]
    box(x+2.3, y+.09, z+.235, 2.4, 1.27, .015, M('yellow'), .003); box(x+2.3, y+.09, z+.25, .5, 1.27, .006, M('tag'), 0); label('SSD', x+3.75, y+.725, z+.256, .62, M('tag')); box(x+4.78, y+.12, z+.08, .1, .16, .07, M('led'), .01); cyl(x+4.95, y+.725, z+.08, .24, .07, M('steel'), .03); [box(x+.02, y+.1+k*.1, z+.07, .3, .06, .02, M('gold'), 0) for k in range(13) if k != 4]; return []
def lbat():
    coll('lbat'); x, y, z, W, D = 1.2, 10.1, .06, 19.6, 4.1; box(x, y, z, W, D, .5, M('soft'), .14)
    for i in range(4): box(x+.3+i*4.78, y+.3, z+.46, 4.66, D-1.05, .12, M('pcbk'), .1)
    box(x+5.4, y+.65, z+.58, 8.8, 2.0, .015, M('sticker'), .004); label('Li-ion', x+7.9, y+1.65, z+.6, 1.25, M('tag')); [box(x+10.6+k*.34, y+1.0, z+.596, .12+.08*(k % 3 == 0), 1.3, .004, M('tag'), 0) for k in range(9)]
    box(x+.6, y+D-.52, z+.47, W-1.2, .26, .1, M('bar'), .04); box(12, 9.62, .3, .95, .6, .22, M('black'), .04); return []
def chips():
    for n, k, s in (('ccpu', 'tag', (1.9, 1.3)), ('cgpu', 'teal2', (1.7, 1.7))):
        coll(n); box(0, 0, 0, 4, 4, .3, M(k), .06); a, b = s; box(2-a/2, 2-b/2, .3, a, b, .2, M('nickel'), .04)
        for i in range(7): [box(.3+i*.51, q, .3, .22, .12, .07, M('brass'), .01) for q in (.25, 3.6)]; [box(q, .3+i*.51, .3, .12, .22, .07, M('brass'), .01) for q in (.25, 3.6)]
