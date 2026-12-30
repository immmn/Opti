# Кімната для «Ігор і сцен»: blender -b --factory-startup -P room.py -- <тека картинок монітора> <вихід> <сцени через кому|mask> <ширина> <якість>
# ПК — справжня модель програми (ui-variants/3d/real.py) на монтажній панелі на стіні. 1 одиниця ≈ 1,5 см.
# Панель і все на ній збудовано лежачи, у координатах плати (x праворуч, y униз, z до глядача), а тоді повішено: place().
import sys, os, math, json, random, numpy as np; D3 = os.path.join(os.path.dirname(os.path.abspath(__file__)), '../../ui-variants/3d'); sys.path.insert(0, D3)
import setup as S, parts as P, real as Q, bpy, bmesh
from parts import box, cyl, tube, plate, rrect, M, R, add, coll, label, screw, finish
from real import Heap, arc, eyemark
from mathutils import Vector, Matrix
art, out, want, wide, samples = sys.argv[-5:]; os.makedirs(out, exist_ok=True); W = int(wide); s = S.reset(); s.render.use_persistent_data = True; C = bpy.data.collections; random.seed(5)
NEW = dict(wall=('e2eaf2', 0, .85, 0, 0, 0, .12), wall2=('d8e2ec', 0, .85, 0, 0, 0, .12), wframe=('f4f7fa', 0, .42, .15), panel=('e4e9ef', .15, .42, .1, 0, 0, .05), rubber=('15181d', 0, .75), body=('272c35', .1, .46, .12, 0, 0, .05), baffle=('343b46', .1, .4, .2),
 paper=('fbfdff', 0, .7), blueb=('2b7fd8', 0, .42, .2), redpin=('e8483a', 0, .28, .7), felt=('2b3547', 0, .95, 0, 0, 0, .9), stitch=('5e7393', 0, .9), key=('eceff3', 0, .52, 0, 0, 0, .06), keyd=('44546b', 0, .55, 0, 0, 0, .06), keya=('2f86dd', 0, .5), case=('cdd4dd', .85, .34), legend=('51607a', 0, .6), legendw=('eef2f7', 0, .6),
 pad=('eef1f5', 0, .42, .15, 0, 0, .05), padg=('2a2f38', 0, .7, 0, 0, 0, .3), stick=('14171c', 0, .62), mug=('27527f', 0, .22, .7, 0, 0, .04), coffee=('2a150b', 0, .08, 1), pot=('dfe3e6', 0, .55, .1, 0, 0, .1), soil=('2d2018', 0, 1, 0, 0, 0, 1), leaf=('3f7d52', 0, .42, .25), leaf2=('5a9a5f', 0, .45, .2), stem=('5f8a4f', 0, .6), brassy=('c79a56', 1, .28), enamel=('f1f3f5', 0, .3, .5),
 sleeve=('1b1f26', 0, .7, 0, 0, 0, .6), sleeveb=('2f8fe6', 0, .6, 0, 0, 0, .6), sleevew=('e4e9ef', 0, .65, 0, 0, 0, .6), wire=('16191e', 0, .5), comb=('d9e6f2', 0, .2, .4), cone_=('566173', .1, .62, 0, 0, 0, .1), domeb=('5a6675', .8, .25), skin=('1a1c20', 0, .6, .1, 0, 0, .3), ear=('f6f7f8', 0, .24, .5), earg=('c9ced4', 0, .5), blind=('ece9e2', 0, .9, 0, 0, 0, .5), clay=('b79a7c', 0, .8, 0, 0, 0, .3), tea=('7a3208', 0, .04, 1), gbtn=('121418', 0, .16, .8), foam=('23272e', 0, .95, 0, 0, 0, .6), padw=('eceef1', 0, .5, .05, 0, 0, .12)); assert not set(NEW) & set(P.MATS), set(NEW) & set(P.MATS); P.MATS.update(NEW)
def lathe(prof, at, m, seg=96, axis='z', bev=0):
    # Тіло обертання: профіль (радіус, висота); axis='y' — віссю до глядача
    bm = bmesh.new(); rings = [[bm.verts.new((r*math.cos(a*math.tau/seg), r*math.sin(a*math.tau/seg), z)) for a in range(seg)] if r > 1e-4 else [bm.verts.new((0, 0, z))] for r, z in prof]
    for a, b in zip(rings, rings[1:]):
        for i in range(seg):
            j = (i+1) % seg; q = [a[i % len(a)], a[j % len(a)], b[j % len(b)], b[i % len(b)]]; q = list(dict.fromkeys(q))
            if len(q) > 2: bm.faces.new(q)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces); me = bpy.data.meshes.new('l'); bm.to_mesh(me); bm.free(); o = bpy.data.objects.new('l', me); P.COL.objects.link(o); me.materials.append(m)
    x, y, z = at; o.location = (x, -y, z); o.rotation_euler = (R(90), 0, 0) if axis == 'y' else (0, 0, 0); finish(o, 0); e = o.modifiers.new('e', 'EDGE_SPLIT'); e.split_angle = R(38); return o
def curve(p, n=8):
    # Плавний профіль через точки
    r = []; q = [p[0], *p, p[-1]]
    for a, b, c, d in zip(q, q[1:], q[2:], q[3:]):
        for i in range(n): t = i/n; r.append(tuple(.5*(2*b[k]+(c[k]-a[k])*t+(2*a[k]-5*b[k]+4*c[k]-d[k])*t*t+(3*b[k]-a[k]-3*c[k]+d[k])*t**3) for k in range(len(b))))
    return r+[p[-1]]
def loft(rows, m, close=False):
    me = bpy.data.meshes.new('f'); n = len(rows[0]); v = [(x, -y, z) for r in rows for x, y, z in r]; f = [(i*n+j, i*n+(j+1) % n, (i+1)*n+(j+1) % n, (i+1)*n+j) for i in range(len(rows)-1) for j in range(n if close else n-1)]
    me.from_pydata(v, [], f); me.materials.append(m); o = bpy.data.objects.new('f', me); P.COL.objects.link(o); bm = bmesh.new(); bm.from_mesh(me); bmesh.ops.recalc_face_normals(bm, faces=bm.faces); bm.to_mesh(me); bm.free(); return finish(o, 0)
def blob(parts, m, voxel=.13, smooth=10):
    # Литий корпус: кулі й капсули, злиті в одне тіло
    b = []
    for (x, y, z), (rx, ry, rz), rot in parts:
        bpy.ops.mesh.primitive_uv_sphere_add(segments=48, ring_count=24, radius=1, location=(x, -y, z), rotation=tuple(R(a) for a in rot)); o = bpy.context.object; o.scale = (rx, ry, rz); b.append(o)
    bpy.ops.object.select_all(action='DESELECT'); [o.select_set(True) for o in b]; bpy.context.view_layer.objects.active = b[0]; bpy.ops.object.join(); o = bpy.context.object; bpy.ops.object.transform_apply(location=True, rotation=True, scale=True)
    r = o.modifiers.new('r', 'REMESH'); r.mode = 'VOXEL'; r.voxel_size = voxel; r.use_smooth_shade = True; k = o.modifiers.new('k', 'SMOOTH'); k.factor = .6; k.iterations = smooth; return add(o, m)
