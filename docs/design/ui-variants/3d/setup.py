# Камера, світло, рендер. blender -b -P setup.py -- <тека> <режим> [аргументи]
import sys, os, math, bpy
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__))); import parts as P
from mathutils import Vector
def reset():
    bpy.ops.wm.read_factory_settings(use_empty=True); s = bpy.context.scene; s.render.engine = 'CYCLES'; c = bpy.context.preferences.addons['cycles'].preferences; c.compute_device_type = 'OPTIX'; c.get_devices()
    for d in c.devices: d.use = d.type == 'OPTIX'
    s.cycles.device = 'GPU'; s.cycles.use_denoising = True; s.cycles.denoiser = 'OPENIMAGEDENOISE'; s.render.film_transparent = True; s.view_settings.view_transform = 'Khronos PBR Neutral'; s.render.image_settings.file_format = 'PNG'; s.render.image_settings.color_mode = 'RGBA'; return s
def light(night=False):
    s = bpy.context.scene; w = bpy.data.worlds.new('w'); s.world = w; w.use_nodes = True; n = w.node_tree.nodes; l = w.node_tree.links; bg = n['Background']
    g = n.new('ShaderNodeTexGradient'); t = n.new('ShaderNodeTexCoord'); m = n.new('ShaderNodeMapping'); r = n.new('ShaderNodeValToRGB'); m.inputs['Rotation'].default_value = (0, math.radians(-90), 0); m.inputs['Location'].default_value = (.5, 0, 0); m.inputs['Scale'].default_value = (.5, .5, .5)
    l.new(t.outputs['Generated'], m.inputs['Vector']); l.new(m.outputs['Vector'], g.inputs['Vector']); l.new(g.outputs['Fac'], r.inputs['Fac']); l.new(r.outputs['Color'], bg.inputs['Color'])
    a, b = r.color_ramp.elements; a.color, b.color = (P.hexc('1b2c55'), P.hexc('5d86d8')) if night else (P.hexc('e6ecf6'), P.hexc('dcecfb')); bg.inputs['Strength'].default_value = .6 if night else .62
    def area(loc, size, e, col):
        d = bpy.data.lights.new('a', 'AREA'); d.size = size; d.energy = e; d.color = P.hexc(col)[:3]; o = bpy.data.objects.new('a', d); s.collection.objects.link(o); o.location = loc; o.rotation_euler = (Vector((10, -8, 1))-Vector(loc)).to_track_quat('-Z', 'Y').to_euler()
    k = .78 if night else 1
    area((-14, 6, 34), 12, 15000*k, 'd3e0ff' if night else 'fffdf8'); area((34, 10, 16), 14, 3600*k*(.6 if night else 1), 'ffc0a0' if night else 'd4e8ff'); area((4, -40, 12), 16, 3000*k, '6f9bff' if night else 'f3f1ff')
def cam(cx, cy, cz, width, px, py, pct=100):
    # (cx, cy, cz) у координатах сцени — центр кадру; width — ширина кадру в одиницях
    s = bpy.context.scene; d = bpy.data.cameras.new('c'); d.type = 'ORTHO'; d.ortho_scale = width; d.clip_end = 500; o = bpy.data.objects.new('c', d); s.collection.objects.link(o); s.camera = o
    v = Vector((1, -1, 1)).normalized(); o.location = Vector((cx, -cy, cz))+v*100; o.rotation_euler = v.to_track_quat('Z', 'Y').to_euler(); s.render.resolution_x = px; s.render.resolution_y = py; s.render.resolution_percentage = pct
def shoot(path, n=64):
    s = bpy.context.scene; s.cycles.samples = n; s.render.filepath = path; bpy.ops.render.render(write_still=True)
