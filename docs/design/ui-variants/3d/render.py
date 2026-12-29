# Шари для застосунку: blender -b -P render.py -- <тека> <day|night> <набір>
# Кадр спільний для всіх: початок координат сцени — у точці (W/2, H/2), K пікселів на одиницю.
import sys, os, json, math, time; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import setup as S, parts as P, bpy
from mathutils import Matrix, Vector
out, theme, what = sys.argv[-3:]; K, W, H = 52, 4400, 3000; LIFT = 4; T0 = time.time()
os.makedirs(out, exist_ok=True); s = S.reset(); s.render.use_persistent_data = True; S.light(theme == 'night'); S.cam(0, 0, 0, W/K, W, H)
fans = {}; tex = os.path.dirname(out.rstrip('/')); LAP = what.startswith('lap'); BASE = ['lap', 'lid'] if LAP else ['board']
if LAP: P.lap(tex); P.lid(tex, theme == 'night'); fans['lap'] = P.lcool(); P.lram(); P.lnvme(); P.lbat(); P.chips()
else: P.board(tex); fans['cpu'] = P.cpu(); P.ram(0, 'ram'); fans['gpu'] = P.gpu(); P.riser(); P.nvme(0, 'nvme'); P.ssd(); P.hdd(); [P.cable(n) for n in P.CABLES]
P.coll('floor'); bpy.ops.mesh.primitive_plane_add(size=300, location=(10, -8, -.31)); P.add(bpy.context.object, P.M('white'))
C = bpy.data.collections; meta = {}
def scr(x, y, z): return (W/2+(x-y)*.70710678*K, H/2+((x+y)*.40824829-z*.81649658)*K)
def border(box):  # x0,y0,z0,x1,y1,z1 → рамка на екрані
    x0, y0, z0, x1, y1, z1 = box; p = [scr(x, y, z) for x in (x0, x1) for y in (y0, y1) for z in (z0, z1)]
    return [int(min(q[0] for q in p))-6, int(min(q[1] for q in p))-6, int(max(q[0] for q in p))+7, int(max(q[1] for q in p))+7]
def show(cam, light=()):  # cam — видно камері; light — лише впливає на світло
    for c in C:
        for o in c.objects:
            v = c.name in cam or c.name in light; o.hide_render = not v; o.visible_camera = c.name in cam
if what in ('shadow', 'satash', 'lapsh'):  # тіні беремо на чистій плиті, щоб дрібниці на платі не лишали слідів
    for o in list(C[BASE[0]].objects):
        if not o.name.startswith('p'): bpy.data.objects.remove(o)
        elif any(m.name.startswith('pcb_') for m in o.data.materials): o.data.materials.clear(); o.data.materials.append(P.M('white'))
def shot(name, b, n=64):
    if what == 'lapsh': name = 'lap/'+name
    r = s.render; r.use_border = r.use_crop_to_border = True; r.border_min_x, r.border_max_x = b[0]/W, b[2]/W; r.border_min_y, r.border_max_y = 1-b[3]/H, 1-b[1]/H
    S.shoot(f'{out}/{name}.png', n); meta[name] = [b[0]-W/2, b[1]-H/2, b[2]-b[0], b[3]-b[1]]
BOX = dict(board=(-.4, -.2, -.35, 20.6, 17.1, 2.4), cpu=(3.6, 2.1, .3, 11.3, 8.9, 4.6), ram=(12.3, 1.2, .3, 13.1, 9, 3.3), gpu=(.3, 10.1, .3, 15.7, 16.7, 3), riser=(2.6, 14.5, -.2, 11.4, 18.8, 1.2), nvme=(16, 10.3, .2, 17.7, 15.7, .7), ssd=(20, 1.9, -.1, 26.9, 8.9, .8), hdd=(20, 1.3, -.1, 28.6, 10.4, 1.6))
LBOX = dict(lap=(-.3, -.4, -.4, 22.4, 15.3, 1), lid=(-.3, -3.6, .2, 22.4, .7, 12.2), lcool=(.9, .4, .3, 21.2, 5.5, 1.4), lram=(4.4, 6.7, .3, 11.6, 9.5, .9), lnvme=(14.6, 7.2, .3, 20.3, 9, .9), lbat=(1, 9.4, 0, 21, 14.4, .9), ccpu=(-.1, -.1, -.1, 4.1, 4.1, .7), cgpu=(-.1, -.1, -.1, 4.1, 4.1, .7))
def lit(k, col, e):
    p = bpy.data.materials[k].node_tree.nodes['Principled BSDF']; p.inputs['Emission Color'].default_value = P.hexc(col); p.inputs['Emission Strength'].default_value = e; p.inputs['Base Color'].default_value = P.hexc(col if e else 'eafcff')
if what == 'base':
    for k in BOX: show([k], ['floor'] if k == 'board' else ['board', 'floor']); shot(k, border(BOX[k]), 128)
    for k, m, c in (('cpu', 'ring', 'ffae52' if theme == 'night' else 'ff6d12'), ('ram', 'ram_on', '3fe0ff'), ('gpu', 'bar', 'ffae52' if theme == 'night' else 'ffc21a')): lit(m, c, 3.2 if theme == 'night' else 1.3); show([k], ['board', 'floor']); shot(k+'_on', border(BOX[k]), 96); lit(m, c, 0)
if what == 'sata':  # лише диски з кабелями
    for k in ('ssd', 'hdd'): show([k], ['board', 'floor']); shot(k, border(BOX[k]), 128)
    for k, (y, i) in P.CABLES.items(): show([k], ['board', 'floor']); shot(k, border((20, min(y, P.PORT[i])-.5, -.1, 22.6, max(y, P.PORT[i])+.5, .6)), 128)