def ring2(p, n=10): q = curve([*p[-2:], *p, *p[:2]], n); return np.array(q[2*n:-(2*n)])   # замкнений плавний контур
class Shell:
    # Литий корпус за контуром згори: верх, низ і лінія стику — функції (x, y); край заокруглено на ширину r
    def __init__(k, line, top, bot, seam, r, p=2.0): k.line, k.top, k.bot, k.seam, k.r, k.p = np.array(line), top, bot, seam, r, p
    def near(k, q):
        a = k.line; b = np.roll(a, -1, 0)-a; best = np.full(len(q), 1e9); pt = np.zeros_like(q)
        for o, v in zip(a, b):
            t = np.clip(((q-o)@v)/max(v@v, 1e-9), 0, 1); c = o+t[:, None]*v; d = np.hypot(*(q-c).T); m = d < best; best[m] = d[m]; pt[m] = c[m]
        return best, pt
    def inside(k, q):
        r_ = np.zeros(len(q), bool); a = k.line; b = np.roll(a, -1, 0)
        for (x0, y0), (x1, y1) in zip(a, b):
            if y0 != y1: r_ ^= ((y0 > q[:, 1]) != (y1 > q[:, 1])) & (q[:, 0] < (x1-x0)*(q[:, 1]-y0)/(y1-y0)+x0)
        return r_
    def prof(k, d): return (1-(1-np.clip(d/k.r, 0, 1))**k.p)**(1/k.p)
    def z(k, x, y): d, _ = k.near(np.array([[x, y]], float)); e = k.seam(x, y); return float(e+(k.top(x, y)-e)*k.prof(d)[0])
    def make(k, m, step=.075, voxel=.07, smooth=5, holes=()):
        lo, hi = k.line.min(0)-step, k.line.max(0)+step; xs, ys = np.arange(lo[0], hi[0]+step, step), np.arange(lo[1], hi[1]+step, step); X, Y = np.meshgrid(xs, ys); q = np.stack([X.ravel(), Y.ravel()], 1); d, pt = k.near(q); i = k.inside(q); q[~i] = pt[~i]; d[~i] = 0; f = k.prof(d)
        e = np.array([k.seam(*a) for a in q]); t = e+(np.array([k.top(*a) for a in q])-e)*f; b = e-(e-np.array([k.bot(*a) for a in q]))*f; n = len(xs); N = len(q); fs = []
        for r_ in range(len(ys)-1):
            for c in range(n-1):
                v = (r_*n+c, r_*n+c+1, (r_+1)*n+c+1, (r_+1)*n+c)
                if any(i[a] for a in v): fs.append(v[::-1]); fs.append(tuple(a+N for a in v))
        me = bpy.data.meshes.new('s'); me.from_pydata([(a[0], -a[1], z) for a, z in zip(q, t)]+[(a[0], -a[1], z) for a, z in zip(q, b)], [], fs); bm = bmesh.new(); bm.from_mesh(me); bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=1e-4); bmesh.ops.delete(bm, geom=[v for v in bm.verts if not v.link_faces], context='VERTS'); bmesh.ops.recalc_face_normals(bm, faces=bm.faces); bm.to_mesh(me); bm.free()
        o = bpy.data.objects.new('s', me); P.COL.objects.link(o); me.materials.append(m); a = o.modifiers.new('r', 'REMESH'); a.mode = 'VOXEL'; a.voxel_size = voxel; a.use_smooth_shade = True; a = o.modifiers.new('k', 'SMOOTH'); a.factor = .6; a.iterations = smooth
        for x, y, z, r_ in holes: h = cyl(x, y, z, r_, 3, m, 0, 72); h.hide_render = True; a = o.modifiers.new('h', 'BOOLEAN'); a.object = h; a.operation = 'DIFFERENCE'; a.solver = 'EXACT'
        if holes: a = o.modifiers.new('e', 'EDGE_SPLIT'); a.split_angle = R(50)
        return o
    def seamline(k, m, r_=.022, g=.997): c = k.line.mean(0); tube([(*(c+(a-c)*g), float(k.seam(*a))) for a in [*k.line, k.line[0]]], r_, m, 2)
def upright(before, x, y, z): Q.moved(before, Matrix.Translation((x, -y, z)) @ Matrix.Rotation(R(90), 4, 'X'))   # лежачу деталь — на стіну: лицем до глядача
def glaze():
    # Полив'яна кераміка: перехід кольору вниз і дрібні цятки
    m = bpy.data.materials.new('glaze'); m.use_nodes = True; n = m.node_tree.nodes; l = m.node_tree.links; p = n['Principled BSDF']; t = n.new('ShaderNodeTexCoord'); x = n.new('ShaderNodeSeparateXYZ'); l.new(t.outputs['Object'], x.inputs[0]); a = n.new('ShaderNodeMath'); a.operation = 'DIVIDE'; a.inputs[1].default_value = 5.8; l.new(x.outputs[2], a.inputs[0])
    r_ = n.new('ShaderNodeValToRGB'); e = r_.color_ramp.elements; e[0].position, e[0].color = .08, P.hexc('173f6e'); e[1].position, e[1].color = 1, P.hexc('b9d6ea'); e.new(.55).color = P.hexc('3f7fb6'); l.new(a.outputs[0], r_.inputs[0])
    z = n.new('ShaderNodeTexNoise'); z.inputs['Scale'].default_value = 9; z.inputs['Detail'].default_value = 1; l.new(t.outputs['Object'], z.inputs['Vector']); f = n.new('ShaderNodeValToRGB'); f.color_ramp.elements[0].position = .67; f.color_ramp.elements[1].position = .7; l.new(z.outputs[0], f.inputs[0]); q = n.new('ShaderNodeMix'); q.data_type = 'RGBA'; q.inputs[7].default_value = P.hexc('122c4c'); l.new(f.outputs[0], q.inputs[0]); l.new(r_.outputs[0], q.inputs[6]); l.new(q.outputs[2], p.inputs['Base Color'])
    p.inputs['Roughness'].default_value = .2; p.inputs['Coat Weight'].default_value = .7; return m
def emit(name, col='ffffff', e=1.0, img=None):
    m = bpy.data.materials.new(name); m.use_nodes = True; n = m.node_tree.nodes; p = n['Principled BSDF']; p.inputs['Base Color'].default_value = (0, 0, 0, 1); p.inputs['Roughness'].default_value = .22; p.inputs['Emission Color'].default_value = P.hexc(col); p.inputs['Emission Strength'].default_value = e
    if img: i = n.new('ShaderNodeTexImage'); i.name = 'art'; m.node_tree.links.new(i.outputs['Color'], p.inputs['Emission Color'])
    return m
def oak():
    m = bpy.data.materials.new('oak'); m.use_nodes = True; n = m.node_tree.nodes; l = m.node_tree.links; p = n['Principled BSDF']; t = n.new('ShaderNodeTexCoord')
    def noise(sc, scale, det, dist):
        a = n.new('ShaderNodeMapping'); a.inputs['Scale'].default_value = sc; z = n.new('ShaderNodeTexNoise'); z.inputs['Scale'].default_value = scale; z.inputs['Detail'].default_value = det; z.inputs['Distortion'].default_value = dist; l.new(t.outputs['Object'], a.inputs[0]); l.new(a.outputs[0], z.inputs['Vector']); return z.outputs[0]
    big, fine, pore = noise((.016, .2, .2), 2.2, 5, 1.3), noise((.05, 1.3, 1.3), 2.4, 9, .3), noise((.11, 5, 5), 2.2, 3, 0)
    def ramp(v, *st):
        r = n.new('ShaderNodeValToRGB'); e = r.color_ramp.elements; e[0].position, e[0].color = st[0][0], P.hexc(st[0][1]); e[1].position, e[1].color = st[-1][0], P.hexc(st[-1][1])
        for a, c in st[1:-1]: e.new(a).color = P.hexc(c)
        l.new(v, r.inputs[0]); return r.outputs[0]
    def mix(a, b, f):
        x = n.new('ShaderNodeMix'); x.data_type = 'RGBA'; x.blend_type = 'MULTIPLY'; x.inputs[0].default_value = f; l.new(a, x.inputs[6]); l.new(b, x.inputs[7]); return x.outputs[2]
    c = mix(mix(ramp(big, (.28, 'b08558'), (.5, 'c49a6c'), (.72, 'd3ad80')), ramp(fine, (.3, 'b59a80'), (.62, 'ffffff')), .5), ramp(pore, (.36, '8a6a50'), (.46, 'ffffff')), .28); l.new(c, p.inputs['Base Color'])
    b = n.new('ShaderNodeBump'); b.inputs['Strength'].default_value = .18; b.inputs['Distance'].default_value = .03; l.new(pore, b.inputs['Height']); l.new(b.outputs[0], p.inputs['Normal']); p.inputs['Roughness'].default_value = .46; p.inputs['Coat Weight'].default_value = .12; p.inputs['Coat Roughness'].default_value = .35; return m
T = -1.5; SOLO = os.environ.get('PC'); X0, X1, Y0, Y1, TOP = -48, 85 if SOLO else 41, -11, 27, 75 if SOLO else 39   # стільниця й стіни
# ——— стіни, вікно, стіл ———
coll('room'); wood = oak()
box(X0+.05, Y0+.05, T-1.7, X1-X0-.05, Y1-Y0-.05, 1.7, wood, .35, 0)
for x in (X0+1.5, X1-3.5): box(x, Y0+1, T-2.9, 2, Y1-Y0-2.4, 1.2, M('body'), .1)
box(X0+1.5, Y1-3.4, T-2.9, X1-X0-3.5, 1.6, 1.2, M('body'), .1)
box(X0-1.6, Y0-1.6, T-2.9, X1-X0+1.6, 1.6, TOP-T+2.9, M('wall'), .12)
wy0, wy1, wz0, wz1 = -2, 18, 11, 31
for a in ((X0-1.6, Y0, T-2.9, 1.6, Y1-Y0, wz0-T+2.9), (X0-1.6, Y0, wz1, 1.6, Y1-Y0, TOP-wz1), (X0-1.6, Y0, wz0, 1.6, wy0-Y0, wz1-wz0), (X0-1.6, wy1, wz0, 1.6, Y1-wy1, wz1-wz0)): box(*a, M('wall2'), .01)
fx = X0-1.2
for y0, y1 in ((wy0, (wy0+wy1)/2), ((wy0+wy1)/2, wy1)):   # дві стулки з рамою у рамі
    for a in ((y0, y1, wz0, wz0+1), (y0, y1, wz1-1, wz1), (y0, y0+.9, wz0, wz1), (y1-.9, y1, wz0, wz1)): box(fx, a[0]+.04, a[2], .8, a[1]-a[0]-.08, a[3]-a[2], M('wframe'), .1)
    for a in ((y0+.9, y1-.9, wz0+1, wz0+1.25), (y0+.9, y1-.9, wz1-1.25, wz1-1), (y0+.9, y0+1.15, wz0+1, wz1-1), (y1-1.15, y1-.9, wz0+1, wz1-1)): box(fx+.05, a[0], a[2], .45, a[1]-a[0], a[3]-a[2], M('rubber'), .04)
