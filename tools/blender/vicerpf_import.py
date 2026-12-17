# vicerpf for Blender: File > Import > GTA VI model (vicerpf). It runs vicerpf.exe on your game folder to convert
# one model (a vehicle with its wheels and paint, a prop, a ped part) to glTF, then imports that file.
#
# Install: Edit > Preferences > Add-ons > Install from Disk, pick this file, and set vicerpf.exe and the game folder
# in its preferences (or leave vicerpf.exe empty when it is on PATH).
#
# Headless (what tools/blender/test_import.py does):
#   blender -b --factory-startup --python-expr "import vicerpf_import as v; v.register()" ...
bl_info = {
    "name": "vicerpf: import GTA VI models",
    "author": "vicerpf",
    "version": (0, 1, 0),
    "blender": (4, 2, 0),
    "location": "File > Import > GTA VI model (vicerpf)",
    "description": "Converts a model of your GTA VI game folder with vicerpf and imports it",
    "category": "Import-Export",
}

import os
import shutil
import subprocess
import tempfile

import bpy


def convert(exe, game, entry, clip=""):
    """The .glb vicerpf writes for `entry` (a path inside the game folder), in a temporary folder."""
    out = tempfile.mkdtemp(prefix="vicerpf-")
    path = os.path.join(game, entry)
    cmd = [exe or "vicerpf", "convert", path, "-o", out]
    if clip:
        cmd += ["--clip", os.path.join(game, clip)]
    r = subprocess.run(cmd, capture_output=True, text=True)
    if r.returncode != 0:
        raise RuntimeError((r.stderr or r.stdout).strip() or "vicerpf failed")
    for root, _, files in os.walk(out):
        for f in files:
            if f.endswith(".glb"):
                return os.path.join(root, f), out
    raise RuntimeError(f"vicerpf wrote no model for {entry}")


class VicerpfPrefs(bpy.types.AddonPreferences):
    bl_idname = __name__
    exe: bpy.props.StringProperty(name="vicerpf.exe", subtype="FILE_PATH", description="Empty: vicerpf on PATH")
    game: bpy.props.StringProperty(name="Game folder", subtype="DIR_PATH", description="The folder with game_scarlett_master.exe")

    def draw(self, context):
        self.layout.prop(self, "exe")
        self.layout.prop(self, "game")


class IMPORT_OT_vicerpf(bpy.types.Operator):
    """Convert a GTA VI model with vicerpf and import it"""
    bl_idname = "import_scene.vicerpf"
    bl_label = "GTA VI model (vicerpf)"
    bl_options = {"REGISTER", "UNDO"}

    entry: bpy.props.StringProperty(name="Model", description="Its path in the game folder, as vicerpf shows it",
                                    default="levels.rpf/levels/americas/vehicles/vehicles_cars_pickup.rpf/picador_hi.zft")
    clip: bpy.props.StringProperty(name="Clip", description="An animation clip (.zcd) to add, its path in the game folder (optional)")
    game: bpy.props.StringProperty(name="Game folder", subtype="DIR_PATH", description="Empty: the one in the add-on's preferences")
    exe: bpy.props.StringProperty(name="vicerpf.exe", subtype="FILE_PATH", description="Empty: the one in the add-on's preferences, else PATH")

    def execute(self, context):
        prefs = context.preferences.addons[__name__].preferences if __name__ in context.preferences.addons else None
        game = self.game or (prefs.game if prefs else "")
        exe = self.exe or (prefs.exe if prefs else "") or shutil.which("vicerpf") or ""
        if not game:
            self.report({"ERROR"}, "Set the game folder (the add-on's preferences)")
            return {"CANCELLED"}
        try:
            glb, tmp = convert(exe, game, self.entry, self.clip)
        except Exception as e:
            self.report({"ERROR"}, str(e))
            return {"CANCELLED"}
        try:
            bpy.ops.import_scene.gltf(filepath=glb)
        finally:
            shutil.rmtree(tmp, ignore_errors=True)
        self.report({"INFO"}, f"Imported {self.entry}")
        return {"FINISHED"}

    def invoke(self, context, event):
        return context.window_manager.invoke_props_dialog(self, width=600)


def menu(self, context):
    self.layout.operator(IMPORT_OT_vicerpf.bl_idname, text="GTA VI model (vicerpf)")


def register():
    bpy.utils.register_class(VicerpfPrefs)
    bpy.utils.register_class(IMPORT_OT_vicerpf)
    bpy.types.TOPBAR_MT_file_import.append(menu)


def unregister():
    bpy.types.TOPBAR_MT_file_import.remove(menu)
    bpy.utils.unregister_class(IMPORT_OT_vicerpf)
    bpy.utils.unregister_class(VicerpfPrefs)
