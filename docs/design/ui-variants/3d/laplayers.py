# Шари ноутбука для програми: blender -b --factory-startup -P laplayers.py -- <тека текстур> <тека шарів> <набір>
# ONLY=lcool,lap — лише ці шари набору, решта лишається з минулого разу.
# Набори: ground (корпус із платою й екраном), parts (деталі), small (гвинти, тримачі, що лежить поверх деталей), fans, shadow, mask.
# Для перефарбування кожен шар рендериться ще кілька разів, тож карти точні (розкладає їх color-panel/split.py):
#   _0 і _1 — корпус чорний і білий, світло вимкнене; _m — де корпус узагалі фарбується; _d — звичайний корпус без світла;
#   _l — біле світло; _t — світло сіре за місцем у переливі.
import sys, os, json, math, time; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import setup as S, parts as P, real as Q, laptop as L, bpy
from mathutils import Matrix, Vector
tex, out, what = sys.argv[-3:]; K, W, H = 52, 4400, 3000; T0 = time.time(); os.makedirs(out, exist_ok=True)
s = S.reset(); s.render.use_persistent_data = True; S.light(); S.cam(0, 0, 0, W/K, W, H); D = bpy.data; C = D.collections
L.PREVIEW = False; quad, fans = L.build(tex); L.pose(); print('QUAD', quad)
P.coll('floor'); bpy.ops.mesh.primitive_plane_add(size=300, location=(10, -8, -.36)); P.add(bpy.context.object, P.M('white'))
for f in fans:  # знак на маточині стоїть, крутяться лише лопаті
    for q in list(f.children):
        if q.data.materials[0].name == 'sticker': m = q.matrix_world.copy(); q.parent = None; q.matrix_world = m
bpy.context.view_layer.update(); GROUND = ['lap', 'board', 'board2', 'lid']; STAY = ['floor', *GROUND]
PARTS = ['lcool', *[f'cb{k}' for k in range(12)], 'lcpu', 'lgpu', 'lbat', *[f'bb{k}' for k in range(4)]]+[n for i in (0, 1) for n in (f'lram{i}', f'lnvme{i}', f'lnvme{i}_bolt', f'clip{i}_0', f'clip{i}_1')]
meta = json.load(open(f'{out}/{what}.json')) if os.environ.get('ONLY') else {}
ONLY = os.environ.get('ONLY', '').split(',') if os.environ.get('ONLY') else None
def scr(x, y, z): return (W/2+(x-y)*.70710678*K, H/2+((x+y)*.40824829-z*.81649658)*K)
def show(cam, light=()):
    for c in C:
        for o in c.objects: o.hide_render = not (c.name in cam or c.name in light); o.visible_camera = c.name in cam; o.is_holdout = False
def border(cs, pad=8):
    g = bpy.context.evaluated_depsgraph_get(); p = []
    for o in [o for c in cs for o in C[c].objects]: e = o.evaluated_get(g); p += [scr(v.x, -v.y, v.z) for v in (e.matrix_world @ Vector(c) for c in e.bound_box)]
    return [int(min(q[0] for q in p))-pad, int(min(q[1] for q in p))-pad, int(max(q[0] for q in p))+pad, int(max(q[1] for q in p))+pad]
def shot(name, b, n=96):
    if ONLY and name.strip('_').split('_')[0] not in ONLY: return
    r = s.render; r.use_border = r.use_crop_to_border = True; r.border_min_x, r.border_max_x = b[0]/W, b[2]/W; r.border_min_y, r.border_max_y = 1-b[3]/H, 1-b[1]/H
    S.shoot(f'{out}/{name}.png', n); meta[name] = [b[0]-W/2, b[1]-H/2, b[2]-b[0], b[3]-b[1]]

# ——— Матеріали: що фарбується (і наскільки світле), що світиться (і де в переливі) ———
BODY = dict(blk=.86, blk2=.74, mat2=.8, wht=.9, steel2=.8, pcb_lap2=1)
INK = dict(line=.04, sticker=.03, ink=.04, print=.03, chipt=.06)
LAMP = dict(cyan=0, mag=1, glow=0)
def node(m): return m.node_tree.nodes['Principled BSDF']
class Keep:
    # Міняє входи матеріалів і повертає все, як було
    def __enter__(k): k.old, k.links = [], []; return k
    def put(k, m, **v):
        p, t = node(m), m.node_tree
        for n, x in v.items():
            i = p.inputs[n.replace('_', ' ')]; k.old.append((i, tuple(i.default_value) if hasattr(i.default_value, '__len__') else i.default_value))
            for l in list(i.links): k.links.append((t, l.from_socket, i)); t.links.remove(l)
            i.default_value = x
    def __exit__(k, *_):
        for i, v in reversed(k.old): i.default_value = v
        for t, a, b in k.links: t.links.new(a, b)
