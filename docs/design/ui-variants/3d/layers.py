# Шари нової моделі ПК для програми: blender -b --factory-startup -P layers.py -- <тека> <набір>
# ONLY=gpu,gpu_on — лише ці шари набору, решта лишається з минулого разу.
# Набори: parts (деталі), small (гвинти, планки, защіпки, згин трубок), fans, shadow, mask, water (після shadow). Кадр спільний, як у render.py.
import sys, os, json, math, time; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import setup as S, parts as P, real as Q, bpy
from mathutils import Matrix, Vector
out, what = sys.argv[-2:]; K, W, H = 52, 4400, 3000; T0 = time.time(); os.makedirs(out, exist_ok=True)
s = S.reset(); s.render.use_persistent_data = True; S.light(); S.cam(0, 0, 0, W/K, W, H); D = bpy.data
score = Q.score; Q.score = lambda _: score('   ')  # цифри малює програма
def part(name, make):
    fans = make(); P.COL = D.collections[name]; Q.group(name, set()); return fans or []
Q.board('D:/opti-3d/out')
for g in [g for g in Q.G if 'latch' in g]:  # защіпки рухаються, тож на плиті їх немає
    c = D.collections.new(g); s.collection.children.link(c)
    for o, _ in Q.G[g][0]: D.collections['board'].objects.unlink(o); c.objects.link(o)
fans = dict(rad=Q.radiator()); part('cpu', Q.pump); Q.rails(); part('ram', lambda: Q.ram(0, 'ram')); fans['gpu'] = part('gpu', Q.gpu); Q.post(); part('nvme', lambda: Q.nvme(0, 'nvme')); part('ssd', Q.ssd); part('hdd', Q.hdd); [P.cable(n) for n in P.CABLES]; P.riser()
P.coll('floor'); bpy.ops.mesh.primitive_plane_add(size=300, location=(10, -8, -.31)); P.add(bpy.context.object, P.M('white'))
D.materials['screen'].node_tree.nodes['art'].image = D.images.new('black', 4, 4)
bpy.context.view_layer.update()
# Знак на маточині стоїть: лопаті повторюють себе що 40°, а знак — ні, і він стрибав би
for f in sum(fans.values(), []):
    for q in list(f.children):
        if q.data.materials[0].name in ('sticker', 'silver'): m = q.matrix_world.copy(); q.parent = None; q.matrix_world = m
C = D.collections; meta = {}; RISE = Q.RISE
def scr(x, y, z): return (W/2+(x-y)*.70710678*K, H/2+((x+y)*.40824829-z*.81649658)*K)
def show(cam, light=()):
    for c in C:
        for o in c.objects: o.hide_render = not (c.name in cam or c.name in light); o.visible_camera = c.name in cam
def border(obs, pad=8):
    bpy.context.view_layer.update(); g = bpy.context.evaluated_depsgraph_get(); p = []
    for o in obs: e = o.evaluated_get(g); p += [scr(v.x, -v.y, v.z) for v in (e.matrix_world @ Vector(c) for c in e.bound_box)]
    return [int(min(q[0] for q in p))-pad, int(min(q[1] for q in p))-pad, int(max(q[0] for q in p))+pad, int(max(q[1] for q in p))+pad]
ONLY = os.environ.get('ONLY', '').split(',') if os.environ.get('ONLY') else None
if ONLY: meta = json.load(open(f'{out}/{what}.json'))
def shot(name, b, n=96):
    if ONLY and name not in ONLY: return
    r = s.render; r.use_border = r.use_crop_to_border = True; r.border_min_x, r.border_max_x = b[0]/W, b[2]/W; r.border_min_y, r.border_max_y = 1-b[3]/H, 1-b[1]/H
    S.shoot(f'{out}/{name}.png', n); meta[name] = [b[0]-W/2, b[1]-H/2, b[2]-b[0], b[3]-b[1]]
def tubes(up):
    if 'tubes' in C:
        for o in list(C['tubes'].objects): D.curves.remove(o.data)
        D.collections.remove(C['tubes'])
    Q.tubes(up); return list(C['tubes'].objects)
def lit(k, col, e):
    p = D.materials[k].node_tree.nodes['Principled BSDF']; p.inputs['Emission Color'].default_value = P.hexc(col); p.inputs['Emission Strength'].default_value = e; p.inputs['Base Color'].default_value = P.hexc(col if e else 'eafcff')
