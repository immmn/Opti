# Порівняння кулерів у русі: blender -b -P cooler.py -- <тека> <tower|aio> <перший кадр> <крок>
# Кадри по колу: деталь стоїть, підіймається, тримається вгорі, опускається; вентилятори крутяться весь час.
import sys, os, math; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import setup as S, parts as P, bpy
out, kind, first, step = sys.argv[-4:]; os.makedirs(out, exist_ok=True)
s = S.reset(); s.render.use_persistent_data = True; S.light(); s.render.film_transparent = False; S.cam(9.5, 7.5, 2.2, 32, 1000, 800)
P.board('D:/opti-3d/out'); fans = getattr(P, kind)(); [P.ram(i) for i in (1, 3)]; big = P.gpu(); P.nvme(0, 'n0')
P.coll('floor'); bpy.ops.mesh.primitive_plane_add(size=300, location=(10, -8, -.31)); P.add(bpy.context.object, P.M('white'))
q = bpy.data.materials['ring'].node_tree.nodes['Principled BSDF']; q.inputs['Emission Color'].default_value = q.inputs['Base Color'].default_value = P.hexc('ff6d12'); q.inputs['Emission Strength'].default_value = 1.3
parts = [o for o in bpy.data.collections['cpu'].objects if not o.parent]; low = [o.location.z for o in parts]; spin = [(f, f.matrix_basis.copy()) for f in fans+big]
from mathutils import Matrix
# Лопаті повторюють себе кожні 8 кадрів, тож стояння внизу й угорі — по 8 кадрів по колу: 0–7 унизу, 8–23 вгору, 24–31 угорі, 32–47 униз.
N, UP, MOVE = 48, 3.4, 16
def ease(t): return t*t*t*(t*(t*6-15)+10)
def lift(n): return 0 if n < 8 else UP*ease((n-7)/MOVE) if n < 24 else UP if n < 32 else UP*(1-ease((n-31)/MOVE))
for n in range(int(first), N, int(step)):
    up = lift(n)
    for o, z in zip(parts, low): o.location.z = z+up
    bpy.context.view_layer.update()
    for f, m in spin:
        rise = Matrix.Translation((0, 0, up)) if f in parts else Matrix(); f.matrix_basis = rise @ m @ Matrix.Rotation(-math.radians(n%8*5), 4, 'Z')
    if kind == 'aio':
        c = bpy.data.collections.get('tubes')
        if c:
            for o in list(c.objects): bpy.data.curves.remove(o.data)
            bpy.data.collections.remove(c)
        P.aio_tubes(up)
    S.shoot(f'{out}/{n:04}.png', 28)