gray = lambda v: (v, v, v, 1)
white_pcb = D.images.load(f'{tex}/lap2-white.png'); mats = [m for m in D.materials if m.use_nodes and 'Principled BSDF' in m.node_tree.nodes]
def view(v): s.view_settings.view_transform = v
def passes(name, b, body=True, strip=False, n=128):
    lamps = dict(smoke=0) if strip else LAMP
    if strip:  # смуга рівня горить уся; кільця тим часом темні
        with Keep() as k:
            [k.put(D.materials[m], Emission_Strength=0) for m in LAMP if m in D.materials]; own = node(D.materials['smoke']); k.put(D.materials['smoke'], Base_Color=P.hexc('3fe0ff'), Emission_Color=P.hexc('3fe0ff'), Emission_Strength=.9, Coat_Weight=0); shot(name, b, n)
    else: shot(name, b, n)
    view('Standard')
    def lights(k, v):
        for m in LAMP:
            if m in D.materials and (strip or v is None): k.put(D.materials[m], Base_Color=gray(0), Emission_Strength=0)
        for m, t in lamps.items():
            if m in D.materials: k.put(D.materials[m], Base_Color=gray(0), Emission_Color=gray(v(t) if v else 0), Emission_Strength=(.9 if strip else P.MATS[m][4]) if v else 0)
    for q, v in (('d', None), ('l', lambda t: 1), ('t', lambda t: t)):
        with Keep() as k: lights(k, v); shot(f'_{name}_{q}', b, 64)
    if body:
        for q in '01':
            with Keep() as k:
                lights(k, None)
                for m in mats:
                    t = BODY.get(m.name, INK.get(m.name))
                    if t is None: continue
                    k.put(m, Metallic=0)
                    if m.name == 'pcb_lap2' and q == '1': i = next(l.from_node for l in node(m).inputs['Base Color'].links); i.image, dark = white_pcb, i.image
                    else: k.put(m, Base_Color=gray(t*(q == '1')))
                shot(f'_{name}_{q}', b, 64)
                if q == '1': i.image = dark
        view('Raw')
        with Keep() as k:
            for m in mats: k.put(m, Base_Color=gray(0), Metallic=0, Emission_Color=gray(m.name in BODY or m.name in INK), Emission_Strength=1, Specular_IOR_Level=0, Coat_Weight=0)
            shot(f'_{name}_m', b, 16)
    view('Khronos PBR Neutral')

if what == 'ground': show(GROUND, ['floor']); passes('lap', border(GROUND), n=192)
if what == 'parts':
    RAISE = 100/(.81649658*K)  # планку й накопичувач знімаємо піднятими: у гнізді контакти лишилися б чорними
    for c, n in (('lcool', 'lcool'), ('lram0', 'lram'), ('lnvme0', 'lnvme'), ('lbat', 'lbat')):
        up = c[-1] == '0'; Q.put(c, (0, 0, RAISE*up)); show([c], STAY); b = border([c]); passes(n, b, body=n != 'lnvme')
        if n != 'lnvme': passes(n+'_on', b, body=False, strip=True, n=96)
        if up: Q.put(c); [m.__setitem__(1, m[1]+100) for q, m in meta.items() if (not ONLY or n in ONLY) and q.strip('_').startswith(n)]
    for c in ('lcpu', 'lgpu'): show([c], STAY); shot(c, border([c]), 128)