STAY = ['floor', 'board']
if what == 'parts':
    show(['board'], ['floor', 'rad']); shot('board', border(C['board'].objects), 160)
    show(['rad'], STAY); shot('rad', border(C['rad'].objects), 128)
    for k in ('cpu', 'ram', 'gpu', 'nvme', 'ssd', 'hdd', 'gpu_post', 'riser', *P.CABLES): show([k], STAY+(['rad'] if k == 'cpu' else [])); shot(k, border(C[k].objects), 128)
    for k, m in (('ram', 'ram_on'), ('gpu', 'bar')): lit(m, '3fe0ff', 1.3); show([k], STAY); shot(k+'_on', border(C[k].objects), 96); lit(m, 'eafcff', 0)
    b = border([o for o in C['hdd'].objects if o.name.startswith('platter')]); arm = [o for o in C['hdd'].objects if o.name.startswith('arm')][0]; pv = Vector((22.2+3.1+2.35, -(1.4+3.2+2.35), 0)); show(['hdd'], STAY); base = arm.matrix_world.copy()
    for i, a in enumerate((0, 7, 14)): arm.matrix_world = Matrix.Translation(pv) @ Matrix.Rotation(math.radians(-a), 4, 'Z') @ Matrix.Translation(-pv) @ base; shot(f'hdd_arm{i}', b, 96)
if what == 'small':
    for r in ('rail0', 'rail1'): show([r], STAY); shot(r, border(C[r].objects))
    bolt = [o for o, _ in Q.G['rail0_bolt0'][0]]; shaft, head = bolt[:6], bolt[6:]; b = border(head)
    for i in range(9): Q.put('rail0_bolt0', turn=i*10); show(['rail0_bolt0'], STAY+['rail0']); [setattr(o, 'hide_render', True) for o in shaft]; shot(f'bolt{i}', b, 64)
    Q.put('rail0_bolt0', (0, 0, .5)); show(['rail0_bolt0'], STAY); [setattr(o, 'visible_camera', False) for o in head]; shot('shaft', border(shaft), 64); b = meta['shaft']; meta['shaft'] = [b[0], b[1]+.5*.81649658*K, b[2], b[3]]; Q.put('rail0_bolt0')
    for g, n, a, ax in (('latch0_0', 12, -38, 'X'), ('latch0_1', 12, 38, 'X'), ('gpu_latch', 10, 62, 'Y')):
        for i in range(n): Q.put(g, turn=a*i/(n-1), axis=ax); show([g], STAY); shot(f'{g}_{i}', border(C[g].objects), 64)
        Q.put(g)
    for k in (0, 1): t = tubes(0); show(['tubes'], STAY+['rad', 'cpu']); t[1-k].hide_render = True; shot(f'tube{k}', border([t[k]]), 128)
    # Середина трубок у пʼяти положеннях помпи, одиниці сцени на екрані; згинає їх програма
    bend = []
    for i in range(5):
        row = []
        for o in tubes(RISE['cpu']*i/4):
            o.data.bevel_depth = 0; bpy.context.view_layer.update(); me = o.evaluated_get(bpy.context.evaluated_depsgraph_get()).to_mesh(); v = [scr(q.co.x, -q.co.y, q.co.z) for q in me.vertices]; row.append([[round((x-W/2)/K, 3), round((y-H/2)/K, 3)] for x, y in v[::2]])
        bend.append(row)
    meta['_tubes'] = bend; print('TUBE', [len(r) for r in bend[0]], bend[0][0][0], bend[0][0][-1])
if what == 'fans':
    s.frame_start, s.frame_end = 0, 2
    for k, f in (('rad', fans['rad'][1]), ('gpu', fans['gpu'][1])):
        show([k], STAY+(['cpu'] if k == 'rad' else [])); m = f.matrix_basis.copy(); g = [q for q in [f, *f.children]]; b = border(g, 14); spin = lambda a: m @ Matrix.Rotation(-math.radians(a), 4, 'Z'); f.rotation_mode = 'QUATERNION'
        for blur in (0, 1):
            s.render.use_motion_blur = bool(blur); s.render.motion_blur_shutter = 2
            for i in range(8):
                f.animation_data_clear(); f.matrix_basis = spin(i*5)
                if blur:
                    for fr, d in ((0, -15), (1, 0), (2, 15)): f.matrix_basis = spin(i*5+d); f.keyframe_insert('rotation_quaternion', frame=fr)
                    s.frame_set(1)
                shot(f'fan_{k}_{"b" if blur else "s"}{i}', b, 64)
        f.animation_data_clear(); f.matrix_basis = m
