# Ручка для четвертого варіанта, вигляд згори: blender -b --factory-startup -P knob.py -- <вихід.png>
import sys, os, math; sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), '../../ui-variants/3d'))
import setup as S, parts as P, bpy
from parts import cyl, M, R, add, coll
from mathutils import Vector
s = S.reset(); P.MATS.update(rim=('20262f', .4, .35, .3), cap=('c9d2de', 1, .26), grip=('3a4350', .8, .4)); coll('k')
cyl(0, 0, 0, 10, .5, M('rim'), .2, 256); cyl(0, 0, .4, 8.4, 2.4, M('grip'), .25, 256)
for i in range(96): a = i*math.tau/96; P.box(8.36*math.cos(a)-.11, 8.36*math.sin(a)-.11, .6, .22, .22, 2.0, M('grip'), .05, math.degrees(a))
o = cyl(0, 0, 2.6, 7.7, .9, M('cap'), .45, 256)
m = bpy.data.materials['cap']; n = m.node_tree.nodes; l = m.node_tree.links; p = n['Principled BSDF']; p.inputs['Anisotropic'].default_value = .85; t = n.new('ShaderNodeTangent'); t.direction_type = 'RADIAL'; t.axis = 'Z'; l.new(t.outputs[0], p.inputs['Tangent'])
w = bpy.data.worlds.new('w'); s.world = w; w.use_nodes = True; w.node_tree.nodes['Background'].inputs['Color'].default_value = P.hexc('dfeaf6'); w.node_tree.nodes['Background'].inputs['Strength'].default_value = .5
for loc, size, e in (((-24, 22, 26), 14, 9000), ((26, -18, 30), 10, 4200)):
    d = bpy.data.lights.new('a', 'AREA'); d.size = size; d.energy = e; q = bpy.data.objects.new('a', d); s.collection.objects.link(q); q.location = loc; q.rotation_euler = (-Vector(loc)).to_track_quat('-Z', 'Y').to_euler()
c = bpy.data.cameras.new('c'); c.type = 'ORTHO'; c.ortho_scale = 21; q = bpy.data.objects.new('c', c); s.collection.objects.link(q); q.location = (0, 0, 60); s.camera = q; s.render.resolution_x = s.render.resolution_y = 640
S.shoot(sys.argv[-1], 96)
