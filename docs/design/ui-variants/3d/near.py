# Крупний план помпи для екрана завантаження: blender -b --factory-startup -P near.py -- <тека> <якість> <пікселів на одиницю>
# Тло прозоре: під моделлю програма малює свій фон. Тінь на підлозі — окремо, як у layers.py.
# MAPS=1 — замість самого кадру проходи для карт кольору, вдвічі менші: світло кожної частини біле (_w) і сіре за місцем
# у переливі (_t), без світла (base), білий корпус (white), де чий корпус (body0, body1).
import sys, os, json; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import setup as S, parts as P, real as Q, water as A, bpy
out, samples, k = sys.argv[-3], int(sys.argv[-2]), float(sys.argv[-1]); os.makedirs(out, exist_ok=True)
MID, W, H = (7.625, 5.5, 2.7), 13, 8.72  # центр кадру — середина екрана помпи; розмір — одиниці сцени
s = S.reset(); s.render.use_persistent_data = True; S.light(); S.cam(*MID, W, round(W*k), round(H*k))
Q.board('D:/opti-3d/out'); Q.aio(); Q.rails(); [Q.ram(i) for i in (1, 3)]; Q.gpu(); Q.post(); Q.nvme(0, 'n0'); Q.nvme(1, 'n1'); A.tank(); A.hoses()
P.coll('floor'); bpy.ops.mesh.primitive_plane_add(size=300, location=(10, -8, -.31)); P.add(bpy.context.object, P.M('white'))
bpy.data.materials['screen'].node_tree.nodes['art'].image = bpy.data.images.new('black', 4, 4)
def show(model, floor):
    for c in bpy.data.collections:
        for o in c.objects: o.visible_camera = floor if c.name == 'floor' else model
PARTS = ('cooler', 'gpu', 'ram', 'board')
if os.environ.get('MAPS'):
    D = bpy.data; s.render.resolution_percentage = 50; s.view_settings.view_transform = 'Standard'; show(True, False)
    of = lambda c: 'gpu' if c.startswith('gpu') else 'ram' if c.startswith('ram') else 'board' if c in ('board', 'n0', 'n1') else 'cooler' if c in ('cpu', 'rad', 'tubes', 'tank') else None
    SHINE = ('cyan', 'mag', 'emblem', 'gpu_sweep', 'glow', 'flow0', 'flow1', 'water', 'surface', 'g_fan', 'd_fan', 'k_fan'); BODY = dict(cooler=('cool', 'cool2', 'frame'), gpu=('blk', 'blk2', 'metal'), ram=('blk', 'wht', 'pcbw'), board=('pcb_dark', 'blk', 'blk2', 'metal', 'edge'))
    lamps, body, seen = {p: [] for p in PARTS}, {p: [] for p in PARTS}, {}
    # Кожній частині — своя копія матеріалу
    for c in D.collections:
        for o in c.objects:
            for i, m in enumerate(getattr(o.data, 'materials', [])):
                p = of(c.name)
                if not m or not p: continue
                lit, own = m.name.startswith(SHINE), m.name in BODY[p]
                if not lit and not own: continue
                if (m.name, p) not in seen: q = m.copy(); seen[m.name, p] = q; (lamps if lit else body)[p].append(q)
                o.data.materials[i] = seen[m.name, p]
    STOPS = [P.hexc(h)[:3] for h in ('38e6ff', '3f8bff', '8a45ff', 'ff3cc0')]; STOPS = [[v/max(c) for v in c] for c in STOPS]
    def place(c): top = max(c) or 1; return min(range(4), key=lambda i: sum((c[k]/top-STOPS[i][k])**2 for k in range(3)))/3
    def spots(m):
        n = m.node_tree.nodes; r = [q for q in n if q.type == 'VALTORGB']; b = n['Principled BSDF'].inputs
        if r: return [(lambda v, e=e: setattr(e, 'color', (v, v, v, 1)), tuple(e.color[:3])) for e in r[0].color_ramp.elements]
        return [(lambda v, k=k: setattr(b[k], 'default_value', (v, v, v, 1)), tuple(b[k].default_value[:3])) for k in ('Base Color', 'Emission Color')]
    knobs = {p: [q for m in lamps[p] for q in spots(m)] for p in PARTS}
    def paint(p, how): [put(how(c)) for put, c in knobs[p]]
    for p in PARTS: paint(p, lambda c: 0)
    S.shoot(f'{out}/base.png', 64)
    for p in PARTS:
        paint(p, max); S.shoot(f'{out}/{p}_w.png', 64); paint(p, lambda c: max(c)*place(c)); S.shoot(f'{out}/{p}_t.png', 64); paint(p, lambda c: 0)
    def flat(m, **v):
        t = m.node_tree; b = t.nodes['Principled BSDF'].inputs
        for l in [l for l in t.links if l.to_node == t.nodes['Principled BSDF'] and l.to_socket.name == 'Base Color']: t.links.remove(l)
        for k, q in v.items(): b[k.replace('_', ' ')].default_value = q
    for p in PARTS: [flat(m, Base_Color=(.9, .9, .9, 1), Metallic=0, Roughness=.45) for m in body[p]]
    S.shoot(f'{out}/white.png', 64)
    s.view_settings.view_transform = 'Raw'; s.cycles.max_bounces = 0; s.cycles.use_denoising = False
    for m in D.materials:
        q = m.node_tree and m.node_tree.nodes.get('Principled BSDF')
        if q: q.inputs['Emission Strength'].default_value = 0
        for l in [l for l in m.node_tree.links if l.to_node == q and l.to_socket.name.startswith('Emission')] if q else (): m.node_tree.links.remove(l)
    for o in D.lights: o.energy = 0
    s.world.node_tree.nodes['Background'].inputs['Strength'].default_value = 0
    for n, colors in (('body0', dict(cooler=(1, 0, 0, 1), gpu=(0, 1, 0, 1), ram=(0, 0, 1, 1))), ('body1', dict(board=(1, 1, 1, 1)))):
        for p in PARTS: [flat(m, Emission_Color=colors.get(p, (0, 0, 0, 1)), Emission_Strength=1) for m in body[p]]
        S.shoot(f'{out}/{n}.png', 32)
    print('DONE', {p: [m.name for m in lamps[p]] for p in PARTS}); sys.exit()
show(True, False); S.shoot(f'{out}/near.png', samples)
s.render.resolution_percentage = 25; show(False, True); S.shoot(f'{out}/shade.png', 64)
for c in bpy.data.collections:
    for o in c.objects: o.hide_render = c.name != 'floor'
S.shoot(f'{out}/floor.png', 64); print('DONE')
