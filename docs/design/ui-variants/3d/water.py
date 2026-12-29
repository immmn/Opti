# Вода в охолодженні: колба біля радіатора й прозорі шланги з бульбашками.
# Кадр ПК цілком і зблизька: blender -b --factory-startup -P water.py -- <тека> <кадр ока> <wide,close,tank> <якість> <частка розміру>
import sys, os, math, random; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import setup as S, parts as P, real as Q, bpy
from waterline import AT, RAD, LOW, TOP, LEVEL
from mathutils import Vector
from parts import box, cyl, finish, add, R
M = P.M
WATER = ('ff3cc0', '8a45ff', '3f8bff', '38e6ff')  # знизу вгору; ті самі кольори, що у вентиляторів радіатора
SURFACE = ('a4f2ff', 0, .06, .6, .5)
EYE = Vector((1, -1, 1)).normalized()  # звідки дивиться камера

def nodes(name):
    m = bpy.data.materials.new(name); m.use_nodes = True; n = m.node_tree.nodes; return m, n, m.node_tree.links, n['Principled BSDF'], n['Material Output']
def turned(a, up=0): return Vector((math.cos(math.atan2(EYE.y, EYE.x)+R(a)), math.sin(math.atan2(EYE.y, EYE.x)+R(a)), up)).normalized()
def clear(name, base, edge, glints, rough=.04):
    # Прозора стінка без заломлення: видно відблиски й край, а тінь від неї не чорна.
    # glints — смуги світла вздовж скла: (куди дивиться стінка, вузькість, сила).
    m, n, l, p, out = nodes(name); n.remove(p); t = n.new('ShaderNodeBsdfTransparent'); g = n.new('ShaderNodeBsdfGlossy'); g.inputs['Roughness'].default_value = rough
    w = n.new('ShaderNodeLayerWeight'); w.inputs['Blend'].default_value = .35; r = n.new('ShaderNodeMapRange'); r.inputs['To Min'].default_value = base; r.inputs['To Max'].default_value = edge
    x = n.new('ShaderNodeMixShader'); l.new(w.outputs['Facing'], r.inputs['Value']); l.new(r.outputs[0], x.inputs[0]); l.new(t.outputs[0], x.inputs[1]); l.new(g.outputs[0], x.inputs[2]); last = x.outputs[0]; geo = n.new('ShaderNodeNewGeometry')
    for to, cut, power in glints:
        d = n.new('ShaderNodeVectorMath'); d.operation = 'DOT_PRODUCT'; d.inputs[1].default_value = to; q = n.new('ShaderNodeMapRange'); q.interpolation_type = 'SMOOTHSTEP'; q.inputs['From Min'].default_value = cut; q.inputs['To Max'].default_value = power
        e = n.new('ShaderNodeEmission'); a = n.new('ShaderNodeAddShader'); l.new(geo.outputs['Normal'], d.inputs[0]); l.new(d.outputs['Value'], q.inputs['Value']); l.new(q.outputs[0], e.inputs['Strength']); l.new(last, a.inputs[0]); l.new(e.outputs[0], a.inputs[1]); last = a.outputs[0]
    l.new(last, out.inputs['Surface']); return m
def flow(name, center, along, span, colors, mid, edge):
    # Вода світиться зсередини: посередині ясніша, до країв темніша — так видно, що посудина кругла.
    m = Q.grad(name, center, along, span, colors, 1, .1); n = m.node_tree.nodes; l = m.node_tree.links; p = n['Principled BSDF']; p.inputs['Coat Weight'].default_value = .5
    w = n.new('ShaderNodeLayerWeight'); w.inputs['Blend'].default_value = .5; q = n.new('ShaderNodeMapRange'); q.inputs['From Max'].default_value = .9; q.inputs['To Min'].default_value = mid; q.inputs['To Max'].default_value = edge; l.new(w.outputs['Facing'], q.inputs['Value']); l.new(q.outputs[0], p.inputs['Emission Strength'])
    x = n.new('ShaderNodeMix'); x.data_type = 'RGBA'; x.blend_type = 'MULTIPLY'; x.inputs[0].default_value = 1; x.inputs[7].default_value = (.5, .5, .56, 1); src = p.inputs['Base Color'].links[0].from_socket; l.new(src, x.inputs[6]); l.new(x.outputs[2], p.inputs['Base Color']); return m