if what == 'small':
    for k in (0, 1): show([f'clip0_{k}'], STAY); shot(f'lclip{k}', border([f'clip0_{k}']))
    n = 'lnvme0_bolt'; obs = [o for o, _ in Q.G[n][0]]; shaft, head = obs[:6], obs[6:]
    for i in range(9):
        Q.put(n, turn=i*10); show([n], STAY); [setattr(o, 'hide_render', True) for o in shaft]; shot(f'lbolt{i}', border([n]), 64)
    Q.put(n, (0, 0, .5)); show([n], STAY); [setattr(o, 'visible_camera', False) for o in head]; shot('lshaft', border([n]), 64); b = meta['lshaft']; meta['lshaft'] = [b[0], b[1]+.5*.81649658*K, b[2], b[3]]
    # Гвинт лягає: шість нахилів, усі — з місця, де він лежатиме; останній — із тінню на платі
    bpy.ops.mesh.primitive_plane_add(size=6, location=(18.75, -7.6, L.Z)); f = bpy.context.object; P.coll('near'); P.add(f, P.M('white')); f.is_shadow_catcher = True
    for i in range(6): Q.put(n, (L.ASIDE[0], L.ASIDE[1], L.ASIDE[2]+(.3 if i < 5 else 0)), L.LIE*i/5, 'X'); show([n]+['near']*(i == 5), STAY if i < 5 else ['floor']); shot(f'lscrew{i}', border([n], 24), 64); b = meta[f'lscrew{i}']; meta[f'lscrew{i}'] = [b[0], b[1]+(.3 if i < 5 else 0)*.81649658*K, b[2], b[3]]
    Q.put(n)
    # Що з корпусу й плати лежить ближче за деталі: самі деталі вирізають усе, що закривають
    show(GROUND+PARTS)
    for c in PARTS:
        for o in C[c].objects: o.is_holdout = True
    shot('_over', border(GROUND), 48); show(PARTS)
    for c in PARTS:
        for o in C[c].objects: o.hide_render = c not in PARTS
    for c, n in (('lcool', 'lcool'), ('lram0', 'lram'), ('lnvme0', 'lnvme'), ('lbat', 'lbat')): show([c]); shot(f'_only_{n}', border([c]), 16)
if what == 'fans':
    # Кільце не світить на лопаті: його колір міняється, а картинки лопатей — ні
    for m in LAMP: node(D.materials[m]).inputs['Emission Strength'].default_value = 0
    s.frame_start, s.frame_end = 0, 2; f = fans[0]; show(['lcool'], STAY); m = f.matrix_basis.copy(); a, b = scr(3.25, 3.95, .92), 1.75*K*1.2; b = [int(a[0]-b), int(a[1]-b*.6), int(a[0]+b), int(a[1]+b*.6)]
    spin = lambda a: m @ Matrix.Rotation(-math.radians(a), 4, 'Z'); f.rotation_mode = 'QUATERNION'
    for blur in (0, 1):
        s.render.use_motion_blur = bool(blur); s.render.motion_blur_shutter = 2
        for i in range(8):
            f.animation_data_clear(); f.matrix_basis = spin(i*1.25)
            if blur:
                for fr, d in ((0, -4), (1, 0), (2, 4)): f.matrix_basis = spin(i*1.25+d); f.keyframe_insert('rotation_quaternion', frame=fr)
                s.frame_set(1)
            shot(f'fan_lap_{"b" if blur else "s"}{i}', b, 64)
if what == 'shadow':
    for c in GROUND:
        for o in list(C[c].objects): o.data.materials.clear(); o.data.materials.append(P.M('white'))
    s.render.resolution_percentage = 50; b = border(GROUND); big = [(b[0]-300)//2*2, b[1]//2*2, (b[2]+300)//2*2, (b[3]+300)//2*2]
    show(['floor']); shot('_floor', big); show(STAY); shot('_plate', big); show(['floor'], [*GROUND, *PARTS]); shot('_sh_lap', big, 128)
    MOVE = dict(lcool=(0, -.5, L.UP['cool']), lram=(0, .24, L.UP['ram']), lnvme=(.36, 0, L.UP['nvme']), lbat=(0, 0, L.UP['bat']), lcpu=(0, 0, L.UP['chip']), lgpu=(0, 0, L.UP['chip']))
    for k, v in MOVE.items():
        c = k+'0' if k in ('lram', 'lnvme') else k
        for up in (0, 1): Q.put(c, tuple(q*up for q in v)); show(STAY, [c]); shot(f'_sh_{k}{"_up" if up else ""}', big, 128)
        Q.put(c)
if what == 'mask':
    view('Raw')
    for m in mats:
        p = node(m); [m.node_tree.links.remove(l) for i in ('Base Color', 'Emission Color') for l in list(p.inputs[i].links)]
        for k, v in (('Base Color', gray(0)), ('Metallic', 0), ('Emission Color', gray(m.name == 'pcb_lap2')), ('Emission Strength', 1), ('Specular IOR Level', 0), ('Coat Weight', 0)): p.inputs[k].default_value = v
    show(GROUND+[c for c in PARTS if 'clip' in c]); shot('_mask_lap', border(GROUND), 16)
meta['_quad'] = quad; json.dump(meta, open(f'{out}/{what}.json', 'w')); print('DONE', what, round(time.time()-T0))