if what == 'shadow':
    for o in list(C['board'].objects):
        if not any(m.name.startswith('pcb_') for m in o.data.materials): D.objects.remove(o)
        else: o.data.materials.clear(); o.data.materials.append(P.M('white'))
    s.render.resolution_percentage = 50; a = [scr(*q) for q in ((-8, 18, 0), (20, -10, 0), (6, -10, 6), (30, 32, 0))]; big = [int(a[0][0])//2*2, int(a[2][1])//2*2, int(a[1][0]+500)//2*2, int(a[3][1])//2*2]
    show(['floor']); shot('_floor', big); show(['floor', 'board']); shot('_plate', big); show(['floor'], ['board', 'rad']); shot('_sh_board', big, 128)
    for k in ('cpu', 'ram', 'gpu', 'nvme', 'ssd', 'hdd', *P.CABLES):
        for up in (0,) if k in P.CABLES else (0, 1):
            if k in RISE: Q.put(k, (.9*up if k in ('ssd', 'hdd') else 0, .42*up if k == 'nvme' else 0, RISE[k]*up))
            if k == 'cpu': tubes(RISE[k]*up)
            show(['floor', 'board'], [k, 'tubes'] if k == 'cpu' else [k]); shot(f'_sh_{k}{"_up" if up else ""}', big, 128)
        if k in RISE: Q.put(k)
    for g in ('gpu', 'gpu_post'): Q.put(g, (0, 7.6, 0))
    show(['floor', 'board'], ['gpu', 'gpu_post', 'riser']); shot('_sh_gpu2', big, 128)
if what == 'mask':
    def flat(n, v): m = D.materials.new(n); m.use_nodes = True; q = m.node_tree.nodes['Principled BSDF']; q.inputs['Base Color'].default_value = (0, 0, 0, 1); q.inputs['Emission Color'].default_value = (v, v, v, 1); q.inputs['Emission Strength'].default_value = 1; q.inputs['Specular IOR Level'].default_value = 0; return m
    W1, B1 = flat('w1', 1), flat('b1', 0); s.view_settings.view_transform = 'Raw'; stand = ['board', 'rail0', 'rail1', *[c.name for c in C if 'latch' in c.name]]
    for c in stand:
        for o in C[c].objects: ms = o.data.materials; top = any(m and m.name.startswith('pcb_') for m in ms); ms.clear(); ms.append(W1 if top else B1)
    show(stand); shot('_mask_board', border(C['board'].objects), 16)
if what == 'water':
    # Прозорі шланги й колба. Для перефарбування кожен шар ще тричі: з чорною водою (_0), білою (_1) і сірою за місцем у переливі (_t)
    import water as A
    def passes(name, b, mats, top=False):
        shot(name, b, 160)
        def paint(v):
            for m, turned in mats:
                n = m.node_tree.nodes; r = [q for q in n if q.type == 'VALTORGB']
                if r: e = r[0].color_ramp.elements; [setattr(q, 'color', (*(v((1-i/(len(e)-1)) if turned else i/(len(e)-1)),)*3, 1)) for i, q in enumerate(e)]
                else: [setattr(n['Principled BSDF'].inputs[k], 'default_value', (*(v(0),)*3, 1)) for k in ('Base Color', 'Emission Color')]
        s.view_settings.view_transform = 'Standard'
        for k, v in (('0', lambda t: 0), ('1', lambda t: 1), ('t', lambda t: t)):
            if not top or k != 't': paint(v); shot(f'_{name}_{k}', b, 64)
        s.view_settings.view_transform = 'Khronos PBR Neutral'
    def drop(c):
        for o in list(C[c].objects): D.objects.remove(o)
        D.collections.remove(C[c])
    A.hoses(0, fizz=False); t = list(C['tubes'].objects); P.coll('tank0'); D.collections.remove(C['tank0'])
    for k in (0, 1):
        own = [o for o in t if o.data.materials[0].name == f'flow{k}']+[t[k]]; show(['tubes', 'rad'], STAY+['cpu'])
        for o in C['rad'].objects: o.is_holdout = True
        for o in t: o.hide_render = o not in own
        passes(f'tube{k}', border(own), [(D.materials[f'flow{k}'], k == 1)])
    for o in C['rad'].objects: o.is_holdout = False
    drop('tubes'); box = None
    for kind in ('wet', 'dry', 'top'):
        A.tank(kind); show(['tank', 'rad'], STAY); box = box or border(C['tank'].objects)
        for o in C['rad'].objects: o.is_holdout = True
        if kind == 'dry': shot('tank_dry', box, 160)
        else: passes(f'tank_{kind}', box, [(D.materials['water' if kind == 'wet' else 'surface'], True)], kind == 'top')
        for o in C['rad'].objects: o.is_holdout = False
        if kind != 'top': drop('tank')
    s.render.resolution_percentage = 50; b = json.load(open(f'{out}/shadow.json'))['_sh_board']; big = [b[0]+W//2, b[1]+H//2, b[0]+b[2]+W//2, b[1]+b[3]+H//2]
    show(['floor'], ['board', 'rad', 'tank']); shot('_sh_board', big, 128)
json.dump(meta, open(f'{out}/{what}.json', 'w')); print('DONE', what, round(time.time()-T0))
