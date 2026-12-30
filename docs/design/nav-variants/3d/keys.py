# Клавіші бокової панелі, вигляд спереду: blender -b --factory-startup -P keys.py -- <вихід> <назви через кому> <якість>
# 1 одиниця = 4 px вікна. Знаки на клавішах малює сторінка.
import sys, os; sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), '../../ui-variants/3d')); sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), '../../knob-variants/3d'))
out, want, q = sys.argv[-3:]; sys.argv[-2] = 'glass'   # devices.py сам нічого не рендерить
import devices as D, parts as P, bmesh, bpy
from parts import box, plate, rrect, screw, M, add
D.out, D.q = out, int(q); os.makedirs(out, exist_ok=True)
D.NEW.update(capk=('1c2129', 0, .46, .12, 0, 0, .05), capw=('dfe4ea', 0, .42, .15, 0, 0, .03), plk=('2c343f', .55, .38, .2, 0, 0, .03), plw=('c3cad3', .6, .36, .2, 0, 0, .03), pit=('0b0e13', 0, .7), pitw=('6f7884', 0, .7))
def cap(name, m, down):
    s = D.fresh(); z = -1.5 if down else 0
    bpy.ops.mesh.primitive_cube_add(size=1); o = bpy.context.object; o.scale = (10.8, 10.8, 3.4); o.location = (0, 0, z+1.7); bpy.ops.object.transform_apply(location=False, rotation=False, scale=True)
    for v in o.data.vertices:
        if v.co.z > 0: v.co.x *= .8; v.co.y = v.co.y*.8+.25
    P.finish(add(o, M(m)), .85, 6); D.shot(s, name, 14, 14, 16)
def base(name, m, pit):
    s = D.fresh(); plate(rrect(-8, -87.5, 16, 175, 4), -4, 2.4, M(m), (), .35); plate(rrect(-6.5, -83, 13, 166, 2.4), -1.58, .06, M(pit), (), .01)
    [screw(x, y, -1.62, .3) for x in (0,) for y in (-85.2, 85.2)]; D.shot(s, name, 18, 177, 10)
T = dict(capk=lambda: cap('capk', 'capk', 0), capkd=lambda: cap('capkd', 'capk', 1), capw=lambda: cap('capw', 'capw', 0), capwd=lambda: cap('capwd', 'capw', 1), basek=lambda: base('basek', 'plk', 'pit'), basew=lambda: base('basew', 'plw', 'pitw'))
for n in want.split(','): T[n]()
