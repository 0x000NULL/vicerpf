# blender -b --factory-startup -P tools/blender/test_import.py -- <vicerpf.exe> <game folder> [model entry]
# Installs the add-on from this folder, imports a model with it (a vehicle by default) and says what came in.
import bpy, os, sys, json
here = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, here)
import vicerpf_import
args = sys.argv[sys.argv.index('--') + 1:]
exe, game = args[0], args[1]
entry = args[2] if len(args) > 2 else 'levels.rpf/levels/americas/vehicles/vehicles_cars_pickup.rpf/picador_hi.zft'
bpy.ops.wm.read_factory_settings(use_empty=True)
vicerpf_import.register()
r = bpy.ops.import_scene.vicerpf(entry=entry, game=game, exe=exe)
meshes = [o for o in bpy.data.objects if o.type == 'MESH']
names = sorted(o.name for o in meshes)
print('ADDONCHECK ' + json.dumps({'result': list(r), 'meshes': len(meshes), 'vertices': sum(len(o.data.vertices) for o in meshes),
                                   'materials': len(bpy.data.materials), 'images': len(bpy.data.images),
                                   'wheels': sum('wheel' in n.lower() for n in names), 'some': names[:6]}))
# with a 4th argument, a picture of what came in (Workbench, from the front left)
if len(args) > 3:
    from mathutils import Vector
    import math
    show = [o for o in meshes if not o.name.startswith('Icosphere')]
    for o in meshes:
        o.hide_render = o not in show
    dg = bpy.context.evaluated_depsgraph_get()
    pts = [o.evaluated_get(dg).matrix_world @ Vector(c) for o in show for c in o.bound_box]
    lo = Vector([min(p[i] for p in pts) for i in range(3)]); hi = Vector([max(p[i] for p in pts) for i in range(3)])
    sc = bpy.context.scene; sc.render.engine = 'BLENDER_WORKBENCH'; sc.render.resolution_x = 640; sc.render.resolution_y = 400
    sc.display.shading.light = 'STUDIO'; sc.display.shading.color_type = 'TEXTURE'
    cam = bpy.data.objects.new('cam', bpy.data.cameras.new('cam')); sc.collection.objects.link(cam); sc.camera = cam
    c, r = (lo + hi) / 2, (hi - lo).length
    cam.location = c + Vector((-0.8, -1.2, 0.5)).normalized() * r * 1.6
    cam.rotation_euler = (c - cam.location).to_track_quat('-Z', 'Y').to_euler()
    sc.render.filepath = args[3]; bpy.ops.render.render(write_still=True)