box(fx+.8, (wy0+wy1)/2+.2, 18, .25, .5, 2, M('silver'), .1); box(fx+1.0, (wy0+wy1)/2+.28, 18.8, .35, .34, 3, M('silver'), .12)
box(X0-1.4, wy0-1, wz0-.7, 3.4, wy1-wy0+2, .7, M('wframe'), .18)
bpy.ops.mesh.primitive_plane_add(size=1, location=(fx-.2, -(wy0+wy1)/2, (wz0+wz1)/2), rotation=(0, R(90), 0)); o = bpy.context.object; o.scale = (wz1-wz0, wy1-wy0, 1); add(o, emit('sky', img=1)); q = bpy.data.materials['sky'].node_tree; q.nodes['art'].image = bpy.data.images.load(f'{art}/../outside.png'); tint = q.nodes.new('ShaderNodeMix'); tint.name = 'tint'; tint.data_type = 'RGBA'; tint.blend_type = 'MULTIPLY'; tint.inputs[0].default_value = 1; q.links.new(q.nodes['art'].outputs[0], tint.inputs[6]); q.links.new(tint.outputs[2], q.nodes['Principled BSDF'].inputs['Emission Color'])
cyl(X0+.75, (wy0+wy1)/2, wz1+.9, .55, wy1-wy0+1.4, M('blind'), .05, axis='y'); [box(X0, y, wz1+.2, 1.5, .3, 1.5, M('wframe'), .1) for y in (wy0-1, wy1+.7)]; box(X0+.24, wy0-.6, wz1-6.4, .07, wy1-wy0+1.2, 7.3, M('blind'), .02); box(X0+.14, wy0-.6, wz1-6.8, .3, wy1-wy0+1.2, .5, M('wframe'), .1)
tube([(X0+1.0, wy1+.85, wz1+.8), (X0+1.0, wy1+.87, wz1-7), (X0+.9, wy1+.9, wz1-9.4), (X0+.75, wy1+.87, wz1-7), (X0+.7, wy1+.85, wz1+.8)], .05, M('silver'))
# ——— ПК на стіні ———
have = set(C); PX, PZ = 2, 25; WF = Y0+3.0   # x плати, висота її верху, лице панелі + стійки
Q.board('D:/opti-3d/out'); Q.pump(); Q.rails(); [Q.ram(i) for i in (1, 3)]; gf = Q.gpu(); [Q.nvme(i, f'n{i}') for i in (0, 1)]; Q.ssd()
for o in C['ssd'].objects:
    if not o.parent: o.location += Vector((2.6, 10.4, -.6))
def spin(obs, c, a, k=1):
    # Повернути на площині плати навколо c: на стіні «верх» інший, ніж на столі
    bpy.context.view_layer.update(); X = Matrix.Translation((c[0], -c[1], 0)) @ Matrix.Rotation(R(-a), 4, 'Z') @ Matrix.Diagonal((k, k, 1, 1)) @ Matrix.Translation((-c[0], c[1], 0))
    for o in obs:
        if not o.parent: o.matrix_basis = X @ o.matrix_basis
spin([o for o in C['board'].objects if o.data.materials and o.data.materials[0].name == 'emblem'], (1.5, 6.15), 90, .82)
for f in gf: spin([f], (f.location.x, -f.location.y), 90)
bpy.data.materials['screen'].node_tree.nodes['art'].image = bpy.data.images.load(f'{art}/../pump.png')   # око стоїть прямо, хоч екран на стіні стоїть сторч
coll('panel'); F = -1.0   # лице панелі
plate(rrect(-2.9, -10.4, 39.4, 29.6, 1.3), F-.5, .5, M('panel'), [(x, y, .42) for x in (-1.7, 35.3) for y in (-9.2, 18)], .08)
for x in (-1.7, 35.3):
    for y in (-9.2, 18): cyl(x, y, F-2, .7, 1.52, M('metal'), .05); cyl(x, y, F-.02, .78, .22, M('silver'), .08); cyl(x, y, F+.19, .34, .03, M('dark'), .01, 6)
slots = Heap()   # прорізи, крізь які тягнуть кабелі
for c in range(4):
    for r_ in range(9):
        x, y = 23.4+c*3.1, -8.6+r_*3.3
        if not (c < 3 and y < .2) and y < 7: slots.box(x, y, F-.03, 1.7, .4, .035, M('dark'), 0)
for c in range(7): slots.box(-.4+c*3.1, 17.95, F-.03, 1.7, .4, .035, M('dark'), 0)
slots.make(); label('OPTI', 21.5, 18.15, F+.01, .9, M('edge')) if 0 else None
for x, y in ((.6, .6), (19.8, .6), (.6, 16.4), (19.8, 16.4), (10, .6), (10, 16.4)): cyl(x, y, F, .3, .72, M('brass'), .04, 6)
def grommet(x, y, w, d): plate(rrect(x-w/2, y-d/2, w, d, d/2-.01), F-.02, .3, M('rubber'), (), .12); plate(rrect(x-w/2+.28, y-d/2+.28, w-.56, d-.56, d/2-.3), F+.27, .02, M('dark'), (), .005)
grommet(2.4, -1.6, 4.2, 1.7); grommet(22.4, 9.9, 1.7, 3.6)
[(box(x, -9.75, F, 1.1, 1.3, .22, M('metal'), .05), cyl(x+.55, -9.35, F+.2, .22, .14, M('silver'), .04)) for x in (5, 16.5)]
# блок живлення: роз'єми на верхньому торці, решітка до глядача
coll('psu'); bx, by, bw, bd, bh = 24.6, 8.2, 10, 9.4, 5.4; box(bx, by, F, bw, bd, bh, M('body'), .16); top = F+bh; cx, cy = bx+4.7, by+bd/2
cyl(cx, cy, top-.05, 4.1, .08, M('dark'), .01, 96); psuf = P.fan(cx, cy, top-.02, 3.7, 11, 'blade', .1, hub=.3, name='fan_psu', cap='gloss')
[arc(cx, cy, top+.13, r_, 0, 359.9, .055, M('metal'), 96) for r_ in (.9, 1.6, 2.3, 3.0, 3.7, 4.2)]; [box(cx+math.cos(a)*2.5-1.75, cy+math.sin(a)*2.5-.06, top+.08, 3.5, .12, .1, M('metal'), .03, math.degrees(a)) for a in [k*math.tau/8+.4 for k in range(8)]]
plate(rrect(cx-.95, cy-.95, 1.9, 1.9, .9), top+.12, .12, M('blk2'), (), .04); eyemark(cx, cy, top+.25, 1.35, M('silver'), 0, .06)
[screw(bx+a, by+b, top-.02, .2) for a in (.55, bw-.55) for b in (.55, bd-.55)]; label('OPTI  850 W', bx+bw-.42, by+bd/2, top+.01, .62, M('sticker'), -90)
side = lambda t, y, z, k, m: setattr(label(t, bx+bw+.035, y, z, k, M(m)), 'rotation_euler', (0, R(90), 0))
box(bx+bw-.02, by+3.05, F+.35, .04, .16, 4.7, M('blueb'), .01); side('OPTI', by+1.0, F+2.7, .8, 'legendw'); side('850 W', by+2.25, F+2.7, 1.25, 'legendw'); box(bx+bw-.02, by+4.2, F+.7, .04, 4.2, 4.0, M('sticker'), .01)
side('AC 100–240 V  50/60 Hz', by+4.6, F+2.7, .3, 'legend'); [box(bx+bw+.015, by+5.0+k*.5, F+.9, .02, .035, 3.6, M('legend'), 0) for k in range(5)]; [side(t, by+5.27+k*.5, F+2.7, .3, 'legend') for k, t in enumerate(('+12 V   70.8 A   850 W', '+5 V   20 A   100 W', '+3.3 V   20 A   66 W', '-12 V   0.3 A   3.6 W'))]; side('MADE BY CODE', by+7.7, F+2.7, .26, 'legend')
for i, (x, n) in enumerate(((bx+.6, 5.0), (bx+6.1, 2.0), (bx+8.3, 1.1))): box(x-.12, by-.12, F+1.5, n+.24, .2, 2.4, M('slotb'), .05)
# обплетені дроти: ряд за рядом, із гребінцями
def loom(n, path, r=.17, tint=lambda i: 'sleeve'):
    for i in range(n): tube(path(i), r, M(tint(i)), 16)