def bubble():
    # Бульбашка у воді: світлий обідок, прозора середина й цятка світла вгорі.
    m, n, l, p, out = nodes('bubble'); n.remove(p); t = n.new('ShaderNodeBsdfTransparent'); e = n.new('ShaderNodeEmission'); e.inputs['Color'].default_value = P.hexc('f2fdff'); e.inputs['Strength'].default_value = 1.3
    w = n.new('ShaderNodeLayerWeight'); w.inputs['Blend'].default_value = .5; r = n.new('ShaderNodeValToRGB'); r.color_ramp.elements[0].position = .32; r.color_ramp.elements[0].color = (.1,)*3+(1,); r.color_ramp.elements[1].position = .8; r.color_ramp.elements[1].color = (.95,)*3+(1,)
    x = n.new('ShaderNodeMixShader'); l.new(w.outputs['Facing'], r.inputs['Fac']); l.new(r.outputs['Color'], x.inputs[0]); l.new(t.outputs[0], x.inputs[1]); l.new(e.outputs[0], x.inputs[2]); l.new(x.outputs[0], out.inputs['Surface']); return m
def ball(at, r, m):
    bpy.ops.mesh.primitive_uv_sphere_add(segments=32, ring_count=16, radius=r, location=at); return finish(add(bpy.context.object, m), 0)

def tank(kind='water'):
    # kind: water — як на картинці; для програми: dry — порожня, wet — повна по кришку, top — повна кольору поверхні
    P.coll('tank'); x, y = AT; c = Vector((x, -y, 0))
    # Кришка й дно з чорного корпусу, тонкі сріблясті кільця тримають скло
    cyl(x, y, .1, RAD+.14, .72, M('cool'), .09, 96); cyl(x, y, .8, RAD+.07, .09, M('frame'), .03, 96)
    cyl(x, y, TOP-.03, RAD+.07, .09, M('frame'), .03, 96); cyl(x, y, TOP+.04, RAD+.14, .6, M('cool'), .09, 96)
    cyl(x, y, TOP+.62, .56, .1, M('cool2'), .04, 64); Q.eyemark(x, y, TOP+.73, .85, M('silver'), 0, .06)
    # Знизу вода приходить із радіатора через штуцер, угорі колбу тримає хомут
    x0 = Q.AIO['x']+Q.AIO['l']+.9; w = x-RAD-x0
    cyl(x0+w/2-.05, y, .47, .25, w+.1, M('silver'), .04, axis='x'); cyl(x0+.08, y, .47, .33, .12, M('frame'), .03, axis='x')
    box(x0-.02, y-.3, TOP+.12, w+.2, .6, .36, M('cool'), .06)
    for k in (-.17, .17): cyl(x0+w/2, y+k, TOP+.46, .07, .05, M('silver'), .01, 24)
    bpy.ops.mesh.primitive_cylinder_add(vertices=128, radius=RAD, depth=TOP-LOW, end_fill_type='NOTHING', location=(x, -y, (TOP+LOW)/2)); finish(add(bpy.context.object, clear('tankglass', .04, .5, ((turned(-44), .988, .62), (turned(52), .996, .3)))), 0)
    # Вода: стінка з переливом і хвиляста поверхня з меніском
    if kind == 'dry': return
    ra, n = RAD-.07, 128; wave = lambda px, py: LEVEL+.05*math.sin(3.1*px+1.2*py+.6)+.03*math.sin(4.3*py-2*px)
    v, f = [], []
    for z in (LOW-.03, None):
        for i in range(n): a = i*math.tau/n; q = (ra*math.cos(a), ra*math.sin(a)); v.append((q[0], q[1], z if z else wave(*q)+.03 if kind == 'water' else TOP))
    f = [(i, (i+1) % n, n+(i+1) % n, n+i) for i in range(n)]
    me = bpy.data.meshes.new('water'); me.from_pydata(v, [], f); o = bpy.data.objects.new('water', me); o.location = c; P.COL.objects.link(o)
    m = flow('water', (x, -y, (LOW+LEVEL)/2), (0, 0, 1), LEVEL-LOW, WATER, .5, .1) if kind != 'top' else P.mat('surface', *SURFACE); me.materials.append(m); finish(o, 0)
    if kind != 'water': return
    v, f, K = [(0, 0, wave(0, 0))], [], 10
    for k in range(1, K+1):
        for i in range(n): a = i*math.tau/n; q = (ra*k/K*math.cos(a), ra*k/K*math.sin(a)); v.append((*q, wave(*q)+(.03 if k == K else 0)))
    f = [(0, 1+i, 1+(i+1) % n) for i in range(n)]+[(1+k*n+i, 1+(k+1)*n+i, 1+(k+1)*n+(i+1) % n, 1+k*n+(i+1) % n) for k in range(K-1) for i in range(n)]
    me = bpy.data.meshes.new('surface'); me.from_pydata(v, [], f); o = bpy.data.objects.new('surface', me); o.location = c; P.COL.objects.link(o); me.materials.append(P.mat('surface', *SURFACE)); finish(o, 0)
    rim = bpy.data.curves.new('rim', 'CURVE'); rim.dimensions = '3D'; rim.bevel_depth = .014; q = rim.splines.new('POLY'); q.points.add(n-1); q.use_cyclic_u = True
    for i, d in enumerate(q.points): d.co = (*v[-n+i], 1)
    o = bpy.data.objects.new('rim', rim); o.location = c; P.COL.objects.link(o); rim.materials.append(P.mat('rim', 'e8fdff', 0, .2, 0, .9))
    # Бульбашки біля ближньої стінки: (кут від напряму на камеру, висота, радіус)
    b = bpy.data.materials.get('bubble') or bubble(); front = math.atan2(EYE.y, EYE.x)
    for a, z, r in ((-38, 1.35, .062), (12, 1.75, .045), (-14, 2.3, .078), (24, 2.75, .05), (-4, 3.2, .06), (34, 3.62, .072), (-24, 3.8, .04)):
        t = front+R(a); ball((x+ra*math.cos(t), -y+ra*math.sin(t), z), r, b)

