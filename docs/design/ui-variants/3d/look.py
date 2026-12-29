# Пробний кадр ноутбука цілком
import sys, os; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import setup as S, parts as P, bpy
out, night = sys.argv[-2], sys.argv[-1] == 'night'; tex = os.path.dirname(out)
S.reset(); S.light(night); P.lap(tex); P.lid(tex, night); P.lcool(); P.lram(); P.lnvme(); P.lbat()
P.coll('floor'); bpy.ops.mesh.primitive_plane_add(size=300, location=(10, -8, -.32)); f = P.add(bpy.context.object, P.M('white')); f.is_shadow_catcher = True
S.cam(9, 5.5, 3, 34, 1500, 1200); S.shoot(out, 64)