stripe = lambda i: 'sleeveb' if i in (2, 3, 8, 9) else 'sleevew' if i in (5, 6) else 'sleeve'
coll('cables'); box(17.32, 1.62, 1.0, 1.16, 4.76, 1.25, M('stick'), .08); box(17.7, 3.5, 2.2, .4, 1.0, .25, M('stick'), .06)
for k in range(2):
    def way(i, k=k): y = 1.92+i*.375; x = 30.1-i*.42; o = .36*k; return [(17.62+o*1.5, y, 2.1), (18.0+o*1.4, y, 3.3-o*.9), (20.8, y, 3.5-o), (23.4+(11-i)*.16, y+.12, 3.1-o), (x-.55, y+1.1+(11-i)*.09, 2.9-o), (x, 7.0, 2.6-o), (x, by+.1, 2.6-o)]
    loom(12, way, .165, stripe)
box(bx+.5, by-1.0, F+2.65, 5.2, .95, 1.3, M('stick'), .08)
for x in (20.9,): box(x-.09, 1.6, 2.86, .18, 4.8, .95, M('comb'), .05)
box(25.0, 6.45, 1.94, 5.4, .18, .95, M('comb'), .05)
# процесор: у втулку за панель
for j in range(2): box(1.24+j*1.3, .2, .7, 1.08, .76, 1.0, M('stick'), .07)
for k in range(2): loom(8, lambda i, k=k: [(1.42+i*.31+(i > 3)*.06, .4+k*.32, 1.6), (1.42+i*.31, .2+k*.3, 2.4-k*.35), (1.4+i*.31, -.7+k*.2, 2.3-k*.4), (1.4+i*.3, -1.5+k*.1, 1.0), (1.4+i*.3, -1.55, F-.1)], .135, lambda i: 'sleeveb' if i in (3, 4) else 'sleeve')
# відеокарта: два ряди над чипсетом до втулки
box(11.85, 9.35, 1.42, 2.0, 1.1, .8, M('stick'), .07)
for k in range(2): loom(6, lambda i, k=k: [(12.05+i*.32, 9.6, 1.62+k*.38), (12.1+i*.32, 9.0-.05*(5-i), 2.0+k*.38), (13.6+i*.2, 8.95+(5-i)*-.02+.62-i*.0-(5-i)*.0-.0+(i*.0), 3.1+k*.36) if 0 else (13.4+i*.26, 8.75+i*.17, 3.0+k*.36), (17.4, 8.9+i*.3, 3.1+k*.36), (21.0, 9.15+i*.3, 2.5+k*.36), (22.35+k*.1, 9.15+i*.3, .9), (22.4, 9.15+i*.3, F-.1)], .135, lambda i: 'sleeveb' if i in (2, 3) else 'sleeve')
box(17.6, 8.75, 2.9, .16, 1.85, .72, M('comb'), .04)
# накопичувач: плаский SATA й живлення
box(20.05, 5.62, .12, .5, .6, .4, M('stick'), .05)
[tube([(20.4, 5.8+k*.13, .32), (21.4, 5.6+k*.13, .5), (22.6, 1.2+k*.13, .1), (23.0, -3.6+k*.13, -.2), (23.9, -5.2+k*.13, -.35), (24.9, -5.2+k*.13, -.35)], .075, M('sleeveb'), 16) for k in range(3)]; box(24.2, -5.35, -.6, .6, .6, .45, M('stick'), .05); box(24.2, -4.5, -.6, .6, 1.5, .45, M('stick'), .05)
[tube([(24.3, -4.2+k*.28, -.4), (23.2, -4.0+k*.28, .2), (22.9, -2.2+k*.1, .3), (22.4+k*.1, 1.5, .0), (22.1+k*.12, 7.2, .0), (22.1+k*.16, 8.6, F-.1)], .09, M('sleeve'), 16) for k in range(4)]
for a, b in ((24.55, -8.6), (24.55, -1.2)): box(a, b, F, 5.1, .3, .75, M('metal'), .06)
# порти: монітор, USB, звук, мережа — джгутом униз до столу
io = [(2.3, .16, 'wire'), (3.4, .12, 'wire'), (4.3, .12, 'sleevew'), (5.7, .1, 'wire'), (7.0, .13, 'sleeveb')]
coll('leads')   # не входять у контур ПК
for k, (y, r_, m) in enumerate(io):
    box(-1.5, y-.3, .35, 1.25, .62, .5, M('stick'), .08); tube([(-1.3, y, .6), (-2.7, y+.1, .75), (-4.0-k*.1, y+1.8, .5), (-4.1+k*.3, 12, -.4), (-4.2+k*.34, 18, -.5), (-4.4+k*.36, 24.5, -.2), (-5.2+k*.2, 26.1, -1.2+k*.12), (-9, 26.3, -2.35+k*.18), (-30, 26.3, -2.4+k*.18)], r_, M(m), 20)
for y in (11.6, 17.4, 22): box(-4.5, y, -.75, 1.9, .5, .62, M('rubber'), .12)
coll('hoses')   # шланги: від помпи в проміжку між платою й радіатором до його штуцерів
for k, (x, z) in enumerate(Q.TUBES):
    P.tube([(x, 2.85, z), (x+.05, 1.9, z+.35), (x+1.2, .1+k*.5, 3.0+k*.2), (x+4.2, -1.45+k*.72, 3.15), (14.2, -1.75+k*.75, 3.0), (18.2, -1.85+k*.75, 3.0), (20.9, -2.4-k*.5, 3.2+k*.1), (20.5, -4.0-k*.8, 2.7), (19.7, -4.1-k*.85, 1.3), (19.7, -4.1-k*.85, .6)], .3, M('hose'), 20)
[box(x, -2.35, 2.45, .3, 1.75, 1.15, M('metal'), .12) for x in (12.6,)]
# живлення з розетки
tube([(bx+7.5, by+bd, 1.2), (bx+7.5, by+bd+1.5, 1.3), (bx+6.6, 22, .6), (bx+6.8, 25.0, -.6), (bx+8.1, 25.4, -1.4), (33.05, 24.0, -1.7)], .24, M('wire'), 20); box(bx+6.7, by+bd-.1, .2, 1.6, .5, 2, M('stick'), .1)
C2 = [c for c in C if c not in have]; Tb = Matrix.Translation((PX, -WF, PZ)) @ Matrix.Rotation(R(90), 4, 'X')
def place(cs, X):
    seen = set(); bpy.context.view_layer.update()
    for c in cs:
        for o in c.objects:
            if not o.parent: o.matrix_basis = X @ o.matrix_basis
            for sl in o.material_slots:
                m = sl.material
                if m and m.name not in seen:   # сяйво рахує колір від місця, тож переїжджає разом із деталлю
                    seen.add(m.name)
                    for q in m.node_tree.nodes:
                        if q.type == 'VECT_MATH': q.inputs[1].default_value = X @ Vector(q.inputs[1].default_value) if q.operation == 'SUBTRACT' else X.to_3x3() @ Vector(q.inputs[1].default_value)