if what in ('shadow', 'satash'):
    s.render.resolution_percentage = 50
    big = border((-6, -6, -.35, 33, 32, 3)); s.cycles.samples = 96
    show(['floor']); shot('_floor', big, 96); show(['floor', 'board']); shot('_plate', big, 96)
    if what == 'shadow': show(['floor'], ['board']); shot('_sh_board', big, 128)
    for k in ('ssd', 'hdd', *P.CABLES) if what == 'satash' else ('cpu', 'ram', 'gpu', 'nvme', 'ssd', 'hdd', *P.CABLES):
        for up in (0,) if k in P.CABLES else (0, LIFT):
            obs = [o for o in C[k].objects if not o.parent]
            for o in obs: o.location.z += up
            show(['floor', 'board'], [k]); shot(f'_sh_{k}{"_up" if up else ""}', big, 128)
            for o in obs: o.location.z -= up
    for o in C['gpu'].objects if what == 'shadow' else ():
        if not o.parent: o.location.y -= 7.6
    if what == 'shadow': show(['floor', 'board'], ['gpu', 'riser']); shot('_sh_gpu2', big, 128)
if what in ('fancpu', 'fangpu', 'lapfan'):
    k = 'lap' if LAP else what[3:]; f = fans[k][0 if LAP else min(1, len(fans[k])-1)]; o = f.location; r, top = {'cpu': (3.1, 4.4), 'gpu': (2.12, 2.69), 'lap': (1.67, 1.1)}[k]; STEP = 360/26/8 if LAP else 5; b = border((o.x-r, -o.y-r, top, o.x+r, -o.y+r, top)); s.frame_start, s.frame_end = 0, 2; show(['lcool' if LAP else k], BASE+['floor'])
    c = [scr(o.x, -o.y, top)[0]-W/2, scr(o.x, -o.y, top)[1]-H/2, 3.03*K if k == 'cpu' else r*K]; meta['_mask_'+k] = c
    for blur in (0, 1):
        s.render.use_motion_blur = bool(blur); s.render.motion_blur_shutter = 1
        for i in range(8):
            for q in fans[k]:
                q.animation_data_clear(); a = math.radians(i*STEP); q.rotation_euler.z = a
                if blur:
                    q.rotation_euler.z = a-math.radians(STEP*3); q.keyframe_insert('rotation_euler', index=2, frame=0); q.rotation_euler.z = a+math.radians(STEP*3); q.keyframe_insert('rotation_euler', index=2, frame=2)
            if blur:
                s.frame_set(1); s.render.motion_blur_shutter = 2
            shot(f'fan_{k}_{"b" if blur else "s"}{i}', b, 64)
if what == 'hdd':
    b = border((22.2, 1.4, 1.2, 28.4, 9.0, 1.2)); arm = [o for o in C['hdd'].objects if o.name.startswith('arm')][0]; pv = Vector((22.2+3.1+2.35, -(1.4+3.2+2.35), 0)); show(['hdd'], ['board', 'floor']); base = arm.matrix_world.copy()
    for i, a in enumerate((0, 7, 14)): arm.matrix_world = Matrix.Translation(pv) @ Matrix.Rotation(math.radians(-a), 4, 'Z') @ Matrix.Translation(-pv) @ base; shot(f'hdd_arm{i}', b, 96)
if what == 'lap':
    for k in LBOX: show([k], [] if k[1:] in ('cpu', 'gpu') else BASE+['floor']); shot(k, border(LBOX[k]), 112)
    n = theme == 'night'
    for k, m, c in (('lcool', 'ring', 'ffae52' if n else 'ff6d12'), ('lram', 'ram_on', '3fe0ff'), ('lbat', 'bar', '4be39a')): lit(m, c, 3.2 if n else 1.3); show([k], BASE+['floor']); shot(k+'_on', border(LBOX[k]), 96); lit(m, c, 0)
if what == 'lapsh':
    s.render.resolution_percentage = 50; big = border((-5, -4, -.35, 30, 24, 3)); show(['floor']); shot('_floor', big, 96); show(['floor'], BASE); shot('_sh_lap', big, 128); show(['floor', 'lap'], ['lid']); shot('_plate', big, 96)
    for k in ('lcool', 'lram', 'lnvme', 'lbat'):
        for up in (0, 3):
            obs = [o for o in C[k].objects if not o.parent]
            for o in obs: o.location.z += up
            show(['floor', 'lap'], ['lid', k]); shot(f'_sh_{k}{"_up" if up else ""}', big, 128)
            for o in obs: o.location.z -= up
if what in ('mask', 'lapmask'):  # де видно саму плату: біле — плата, чорне — усе, що на ній стоїть
    def flat(n, v): m = bpy.data.materials.new(n); m.use_nodes = True; q = m.node_tree.nodes['Principled BSDF']; q.inputs['Base Color'].default_value = (0, 0, 0, 1); q.inputs['Emission Color'].default_value = (v, v, v, 1); q.inputs['Emission Strength'].default_value = 1; q.inputs['Specular IOR Level'].default_value = 0; return m
    W1, B1 = flat('w1', 1), flat('b1', 0); s.view_settings.view_transform = 'Raw'
    for o in C[BASE[0]].objects:
        ms = o.data.materials; top = any(m and m.name.startswith('pcb_') for m in ms); ms.clear(); ms.append(W1 if top else B1)
    show([BASE[0]]); shot('_mask_'+BASE[0], border((LBOX if LAP else BOX)[BASE[0]]), 16)
meta = {k.replace('lap/', '') if what == 'lapsh' else k: v for k, v in meta.items()}; json.dump(meta, open(f'{out}/{what}.json', 'w')); print('DONE', what, theme, round(time.time()-T0))
