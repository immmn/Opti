# Які деталі плати лежать на доріжках сигналів (кінці доріжок під гніздами — не рахуються)
# blender -b --factory-startup -P onlanes.py
import sys, math, os; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__))); import setup as S, parts as P, real as Q, lanes, bpy
S.reset(); Q.board('D:/opti-3d/out'); bpy.context.view_layer.update(); hits = {}
def inside(x, y, b): return b[0] < x < b[2] and b[1] < y < b[3]
for o in bpy.data.objects:
    if o.type != 'MESH' or not o.data.vertices or any(m and m.name.startswith('pcb') for m in o.data.materials): continue
    vs = [o.matrix_world @ v.co for v in o.data.vertices]
    if o.name.startswith('bits_'): groups = [vs[i:i+8] for i in range(0, len(vs), 8)]
    else: groups = [vs]
    for g in groups:
        b = (min(v.x for v in g), min(-v.y for v in g), max(v.x for v in g), max(-v.y for v in g)); z = min(v.z for v in g)
        if z > .25 or b[2]-b[0] > 15: continue
        for l in lanes.L['desk']:
            p = l['p']; tot = sum(math.dist(u, v) for u, v in zip(p, p[1:])); q = 0; n = 0; s = 0
            for u, v in zip(p, p[1:]):
                L = math.dist(u, v)
                for k in range(int(L/.05)):
                    t = k*.05/L; d = s+k*.05
                    if .7 < d < tot-.7 and inside(u[0]+(v[0]-u[0])*t, u[1]+(v[1]-u[1])*t, b): n += 1
                s += L
            if n > 1:
                key = (o.name.split('.')[0], o.data.materials[0].name if o.data.materials else '', *(round(c, 2) for c in b), round(z, 2)); hits.setdefault(key, set()).add(l['g'])
for k, v in sorted(hits.items(), key=str): print('HIT', k, v)
print('HITS', len(hits))