PALE = ('ff98d4', 'b69aff', '98b6ff', '97edff')  # зворотна світліша на 0,28 білого, щоб трубки не зливалися на перехресті; так само в dye.rs
FLOWS = WATER[::-1], PALE
def hoses(up=0, seed=4, fizz=True):
    # Ті самі шланги, але прозорі: стінка, вода всередині й бульбашки. Перший несе воду до радіатора, другий — назад.
    Q.tubes(up); wall = clear('hosewall', .05, .4, ((Vector((-.25, -.2, 1)).normalized(), .985, .5),), .08); b = bpy.data.materials.get('bubble') or bubble(); rnd = random.Random(seed)
    x0, x1 = Q.TUBES[0][0], Q.AIO['x']+Q.AIO['l']+.45
    for k, o in enumerate(list(bpy.data.collections['tubes'].objects)):
        # Середня лінія: та сама крива без товщини
        o.data.bevel_depth = 0; bpy.context.view_layer.update(); e = o.evaluated_get(bpy.context.evaluated_depsgraph_get()); me = e.to_mesh(); line = [q.co.copy() for q in me.vertices]; e.to_mesh_clear()
        water = o.copy(); water.data = o.data.copy(); P.COL.objects.link(water); water.data.bevel_depth = .2; o.data.bevel_depth = .26
        for d in (o, water): d.data.bevel_resolution = 10
        o.data.materials[0] = wall; g = flow(f'flow{k}', ((x0+x1)/2, 0, 0), (1, 0, 0), x1-x0, FLOWS[k], .42, .06)
        water.data.materials[0] = g
        if not fizz: continue
        run = [0]
        for a, c in zip(line, line[1:]): run.append(run[-1]+(c-a).length)
        s = 1.2+k*.7
        while s < run[-1]-1.6:
            i = next(i for i, q in enumerate(run) if q >= s); d = (line[i]-line[i-1]).normalized(); out = (EYE-d*EYE.dot(d)).normalized(); side = d.cross(out)
            w = rnd.uniform(-.55, .55); ball(line[i]+out*.2*math.sqrt(1-w*w)+side*.2*w, rnd.choice((.036, .048, .06)), b)
            s += rnd.choice((.28, .5, 1.5, 2.1, 2.8))

if __name__ == '__main__' and '--' in sys.argv:
    out, eye, shots, samples, part = sys.argv[-5:]; os.makedirs(out, exist_ok=True); k = float(part)
    s = S.reset(); S.light(); s.render.film_transparent = False; s.render.use_persistent_data = True
    Q.board('D:/opti-3d/out'); Q.aio(); Q.rails(); [Q.ram(i) for i in (1, 3)]; Q.gpu(); Q.post(); Q.nvme(0, 'n0'); Q.nvme(1, 'n1'); tank(); hoses()
    P.coll('floor'); bpy.ops.mesh.primitive_plane_add(size=300, location=(10, -8, -.31)); add(bpy.context.object, M('white'))
    bpy.data.materials['screen'].node_tree.nodes['art'].image = bpy.data.images.load(eye)
    CAM = dict(wide=(10.6, 6.8, 2.3, 36, 2240, 1502), close=(15.6, .6, 2.6, 16.5, 2200, 1500), tank=(20.2, -1.6, 2.7, 7.2, 1500, 1500))
    for n in shots.split(','): x, y, z, w, a, b = CAM[n]; S.cam(x, y, z, w, int(a*k), int(b*k)); S.shoot(f'{out}/{n}.png', int(samples))