place(C2, Tb); Q.radiator(); place([C['rad']], Matrix.Translation((PX, -(WF+1.95), PZ+3.1)))
coll('socket'); b0 = set(P.COL.objects); wells = [(1.95, 1.95), (5.55, 1.95)]; plate(rrect(0, 0, 7.5, 3.9, .35), 0, .5, M('wframe'), [(*c, 1.42) for c in wells], .1); box(.2, .2, 0, 7.1, 3.5, .06, M('wframe'), 0)
for c in wells: lathe([(1.42, .5), (1.4, .62), (1.32, .64), (1.26, .5), (1.24, .1), (0, .1)], (*c, 0), M('wframe')); [cyl(c[0]+a, c[1], .1, .17, .03, M('dark'), 0, 24) for a in (-.63, .63)]; [box(c[0]-.18, c[1]+a, .1, .36, .2, .42, M('brassy'), .04) for a in (-1.2, 1.0)]
upright(b0, 33.1, Y0+.02, 4.1); lathe([(1.18, 0), (1.18, 1.0), (1.05, 1.25), (.75, 1.5), (.6, 1.95), (0, 2.0)], (35.05, Y0+.2, 2.15), M('stick'), axis='y'); cyl(35.05, Y0+1.35, .75, .36, 1.2, M('stick'), .1)
PC = [c for c in C if c not in have]
coll('halo'); bpy.ops.mesh.primitive_plane_add(size=1, location=(PX+16.8, -(Y0+.75), PZ-4.4), rotation=(R(-90), 0, 0)); o = bpy.context.object; o.scale = (36, 26, 1); add(o, emit('halo'))
# ——— монітор ———
coll('monitor'); MX, MW, MH, MY, MZ = -21.5, 32, 18, -3.4, 5.6
box(MX-MW/2-.3, MY-.9, MZ-.7, MW+.6, .95, MH+1.0, M('body'), .22); box(MX-MW/2-.22, MY+.02, MZ-.62, MW+.44, .07, MH+.84, M('glass'), .03); box(MX-7, MY-2.4, MZ+3, 14, 1.8, 10, M('body'), .6)
plate(rrect(MX-5.4, MY-4.4, 10.8, 8.2, 1.4), T, .24, M('case'), (), .08); plate(rrect(MX-1.3, MY-3.5, 2.6, 1.0, .48), T+.2, 14, M('case'), (), .1); plate(rrect(MX-1.75, MY-3.95, 3.5, 1.9, .7), T+.2, .22, M('case'), (), .08); lathe([(0, 0), (1.0, 0), (1.05, .06), (1.0, .12), (0, .12)], (MX, MY-2.26, 1.9), M('body'), axis='y')
bpy.ops.mesh.primitive_plane_add(size=1, location=(MX, -(MY+.1), MZ+MH/2), rotation=(R(90), 0, 0)); o = bpy.context.object; o.scale = (MW, MH, 1); add(o, emit('art', img=1))
label('OPTI', MX, MY+.1, MZ-.32, .42, M('edge'), lie='y'); box(MX+MW/2-1.2, MY+.08, MZ-.4, .4, .03, .08, M('led'), .01)
tube([(MX+1.8, MY-2.3, 9), (MX+2.6, MY-3.4, 4), (MX+3, MY-4.2, T+.5), (MX+8, Y0+1.6, T+.3), (PX-6, Y0+1.5, T+.4)], .16, M('wire'))
coll('bias'); bpy.ops.mesh.primitive_plane_add(size=1, location=(MX, -(MY-1.0), MZ+MH/2), rotation=(R(-90), 0, 0)); o = bpy.context.object; o.scale = (MW*.9, MH*.86, 1); add(o, emit('bias'))
# ——— колонки: дифузор із гумовим підвісом, рупор із куполом, фазоінвертор ———
coll('speakers')
for x in (MX-MW/2-8.2, MX+MW/2+1.1):
    w, d, h, y, z0 = 7.2, 8, 12.8, -4.8, T+.75; f = y+d; box(x, y, z0, w, d-1.1, h, M('body'), .22); [box(x+.3, y+a, T, w-.6, 2.6, .78, M('foam'), .12) for a in (.5, d-3.4)]
    b0 = set(P.COL.objects); c = w/2; wy_, ty = 8.0, 3.05; g = 1.12; plate(rrect(.02, .02, w-.04, h-.04, .35), 0, 1.12, M('baffle'), [(c, wy_, 2.62), (c, ty, 1.62)], .14)
    lathe([(3.02, 0), (3.02, .1), (2.94, .17), (2.66, .17), (2.6, .04)], (c, wy_, g), M('metal')); lathe(curve([(2.62, .02), (2.5, .2), (2.28, .26), (2.08, .16), (1.98, -.02)], 6), (c, wy_, g), M('rubber')); lathe(curve([(1.99, 0), (1.5, -.32), (1.0, -.62), (.8, -.74)], 5), (c, wy_, g), M('cone_')); lathe(curve([(.84, -.72), (.72, -.42), (.42, -.26), (0, -.2)], 6), (c, wy_, g), M('domeb'))
    [lathe([(q+.02, .0-.62*(2-q)), (q, .025-.62*(2-q)), (q-.02, .0-.62*(2-q))], (c, wy_, g+.012), M('cone_')) for q in (1.25, 1.5, 1.75)]; [screw(c+2.84*math.cos(a), wy_+2.84*math.sin(a), g+.15, .11) for a in [k*math.tau/6+.52 for k in range(6)]]
    lathe([(1.86, 0), (1.86, .07), (1.78, .1), (1.6, .04)], (c, ty, g), M('metal')); lathe(curve([(1.62, .04), (1.35, -.04), (.95, -.26), (.66, -.5)], 6), (c, ty, g), M('stick')); lathe(curve([(.64, -.5), (.56, -.3), (.32, -.14), (0, -.08)], 6), (c, ty, g), M('domeb')); [screw(c+1.7*math.cos(a), ty+1.7*math.sin(a), g+.05, .08) for a in [k*math.tau/4+.78 for k in range(4)]]
    plate(rrect(c-2.0, h-1.42, 4.0, .6, .29), g-.01, .03, M('dark'), (), .005); tube([(a, b, g+.02) for a, b in [*rrect(c-2.0, h-1.42, 4.0, .6, .29), rrect(c-2.0, h-1.42, 4.0, .6, .29)[0]]], .05, M('metal'), 2)
    label('OPTI', c, .72, g+.01, .42, M('legendw')); cyl(w-.65, h-1.1, g, .09, .03, M('cyan'), .01, 16); upright(b0, x, f-1.12, z0+h)
tube([(MX-MW/2-4.4, -4.6, 2), (MX-MW/2-4.2, -6.6, 0), (MX-MW/2-2, Y0+1.3, T+.2), (MX, Y0+1.2, T+.3)], .11, M('wire'))
# ——— килимок, клавіатура, миша ———
coll('desk'); mx, my, mw, md = -39, 7.4, 42, 15.6; plate(rrect(mx, my, mw, md, .9), T, .16, M('felt'), (), .05); st = rrect(mx+.3, my+.3, mw-.6, md-.6, .7); tube([(x, y, T+.15) for x, y in st]+[(*st[0], T+.15)], .045, M('stitch'), 2)
kx, ky, kw = -35.6, 10, 23.4; box(kx, ky, T+.14, kw, 9.7, .75, M('case'), .22); box(kx+.35, ky+.35, T+.6, kw-.7, 9.0, .32, M('body'), .05)
def cap(x, y, w, d, z, m, tilt):
    # Клавіша: вужча догори, з увігнутим верхом
    g = []; n = 6
    for j in range(n+1):
        r_ = []
        for i in range(n+1): u, v = i/n*2-1, j/n*2-1; r_.append((x+w/2+u*(w/2-.17), y+d/2-.05+v*(d/2-.2), z+.62+tilt*v-.055*(1-u*u)))
        g.append(r_)
    e = [g[0][i] for i in range(n)]+[g[j][n] for j in range(n)]+[g[n][n-i] for i in range(n)]+[g[n-j][0] for j in range(n)]; lo = []
    for a, b, c_ in e: u = (a-x-w/2)/(w/2-.17); v = (b-y-d/2+.05)/(d/2-.2); lo.append((x+w/2+u*w/2, y+d/2+v*d/2, z))
    o = loft([lo, e], m, True); q = loft(g, m); [f.modifiers.new('b', 'BEVEL') for f in ()]; return o
rows = [('Esc', 'F1', 'F2', 'F3', 'F4', 'F5', 'F6', 'F7', 'F8', 'F9', 'F10', 'F11', 'F12', 'Del', ''), ('`', *'1234567890-=', ('Bksp', 2), 'Hm'), (('Tab', 1.5), *'QWERTYUIOP[]', ('\\', 1.5), 'Up'), (('Caps', 1.75), *"ASDFGHJKL;'", ('Enter', 2.25), 'Dn'), (('Shift', 2.25), *'ZXCVBNM,./', ('Shift', 1.75), '^', 'End'), (('Ctrl', 1.25), ('Win', 1.25), ('Alt', 1.25), ('', 6.25), 'Alt', 'Fn', 'Ctl', '<', 'v', '>')]
u = (kw-1.1)/16
for j, row in enumerate(rows):
    x = kx+.55; y = ky+.5+j*1.46
    for i, k in enumerate(row):
        t, n = k if isinstance(k, tuple) else (k, 1)
        if (j, i) == (0, 14): lathe([(0, 0), (.6, 0), (.62, .7), (.56, .8), (0, .8)], (x+u/2, y+.7, T+.9), M('silver')); break
        m = 'keya' if t in ('Esc', 'Enter') else 'keyd' if len(t) > 1 and j or t in ('^', '<', 'v', '>') or (j == 0 and 5 <= i <= 8) else 'key'; w = n*u; cap(x+.05, y+.05, w-.1, 1.36, T+.88, M(m), .05*(j-2.5)/2.5)
        if t: label(t, x+w/2, y+.66, T+1.5+.012, .3 if len(t) > 1 else .44, M('legendw' if m != 'key' else 'legend'))
        x += w
