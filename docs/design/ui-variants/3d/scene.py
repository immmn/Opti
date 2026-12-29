# Плата зі справжніми деталями в русі: blender -b -P scene.py -- <тека> <тека з кадрами ока> <перший> <крок> <якість> <ширина>
# Кадри ті самі, що в cooler.py: 0–7 унизу, 8–23 вгору, 24–31 угорі, 32–47 униз.
import sys, os, math; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import setup as S, parts as P, real as Q, bpy
from mathutils import Matrix
out, eye, first, step, samples, wide = sys.argv[-6:]; os.makedirs(out, exist_ok=True)
s = S.reset(); s.render.use_persistent_data = True; S.light(); s.render.film_transparent = False; S.cam(9.8, 7.2, 2.3, 33, int(wide), int(int(wide)*.8))
Q.board('D:/opti-3d/out'); rad = Q.aio(); [Q.ram(i) for i in (1, 3)]; big = Q.gpu(); Q.nvme(0, 'n0'); Q.nvme(1, 'n1')
P.coll('floor'); bpy.ops.mesh.primitive_plane_add(size=300, location=(10, -8, -.31)); P.add(bpy.context.object, P.M('white'))
parts = [o for o in bpy.data.collections['cpu'].objects if not o.parent]; low = [o.matrix_basis.copy() for o in parts]; spin = [(f, f.matrix_basis.copy()) for f in rad+big]
art = bpy.data.materials['screen'].node_tree.nodes['art']
N, UP, MOVE = 48, 3.4, 16
def ease(t): return t*t*t*(t*(t*6-15)+10)
def lift(n): return 0 if n < 8 else UP*ease((n-7)/MOVE) if n < 24 else UP if n < 32 else UP*(1-ease((n-31)/MOVE))
for n in range(int(first), N, int(step)):
    up = lift(n)
    for o, m in zip(parts, low): o.matrix_basis = Matrix.Translation((0, 0, up)) @ m
    for f, m in spin: f.matrix_basis = m @ Matrix.Rotation(-math.radians(n % 8*5), 4, 'Z')
    art.image = bpy.data.images.load(f'{eye}/{n:02}.png', check_existing=True)
    c = bpy.data.collections.get('tubes')
    if c:
        for o in list(c.objects): bpy.data.curves.remove(o.data)
        bpy.data.collections.remove(c)
    Q.tubes(up); S.shoot(f'{out}/{n:04}.png', int(samples))
