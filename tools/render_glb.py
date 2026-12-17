# Renders every .glb in a folder to a PNG of the same name (vicerpf catalog weapons --glb makes them):
#   blender -b --factory-startup -P tools/render_glb.py -- <folder> [size]
# The model fills the frame side-on (looking along its thinnest axis, orthographic), lit by a sun and a grey sky, Cycles on the CPU
# with 4 threads (a game can run beside it).
import bpy, sys, os, math, mathutils
import numpy as np


def crop(path, size):
    # the picture cut to what is drawn (alpha), with a margin, square, `size` across
    im = bpy.data.images.load(path)
    w, h = im.size
    px = np.array(im.pixels[:], dtype=np.float32).reshape(h, w, 4)
    ys, xs = np.nonzero(px[:, :, 3] > 0.01)
    if len(xs) == 0:
        return
    x0, x1, y0, y1 = xs.min(), xs.max() + 1, ys.min(), ys.max() + 1
    if x0 == 0 or y0 == 0 or x1 == w or y1 == h:
        print('touches the edge:', path)
    side = int(max(x1 - x0, y1 - y0) * 1.1) + 2
    cx, cy = (x0 + x1) // 2, (y0 + y1) // 2
    out = np.zeros((side, side, 4), dtype=np.float32)
    sx0, sy0 = max(0, cx - side // 2), max(0, cy - side // 2)
    sx1, sy1 = min(w, sx0 + side), min(h, sy0 + side)
    ox, oy = (side - (sx1 - sx0)) // 2, (side - (sy1 - sy0)) // 2
    out[oy:oy + sy1 - sy0, ox:ox + sx1 - sx0] = px[sy0:sy1, sx0:sx1]
    img = bpy.data.images.new('crop', side, side, alpha=True)
    img.pixels[:] = out.ravel()
    img.scale(size, size)
    img.filepath_raw = path
    img.file_format = 'PNG'
    img.save()
    bpy.data.images.remove(im)
    bpy.data.images.remove(img)

args = sys.argv[sys.argv.index('--') + 1:]
folder, size = args[0], int(args[1]) if len(args) > 1 else 512
for name in sorted(f for f in os.listdir(folder) if f.endswith('.glb')):
    out = os.path.join(folder, name[:-4] + '.png')
    bpy.ops.wm.read_factory_settings(use_empty=True)
    bpy.ops.import_scene.gltf(filepath=os.path.join(folder, name))
    # the importer's Icosphere is the bones' display shape, not part of the model
    objs = [o for o in bpy.context.scene.objects if o.type == 'MESH' and not o.name.startswith('Icosphere')]
    for o in bpy.context.scene.objects:
        if o.type == 'MESH' and o not in objs:
            o.hide_render = True
    if not objs:
        print('no mesh:', name)
        continue
    # the posed vertices: a skinned mesh's bones move it after the import
    dg = bpy.context.evaluated_depsgraph_get()
    pts = [o.matrix_world @ v.co for o in objs for v in o.evaluated_get(dg).to_mesh().vertices]
    lo = mathutils.Vector([min(p[i] for p in pts) for i in range(3)])
    hi = mathutils.Vector([max(p[i] for p in pts) for i in range(3)])
    mid, ext = (lo + hi) / 2, hi - lo
    # look along the thinnest axis (a weapon side-on), orthographic, the frame fitted to the other two
    thin = min(range(3), key=lambda i: ext[i])
    look = mathutils.Vector([1.0 if i == thin else 0.0 for i in range(3)])
    cam = bpy.data.objects.new('cam', bpy.data.cameras.new('cam'))
    bpy.context.scene.collection.objects.link(cam)
    cam.data.type = 'ORTHO'
    # wide: a skinned model's bones can move and scale it past its vertices' bounds; the picture is cropped after
    cam.data.ortho_scale = max(ext[i] for i in range(3) if i != thin) * 8 or 0.8
    cam.location = mid - look * (ext.length + 1)
    up = mathutils.Vector((0, 0, 1)) if thin != 2 else mathutils.Vector((0, 1, 0))
    cam.rotation_euler = look.to_track_quat('-Z', 'Y' if thin == 2 else 'Z').to_euler()
    bpy.context.scene.camera = cam
    sun = bpy.data.objects.new('sun', bpy.data.lights.new('sun', 'SUN'))
    bpy.context.scene.collection.objects.link(sun)
    sun.data.energy = 3
    sun.rotation_euler = (math.radians(50), 0, math.radians(30))
    w = bpy.data.worlds.new('w')
    bpy.context.scene.world = w
    w.use_nodes = True
    w.node_tree.nodes['Background'].inputs[1].default_value = 0.6
    sc = bpy.context.scene
    sc.render.engine = 'CYCLES'
    sc.cycles.device = 'CPU'
    sc.cycles.samples = 16
    sc.render.threads_mode = 'FIXED'
    sc.render.threads = 4
    sc.render.film_transparent = True
    sc.render.resolution_x = sc.render.resolution_y = size * 3
    sc.render.filepath = out
    bpy.ops.render.render(write_still=True)
    crop(out, size)
    print('rendered', out)