helix = [(-16.2+k*.075, 4.8+.4*math.cos(k*.9), T+.52+.4*math.sin(k*.9)) for k in range(100)]; tube([(kx+17, ky+.1, T+.6), (kx+17, ky-1.6, T+.45), (kx+17.4, 5.4, T+.35), helix[0]], .13, M('sleevew')); tube(helix, .13, M('sleevew'), 3); cyl(-8.0, 4.8, T+.5, .3, 1.5, M('silver'), .08, axis='x'); tube([helix[-1], (-8.6, 4.8, T+.5), (-7.2, 4.8, T+.5), (-6, 4.0, T+.3), (-5.5, 0, T+.2), (-6.5, Y0+2, T+.2)], .13, M('sleevew'))
hump = curve([(-4.1, 1.0), (-3.4, 1.3), (-2.0, 1.86), (-.4, 2.34), (.9, 2.46), (2.1, 2.22), (3.2, 1.6), (4.1, .9)], 8); b0 = set(P.COL.objects); half = [(0, -3.98), (1.1, -3.92), (1.68, -3.5), (1.84, -2.4), (1.74, -.7), (1.84, .8), (2.02, 2.0), (1.86, 3.0), (1.2, 3.75), (0, 4.0)]
ms = Shell(ring2(half+[(-x, y) for x, y in half[-2:0:-1]], 8), lambda x, y: float(np.interp(y, *zip(*hump)))-.09*x*x, lambda x, y: .1, lambda x, y: .5, 1.15, 2.5); ms.make(M('padw'), .07, .06, 6); on = lambda pts, r_, m='dark': tube([(x, y, ms.z(x, y)-.008) for x, y in pts], r_, M(m), 3)
on([(0, -3.7+k*.2) for k in range(16)], .03); on([(-1.62+k*.135, -.72+.1*(-1.62+k*.135)**2) for k in range(25)], .03); [on([(q*(1.62-.0*k), -.46-.2*k) for k in range(15)], .025) for q in (-1, 1)]
plate(rrect(-.34, -3.2, .68, 1.75, .33), 1.42, .4, M('dark'), (), .04); wz_ = ms.z(0, -2.35); cyl(0, -2.35, wz_-.32, .62, .4, M('rubber'), .1, axis='x'); [cyl(a, -2.35, wz_-.32, .635, .05, M('metal'), .01, axis='x') for a in (-.13, .13)]
q = plate(rrect(-.17, -1.2, .34, .62, .16), ms.z(0, -.9)-.03, .12, M('padg'), (), .04); eyemark(0, 1.0, ms.z(0, 1.0)-.01, 1.0, M('earg'), 0, .07)
Q.moved(b0, Matrix.Translation((-5.2, -14.6, T+.16)) @ Matrix.Rotation(R(10), 4, 'Z'))
# ——— геймпад ———
coll('gamepad'); b0 = set(P.COL.objects); K = 1.17; half = [(0, -2.42), (1.3, -2.5), (2.6, -2.72), (3.6, -2.68), (4.25, -2.2), (4.62, -1.0), (4.95, .6), (5.12, 2.1), (5.08, 3.3), (4.66, 4.08), (4.02, 4.12), (3.44, 3.55), (2.98, 2.9), (2.45, 2.45), (1.5, 2.3), (0, 2.28)]
half = [(x*K, y*K) for x, y in half]; dip = lambda y: (lambda t: t*t*(3-2*t))(min(1, max(0, (y-.9)/4.2))); tp, bt = lambda x, y: 3.1-1.15*dip(y)-.012*x*x, lambda x, y: .85*(1-dip(y))
gp = Shell(ring2(half+[(-x, y) for x, y in half[-2:0:-1]], 7), tp, bt, lambda x, y: bt(x, y)+(tp(x, y)-bt(x, y))*.42, 1.35, 2.1); sl, dp, sr, ab = (-3.62, -.82), (-1.88, .92), (1.88, .92), (3.62, -.82); gz = lambda c: gp.z(*c)
def seat(c, before):   # деталь, збудована в нулі, — на поверхню корпусу за її нахилом
    e = .5; n = Vector((-(gz((c[0]+e, c[1]))-gz((c[0]-e, c[1])))/(2*e), (gz((c[0], c[1]+e))-gz((c[0], c[1]-e)))/(2*e), 1)).normalized(); Q.moved(before, Matrix.Translation((c[0], -c[1], gz(c))) @ Vector((0, 0, 1)).rotation_difference(n).to_matrix().to_4x4())
gp.make(M('padw'), .085, .075, 6, [(*sl, 2.35, 1.03), (*sr, 2.35, 1.03), (*dp, gz(dp)-.16, .95)]); gp.seamline(M('earg'))
for c in (sl, sr):
    b2 = set(P.COL.objects); lathe([(1.03, -.3), (1.03, .02), (1.0, .05), (.95, .02), (.93, -.6)], (0, 0, 0), M('gbtn')); lathe([(1, -.62), (0, -.62)], (0, 0, 0), M('dark')); lathe(curve([(.9, -.6), (.78, -.3), (.52, -.06), (.36, .1), (.33, .36)], 5), (0, 0, 0), M('stick'))
    lathe([(.33, .34), (.7, .38), (.79, .45), (.8, .6), (.76, .67), (.66, .68), (.58, .62), (.3, .55), (0, .54)], (0, 0, 0), M('stick')); [cyl(0+.79*math.cos(a), 0+.79*math.sin(a), 0+.42, .035, .2, M('stick'), .01, 8) for a in [k*math.tau/40 for k in range(40)]]; seat(c, b2)
b2 = set(P.COL.objects); lathe(curve([(.95, .02), (.9, .04), (.6, -.08), (0, -.12)], 5), (0, 0, 0), M('gbtn')); [box(-a, -b, -.12, 2*a, 2*b, .3, M('stick'), .09) for a, b in ((.74, .24), (.24, .74))]; seat(dp, b2)
for dx, dy, t, m in ((0, .8, 'A', 'leaf2'), (.8, 0, 'B', 'redpin'), (-.8, 0, 'X', 'blueb'), (0, -.8, 'Y', 'yellow')): c = (ab[0]+dx, ab[1]+dy); z = gz(c); lathe([(.43, 0), (.43, .02), (.4, .03)], (*c, z), M('earg')); lathe([(.38, -.1), (.38, .16), (.34, .21), (.2, .235), (0, .24)], (*c, z), M('gbtn')); label(t, *c, z+.242, .5, M(m))
z = gz((0, -1.5)); lathe([(.56, -.1), (.56, .04), (.5, .07), (0, .08)], (0, -1.5, z), M('silver')); eyemark(0, -1.5, z+.085, .78, M('gbtn'), 0, .09); [lathe([(.2, -.05), (.2, .06), (.16, .09), (0, .1)], (*c, gz(c)), M('gbtn')) for c in ((-.95, -.72), (.95, -.72))]; plate(rrect(-.25, -.42, .5, .24, .11), gz((0, -.3))-.03, .11, M('gbtn'), (), .03)
for q in (-1, 1):
    bmp = [(1.05, -2.62), (2.3, -2.86), (3.5, -2.9), (4.22, -2.5), (4.44, -1.9), (4.1, -2.0), (3.4, -2.32), (2.2, -2.36), (1.1, -2.24)]; bmp = Shell(ring2([(q*x*K, y*K) for x, y in bmp], 5), lambda x, y: 2.86-.05*x*x*.3, lambda x, y: 1.5, lambda x, y: 2.0, .34, 2.2); bmp.make(M('gbtn'), .06, .05, 3)
    blob([((q*3.55, -3.35, 1.35), (.95, .75, .95), (0, 0, 0)), ((q*3.6, -3.8, .95), (.85, .5, .55), (0, 0, 0))], M('stick'), .08, 5)
Q.moved(b0, Matrix.Translation((14.6, -15.2, T)) @ Matrix.Rotation(R(30), 4, 'Z'))
# ——— вкладиші на дроті ———
coll('earbuds'); ex, ey = 21.6, 3.4
def bud(x, y, a, q):
    b1 = set(P.COL.objects); blob([((0, 0, .72), (.74, .62, .68), (0, 0, 0)), ((.42, 0, .6), (.52, .4, .42), (0, 12, 0)), ((.8, 0, .46), (.4, .28, .3), (0, 10, 0))], M('ear'), .045, 5); tube([(.7, 0, .47), (1.5, 0, .37), (2.35, 0, .27)], .235, M('ear'), 8); tube([(2.35, 0, .27), (2.42, 0, .265)], .238, M('silver'), 2); tube([(2.42, 0, .265), (2.95, 0, .2)], .14, M('earg'), 4)
    blob([((-.16, q*.5, .92), (.36, .13, .24), (-q*22, 0, 0))], M('dark'), .03, 2); blob([((.1, 0, 1.36), (.22, .1, .05), (0, 0, 0))], M('dark'), .025, 1); Q.moved(b1, Matrix.Translation((x, -y, T)) @ Matrix.Rotation(R(a), 4, 'Z')); return (x+2.95*math.cos(R(a)), y-2.95*math.sin(R(a)), T+.2)
