# Models

How to change the shape of a prop, a car or a ped in Blender and put it back in the game.

Type the commands on this page in the vicerpf folder. [Open a command line](install-from-a-command-line.md#open-a-command-line) shows how.

## Get a model out

This one is a road sign:

```bat
vicerpf convert "D:\Games\GTA6\levels.rpf\levels\americas\props\signs\am_signs_general.rpf\mint_sign_biohazard_01a.zdr" -o mymod
```

It writes `mint_sign_biohazard_01a.zdr.glb`, in the same folders as in the game. Models end in `.zdr`, `.zdd` or `.zft`. You get the version with the most detail, with its colour and normal textures.

- **Cars** come with their wheels and the first colour from the game's files. The wheels are models of their own, so changes to them don't go back in with the car.
- **Peds** are made of many parts. [A whole ped](#a-whole-ped) puts them together.

## Edit it in Blender

1. Open Blender and click **File**, **Import**, **glTF 2.0**. Pick the `.glb`.
2. Change the shape. You can move, scale and sculpt it, and change its UVs.
3. Click **File**, **Export**, **glTF 2.0**. Save it as a glTF Binary under the same name in the same folder.
4. [Install the folder](how-a-mod-is-laid-out.md#build-and-install-it).

Keep the same triangles in the same order. So don't use loop cuts, extrude, delete or merge. Don't add or remove a mesh, a material or a bone, and don't move the bones. vicerpf refuses a model like that and says what's wrong.

To change its textures, use the PNG files from [Textures](textures.md). The pictures inside the `.glb` don't go back in.

## Use a new shape

`vicerpf fit` puts your own model in the place of one in the game. The game's model is the donor. It needs at least as many triangles as yours, so pick one with plenty.

```bat
vicerpf convert "D:\Games\GTA6\levels.rpf\levels\americas\props\roadside\am_billboards.rpf\prefab_am_billboard_l_18a.zdr" -o donor
mkdir mymod\levels.rpf\levels\americas\props\roadside\am_billboards.rpf
vicerpf fit donor\levels.rpf\levels\americas\props\roadside\am_billboards.rpf\prefab_am_billboard_l_18a.zdr.glb my-model.obj -o mymod\levels.rpf\levels\americas\props\roadside\am_billboards.rpf\prefab_am_billboard_l_18a.zdr.glb
```

| Command | What it does |
|---|---|
| `vicerpf fit` | Writes a `.glb` that has your model's shape and goes back in as the donor. Your model can be a `.glb` or an `.obj`. The folder you write to has to be there already. |

It says how many triangles it placed and how many the donor could give. This billboard can give 356.

Since 0.16.0, `fit` stops when the file at `-o` is there already. To try again with a changed model, add `--overwrite`.

- An `.obj` is read with Y pointing up, the way Blender writes it.
- You still bump into the donor's shape, because its collision stays.
- From far away you see the donor's own low-detail versions.
- A model with holes or hollows can show a folded triangle.

To keep the game's prop and add yours next to it under a new name, see [Add a new prop](new-prop.md).

## A whole ped

`--join` puts the parts of a ped in one file, on one skeleton. Give it once for each part. `*` stands for any text.

```bat
vicerpf convert "D:\Games\GTA6\packs.rpf\packs\base\models\metapeds_t.rpf" -o ped --join "tshirtcrewneck_fr1_001_slim_cc_un_short_full+hi.zdd" --skeleton "D:\Games\GTA6\packs.rpf\packs\base\models\metaped_fragments.rpf\ambient_femalebody.zft"
```

Clothes often come out grey or in another colour, because the game colours them while it runs. This file is for looking at and for [animations](animations.md). To change a part, convert that part alone.

## Import without the command line

The Blender add-on in `tools/blender/vicerpf_import.py` finds and imports models for you. It needs Blender 4.2 or newer.

1. Download the file from vicerpf's GitHub page.
2. In Blender, click **Edit**, **Preferences**, **Add-ons**, then **Install from Disk** in the menu at the top right. Pick the file.
3. In the add-on's settings, set the path to `vicerpf.exe` and your game folder.
4. Click **File**, **Import**, **GTA VI model (vicerpf)**.

## Limits

- Bone weights, tangents, vertex colours and extra UV sets stay as they were. If you change the UVs of a part with a normal map, its light can look wrong.
- The low-detail versions and a car's collision don't change.
- A part you pull far out can disappear early at the edge of the screen.
