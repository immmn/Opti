# Як деталі виймаються: blender -b --factory-startup -P take.py -- <тека> <тека кадрів ока> <деталі через кому> <кадри: усі|числа через кому> <якість> <ширина>
# Для кожної деталі 60 кадрів: 0–27 відкручується й підіймається, 28–31 угорі, 32–59 назад.
import sys, os, math; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import setup as S, parts as P, real as Q, bpy
from mathutils import Matrix
out, eye, names, want, samples, wide = sys.argv[-6:]; os.makedirs(out, exist_ok=True); W = int(wide)
s = S.reset(); s.render.use_persistent_data = True; S.light(); s.render.film_transparent = False
def take(name, make):
    before = set(bpy.data.collections); b = set(); fans = make(); made = [c for c in bpy.data.collections if c not in before and c.name == name]; P.COL = made[0]; Q.group(name, b); return fans or []
Q.board('D:/opti-3d/out'); rad = Q.radiator(); take('cpu', Q.pump); Q.rails(); [take(f'ram{i}', lambda i=i: Q.ram(i)) for i in (1, 3)]
gpu = take('gpu', Q.gpu); Q.post(); [take(f'n{i}', lambda i=i: Q.nvme(i, f'n{i}')) for i in (0, 1)]; take('ssd', Q.ssd); take('hdd', Q.hdd)
for o in bpy.data.collections['hdd'].objects:
    if not o.parent: o.location.y -= 7.8
P.COL = bpy.data.collections['hdd']; Q.group('hdd', set()); P.cable('cab_ssd'); P.cable('cab2_hdd')
P.coll('floor'); bpy.ops.mesh.primitive_plane_add(size=300, location=(10, -8, -.31)); P.add(bpy.context.object, P.M('white'))
art = bpy.data.materials['screen'].node_tree.nodes['art']; bpy.context.view_layer.update(); spin = [(f, f.matrix_basis.copy()) for f in rad]
CAM = dict(cpu=(7.6, 4.6, 2.6, 23), ram=(12.6, 5.6, 2.2, 19), gpu=(7.4, 12.2, 2.4, 25), nvme=(16.6, 13, 1, 15), ssd=(23, 8.5, 1.2, 24), hdd=(23, 9.5, 1.2, 24), all=(12.6, 8, 1.6, 39))
for part in names.split(','):
    [Q.pose(p, 0) for p in Q.RISE]
    x, y, z, w = CAM[part]; S.cam(x, y, z, w, W, int(W*.75))
    for n in range(60) if want == 'all' else map(int, want.split(',')):
        t = min(n/27, 1) if n < 32 else max(0, 1-(n-31)/28); up = Q.pose(part, t) if part != 'all' else 0
        for f, m in spin: f.matrix_basis = m @ Matrix.Rotation(-math.radians(n % 8*5), 4, 'Z')
        art.image = bpy.data.images.load(f'{eye}/{(n % 8):02}.png', check_existing=True); c = bpy.data.collections.get('tubes')
        if c:
            for o in list(c.objects): bpy.data.curves.remove(o.data)
            bpy.data.collections.remove(c)
        Q.tubes(up if part == 'cpu' else 0); S.shoot(f'{out}/{part}-{n:02}.png', int(samples))