e1, e2 = bud(20.0, 9.9, 60, 1), bud(24.4, 11.2, 104, 1); sp = (22.6, 6.4, T+.2)
coil = [(ex+(2.75+.3*math.sin(a*.41+1)+.1*math.sin(a*1.7))*math.cos(a), ey+(2.45+.28*math.cos(a*.33)+.1*math.sin(a*2.1))*math.sin(a), T+.1+.035*k/6+.07*(1+math.sin(a*1.31))) for k in range(76) for a in (k*math.pi/6-2.4,)]; ed = coil[-1]
tube([(ex+7.0, ey-3.6, T+.2), (ex+5.6, ey-4.2, T+.12), (ex+2.4, ey-4.0, T+.1), *coil, (sp[0]-.8, sp[1]-1.0, T+.3), sp], .095, M('ear'), 6); cyl(ex+7.7, ey-3.6, T+.2, .19, 1.5, M('ear'), .07, axis='x'); cyl(ex+9.0, ey-3.6, T+.2, .1, 1.2, M('brassy'), .03, axis='x'); [cyl(ex+a, ey-3.6, T+.2, .104, .06, M('dark'), 0, axis='x') for a in (8.75, 9.05, 9.3)]
tube([sp, (sp[0]+.25, sp[1]+.5, T+.2)], .15, M('ear'), 2); [tube([(sp[0]+.2, sp[1]+.45, T+.18), ((sp[0]+e[0])/2+k*.9, (sp[1]+e[1])/2+.7, T+.1), e], .065, M('ear')) for k, e in ((-1, e1), (1, e2))]
# ——— лампа ———
coll('lamp'); lx, ly = -43.5, 13.5; lathe(curve([(0, .5), (.8, .52), (2.6, .4), (3, .18), (3, 0)], 5), (lx, ly, T), M('body')); lathe([(.5, .4), (.5, 1.1), (.36, 1.3)], (lx, ly, T), M('brassy'))
j1, j2, j3 = (lx, ly, T+1.2), (lx-1.4, ly-.4, 12.4), (lx+6.4, ly-2.2, 19.4)
for d in (-.28, .28): tube([(j1[0], j1[1]+d, j1[2]), (j2[0], j2[1]+d, j2[2])], .15, M('brassy'), 2); tube([(j2[0], j2[1]+d, j2[2]), (j3[0], j3[1]+d, j3[2])], .15, M('brassy'), 2)
[cyl(p[0], p[1], p[2], .55, 1.0, M('body'), .12, axis='y') for p in (j2, j3)]; [cyl(p[0], p[1]+.6, p[2], .28, .3, M('brassy'), .06, axis='y') for p in (j2, j3)]
LD = Vector((.5, -.34, -1)).normalized(); RT = Vector((0, 0, -1)).rotation_difference(LD).to_matrix(); hp = Vector((j3[0]+.3, -(j3[1]+.1), j3[2]-.3))+RT @ Vector((0, 0, -4.1)); hx, hy, hz = hp.x, -hp.y, hp.z; b0 = set(P.COL.objects)
lathe([(0, 4.3), (.62, 4.28), (.78, 4.14), (.8, 2.9)], (0, 0, 0), M('body')); [lathe([(.8, a), (.84, a-.03), (.84, a-.13), (.8, a-.16)], (0, 0, 0), M('brassy')) for a in (3.95, 2.98)]; lathe(curve([(.8, 2.9), (1.2, 2.62), (1.95, 1.9), (2.5, .9), (2.68, 0)], 7)+[(2.72, -.05), (2.66, -.1)], (0, 0, 0), M('body')); lathe(curve([(2.63, -.06), (2.42, .88), (1.85, 1.8), (1.1, 2.4), (0, 2.5)], 7), (0, 0, 0), M('enamel')); cyl(0, 0, 1.5, .42, .9, M('brassy'), .05)
bpy.ops.mesh.primitive_uv_sphere_add(radius=.82, location=(0, 0, .95)); finish(add(bpy.context.object, emit('bulb')), 0); Q.moved(b0, Matrix.Translation(hp) @ RT.to_4x4())
tube([(lx-1.4, ly+1.2, T+.3), (lx-3.4, ly+.5, T+.15), (lx-3.6, ly-8, T+.15), (lx-3.4, Y0+1, T+.15)], .11, M('wire'))
for a, b, f0, f1 in ((j1, j2, .1, .48), (j2, j3, .06, .4)):   # пружини вздовж плечей
    a_, b_ = Vector(a), Vector(b); u_ = (b_-a_).normalized(); n1 = Vector((0, 1, 0)); n2 = u_.cross(n1); L_ = (b_-a_).length; tube([tuple(a_+u_*L_*(f0+(f1-f0)*k/150)+(n1*math.cos(k*.8)+n2*math.sin(k*.8))*.2+n2*.0) for k in range(151)], .035, M('silver'), 3); tube([tuple(a_+u_*L_*f1), tuple(a_+u_*L_*.72)], .03, M('silver'), 2)
# ——— рослина й горнятко ———
coll('small'); px, py = -43.6, 22; lathe(curve([(0, 0), (1.7, 0), (2.0, .25), (2.5, 2.4), (2.75, 4.2)], 6)+[(2.78, 4.3), (2.6, 4.34), (2.5, 4.2), (2.4, 3.7)], (px, py, T+.25), M('pot')); lathe([(0, 0), (2.7, 0), (3.0, .4), (2.9, .42), (2.6, .2), (0, .2)], (px, py, T), M('pot')); lathe([(0, 3.85), (1.4, 3.8), (2.45, 3.65)], (px, py, T+.25), M('soil'), 48)
def leaf(base, tip, wd, m, droop):
    b, t = Vector(base), Vector(tip); a = t-b; side = a.cross(Vector((0, 0, 1))).normalized(); up = side.cross(a).normalized(); rows_ = []
    for i in range(13):
        k = i/12; w = wd*math.sin(math.pi*min(1, k**.72))**.9*(1-.12*k); c_ = b+a*k+up*(math.sin(k*math.pi)*.5*droop)-Vector((0, 0, 1))*droop*k*k*1.3; rows_.append([tuple(c_+side*w*v+up*(abs(v)*w*.42+.05*math.sin(k*22)*abs(v))) for v in (-1, -.66, -.33, 0, .33, .66, 1)])
    o = loft(rows_, m); q = o.modifiers.new('s', 'SOLIDIFY'); q.thickness = .035; tube([a[3] for a in rows_[:-1]], .022, M('stem'), 2)
for i in range(24):
    a = i*2.399; k = i/23; l = 1.0+2.9*(1-k)**.6+random.uniform(-.3, .3); h = 4.0+7.2*k+random.uniform(-.5, .5); b = (px+.25*math.cos(a), py+.25*math.sin(a), T+4); m_ = (px+l*.55*math.cos(a), py+l*.55*math.sin(a), T+h); tube([b, ((b[0]+m_[0])/2, (b[1]+m_[1])/2, (T+4+m_[2])/2+.7), m_], .06, M('stem'), 6); L_ = 2.0+random.random()*.9
    leaf(m_, (m_[0]+L_*math.cos(a), m_[1]+L_*math.sin(a), m_[2]+.75-.9*(1-k)), .82+random.random()*.25, M('leaf' if i % 3 else 'leaf2'), .7+.4*(1-k))
gx, gy = 34, 18; lathe([(0, 0), (3.5, 0), (3.55, .06), (3.55, .22), (3.48, .28), (0, .28)], (gx, gy, T), M('foam')); g0 = (gx, gy, T+.28)
lathe([(0, 0), (1.95, 0), (2.08, .08), (2.16, .3), (2.2, .42)], g0, M('clay')); lathe(curve([(2.2, .4), (2.55, .95), (2.74, 2.0), (2.78, 4.0), (2.74, 5.6)], 7)+[(2.7, 5.74), (2.6, 5.8)], g0, glaze()); lathe([(2.6, 5.8), (2.52, 5.74), (2.5, 5.5), (2.5, 1.4), (1.8, .6), (0, .5)], g0, M('enamel')); lathe([(2.52, 4.85), (0, 4.85)], g0, M('tea'))
hd = lambda k, z: (gx-.92*k, gy+.4*k, T+.28+z); tube([hd(2.6, 4.75), hd(3.5, 4.95), hd(4.35, 4.3), hd(4.35, 3.0), hd(3.6, 1.95), hd(2.6, 1.6)], .36, bpy.data.materials['glaze'])
st = lambda k, z: (gx+.5*k, gy+.866*k, T+.28+z); tube([st(1.7, 4.8), st(2.4, 5.4), st(2.68, 5.86), st(2.84, 5.4), st(2.88, 3.7)], .035, M('ear')); a, b, c = st(2.92, 2.5); box(a-.55, b-.02, c, 1.1, .05, 1.25, M('paper'), .01, -30); a, b, c = st(2.95, 3.3); box(a-.55, b-.02, c, 1.1, .05, .25, M('blueb'), .01, -30)
# ——— вікно, приколоте до стіни ———
coll('note'); nx, nz = -21.5, 31.5; bend = lambda x, z: .12+.9*max(0, (nz+.6-z)/5)**2.2+.5*max(0, (x-nx-1)/5.4)**2*max(0, (nz+1-z)/5.4)   # аркуш відходить від стіни знизу
def sheet(x, z, w, h, m, lift): loft([[(x+w*i/18, Y0+bend(x+w*i/18, z+h*j/12)+lift, z+h*j/12) for i in range(19)] for j in range(13)], M(m))
sheet(nx-6.4, nz-4.4, 12.8, 8.8, 'paper', 0); sheet(nx-6.4, nz+2.7, 12.8, 1.7, 'blueb', .02); [cyl(nx+3.4+k*1.05, Y0+.15, nz+3.55, .27, .04, M('paper'), .01, 32, axis='y') for k in range(3)]
[sheet(nx-5.2, nz+.9-k*1.6, l, .5, 'wall2', .02) for k, l in enumerate((9, 10.4, 6.6))]
lathe(curve([(0, 1.5), (.62, 1.45), (.7, 1.25), (.42, 1.0), (.4, .6), (.85, .35), (.9, .2), (0, .16)], 4), (nx, Y0+.25, nz+4.1), M('redpin'), axis='y')
OBJ = dict(monitor=['monitor'], pc=[c.name for c in PC if c.name not in ('leads', 'socket')], speakers=['speakers'], pad=['gamepad'], note=['note'])
# ——— світло ———
nodes = lambda k: bpy.data.materials[k].node_tree.nodes['Principled BSDF'].inputs
wd = bpy.data.worlds.new('w'); s.world = wd; wd.use_nodes = True; bg = wd.node_tree.nodes['Background'].inputs
def area(name, loc, to, size, kind='AREA'):
    d = bpy.data.lights.new(name, kind); o = bpy.data.objects.new(name, d); s.collection.objects.link(o); o.location = loc; o.rotation_euler = (Vector(to)-Vector(loc)).to_track_quat('-Z', 'Y').to_euler()
    if kind == 'AREA': d.size = size
    else: d.spot_size = R(112); d.spot_blend = .75; d.shadow_soft_size = size
    return d
key = area('key', (22, -74, 86), (-4, 4, 10), 24); fill = area('fill', (96, -20, 44), (0, -2, 8), 46); lamp = area('lampl', hp+LD*.15, hp+LD*20, 1.1, 'SPOT'); sun = area('win', (X0-30, -2, 48), (-18, -10, 0), 7)
for m in bpy.data.materials:  # сяйво кольору ока, як у програмі
    if m.name.startswith(('g_', 'd_', 'k_')) or m.name.endswith('_sweep') or m.name == 'emblem':
        for q in [q for q in m.node_tree.nodes if q.type == 'VALTORGB']:
            for i, x in enumerate(q.color_ramp.elements): x.color = P.hexc((('0b3a66', '0d4f86', '0a3560', '0b4a74') if m.name.startswith('d_') else ('35c8ff', '1f8bff', '3fb0ff', '6fe0ff'))[i % 4])
for k, c in (('mag', '3f9bff'), ('cyan', '35d6ff')): nodes(k)['Emission Color'].default_value = nodes(k)['Base Color'].default_value = P.hexc(c)
GLOW = [m for m in bpy.data.materials if m.name.startswith(('g_', 'd_', 'k_')) or m.name in ('glow', 'ring', 'bar', 'ram_on', 'cyan', 'mag', 'emblem') or m.name.endswith('_sweep')]; base = {m.name: nodes(m.name)['Emission Strength'].default_value for m in GLOW}
#        світло кімнати      ключове           бокове    лампа            вікно (колір, сила, сонце)     монітор  стрічки            ПК
L = dict(
 idle=(('eaf3fc', .6), ('fff6ea', 40000), 12000, ('ffe2b8', 0), ('d8ecff', 2.4, 'fff0d6', 46000), .95, ('ffffff', 0), 1),
 game=(('3c52a8', .7), ('a4b6ff', 13000), 11000, ('ffb070', 0), ('3a4f9a', .7, '5c84ff', 3000), 1.5, ('1f6dff', 5), 2.4),
 work=(('f2f7fd', .8), ('ffffff', 54000), 16000, ('fff4e2', 6000), ('f6fbff', 4.0, 'fff4e0', 90000), 1.05, ('ffffff', 0), .8),
 movie=(('2c4460', .6), ('a4bcd8', 6500), 6500, ('ffb070', 0), ('1a2c48', .3, '4a6a9a', 400), 2.6, ('ff9a50', 2.2), .4),
 night=(('3c4688', .65), ('98a6e8', 6500), 6000, ('ffa95c', 13000), ('2c3e80', .6, '8fa4ff', 3600), 1.5, ('ff8a3c', 0), .15))
v = Vector((1, -1, 1)).normalized(); cam = bpy.data.cameras.new('c'); cam.type = 'ORTHO'; cam.clip_end = 900; co = bpy.data.objects.new('c', cam); s.collection.objects.link(co); s.camera = co; co.rotation_euler = v.to_track_quat('Z', 'Y').to_euler(); r2, r3, r6 = .70710678, .81649658, .40824829
# кадр: уся кімната із запасом 1,5
sx0, sx1 = (X0-1.6-Y1)*r2, (X1-Y0+1.6)*r2; sy0, sy1 = (X0+Y0-3.2)*r6-TOP*r3, (X1+Y1)*r6-(T-2.9)*r3; FW, FH = sx1-sx0+3, sy1-sy0+3; mx_, my_ = (sx0+sx1)/2, (sy0+sy1)/2
CC = Vector((mx_*r2, mx_*r2, -my_/r3)) if 0 else Vector((mx_/r2/2, mx_/r2/2, -my_/r3)); HH = int(W*FH/FW); zoom = os.environ.get('ZOOM')   # ZOOM=x,y,z,ширина — крупний план
if zoom: zx, zy, zz, zw = map(float, zoom.split(',')); CC = Vector((zx, -zy, zz)); FW = zw; HH = int(W*.8)
if SOLO: CC = Vector((14.6, 6, 18.4)); FW = 65; HH = int(W*.596); C['speakers'].hide_render = True   # PC=1 — стіна з ПК для другого варіанта
cam.ortho_scale = FW if W >= HH else FW*HH/W; co.location = CC+v*300; s.render.resolution_x, s.render.resolution_y = W, HH; k = W/FW
def scr(x, y, z): dx, dy, dz = x-CC.x, y+CC.y, z-CC.z; return [round(((dx-dy)*r2*k+W/2)/W, 5), round((((dx+dy)*r6-dz*r3)*k+HH/2)/HH, 5)]
json.dump(dict(tv=[scr(MX-MW/2, MY+.1, MZ+MH), scr(MX+MW/2, MY+.1, MZ+MH), scr(MX-MW/2, MY+.1, MZ)], ratio=HH/W), open(f'{out}/geo.json', 'w'))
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
        tint.inputs[7].default_value = P.hexc(sc); nodes('sky')['Emission Strength'].default_value = se; nodes('bulb')['Emission Color'].default_value = P.hexc(lc); nodes('bulb')['Emission Strength'].default_value = 9 if le else .25
        bpy.data.materials['art'].node_tree.nodes['art'].image = bpy.data.images.load(f'{art}/{n}.png'); nodes('art')['Emission Strength'].default_value = te
        for b in ('bias', 'halo'): nodes(b)['Emission Color'].default_value = P.hexc(bc); nodes(b)['Emission Strength'].default_value = be
        nodes('screen')['Emission Strength'].default_value = min(1.2, .4+pc*.3)
        for m in GLOW: nodes(m.name)['Emission Strength'].default_value = base[m.name]*pc
        S.shoot(f'{out}/{n}.png', int(samples))
