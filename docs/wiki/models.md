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

Don't add or remove a mesh, a material or a bone, and don't move the bones. vicerpf refuses a model like that and says what's wrong.

- **Props (`.zdr`):** since 0.19.0, a mesh can have any triangles you like. So you can use loop cuts, extrude, delete and merge, or [put in another model](#use-a-new-shape). In the game on larp, two props with a new shape, a ring and a letter F, were seen from both sides and from 68 and 75 m. They stood right, with light and their own picture on them.
- **Ped parts (`.zdd`), such as clothes and hair:** since 0.20.0, the same goes for these. [Put in your own](#use-your-own-clothes-or-hair). A T-shirt with a new shape was seen in the game, from near.
- **Hats (`.zdd`):** keep the same triangles for now, as with cars. vicerpf refuses nearly all hats with other ones.
- **Cars (`.zft`):** keep the same triangles in the same order. So don't use loop cuts, extrude, delete or merge. In 0.19.1 and older that goes for ped parts too, and in 0.18.0 and older for props.

To change its textures, use the PNG files from [Textures](textures.md). The pictures inside the `.glb` don't go back in.

## Use a new shape

Since 0.19.0, a prop (`.zdr`) takes your own model as it is, with any number of triangles up to the limits below.

1. [Get the prop out](#get-a-model-out) and import its `.glb` in Blender.
2. Import your own model too, and put it where the prop is.
3. Give your model the material of the prop's mesh. Its name starts with `drawable0_shader`.
4. Delete the prop's mesh and keep yours. A prop with more than one mesh needs one for each: leave the others as they are, or replace them the same way.
5. Export it under the same name in the same folder. [Install the folder](how-a-mod-is-laid-out.md#build-and-install-it).

`mod pack` says how many triangles went in, and how many the game's own mesh had.

- A mesh can have up to 65,536 vertices and 65,535 triangles, and reach up to 127 m from the model's origin each way.
- Your model gets the prop's texture, laid out by your model's UVs. To change the picture, see [Textures](textures.md).
- The lower levels of detail in the same file get a simpler version of your model, with no more triangles than the game's own. `mod pack` names a level that can't take it. That one stays the game's own.
- You still bump into the old shape, because the prop's collision stays.
- The game also keeps the old prop's size for working out what's on the screen. So a shape that's much bigger can vanish when the middle of it is off the screen. We haven't tried that in the game yet.
- A prop with bones doesn't take a new shape.
- In the game on larp, two props with a new shape, a ring and a letter F, were seen from both sides and from 68 and 75 m. They stood right, with light and their own picture on them.

### Use your own clothes or hair

Since 0.20.0, a ped part (`.zdd`) takes your own model too. Do the same steps, with these differences.

- **Weights:** they say which bones each vertex follows. Parent your model to the part's armature and give it weights for the bones that are there. In Blender, **Data Transfer** copies them from the game's mesh to yours. Do that before you delete the game's mesh.
- **No weights:** a vertex without weights gets those the game's model has at the closest place. Meshes of one part that meet get the same ones there. That is a guess, and `mod pack` says for how many vertices it guessed. Look at how it bends in the game. Give all meshes that meet weights, or none of them.
- **Bones:** your model can only follow bones the game's part follows. A weight for another bone doesn't count.
- **Three files:** most parts have a `+hi` and a `+lo` file next to them, for near and far. Change those too, or the game's shape comes back at another distance.
- **Hats:** nearly all of them have to keep their triangles for now. We tried a beanie with a new shape in the game, and the forehead came through it. We don't know why yet. `mod pack` refuses any part that follows the bones of a hat band: nearly all hats, and some helmets and bandanas. Three hats don't have those bones and still take a new shape: `hatbeanie_mk1_000_regular_ws00`, `hatcapcasual_mk1_000_regular_ws00` and `hatcapcasual_mi1_005_regular_ws01`. We haven't tried one of those in the game yet.
- **Heads:** 201 of the game's heads have to keep their triangles. Each of their vertices also says how the face moves, and a new one can't. `mod pack` tells you when it's one of those. The other heads take your model, but the game keeps a face shape made for the old one, so the face can look wrong.
- **Other numbers beside the bones:** some parts have them in the game's file, and we don't know what they do. Your vertices don't have them. `mod pack` says when that's so, so look at the part in the game.
- **Limits:** the same as for a prop, and texture coordinates have to lie between -4 and 4.

In the game on larp, a T-shirt with a new shape was seen from near, once without weights and once with weights from Blender. Its seams stayed closed with the arms down, up and turned. Hair and the `+lo` file from far away we haven't checked in the game yet.

### Use fit

`vicerpf fit` does it without Blender, and it's the way in 0.18.0 and older. It puts your own model in the place of one in the game. The game's model is the donor. It needs at least as many triangles as yours, so pick one with plenty.

```bat
vicerpf convert "D:\Games\GTA6\levels.rpf\levels\americas\props\roadside\am_billboards.rpf\prefab_am_billboard_l_18a.zdr" -o donor
mkdir mymod\levels.rpf\levels\americas\props\roadside\am_billboards.rpf
vicerpf fit donor\levels.rpf\levels\americas\props\roadside\am_billboards.rpf\prefab_am_billboard_l_18a.zdr.glb my-model.obj -o mymod\levels.rpf\levels\americas\props\roadside\am_billboards.rpf\prefab_am_billboard_l_18a.zdr.glb
```

| Command | What it does |
|---|---|
| `vicerpf fit` | Writes a `.glb` that has your model's shape and goes back in as the donor. Your model can be a `.glb` or an `.obj`. Since 0.17.1, it makes the folder you write to. Before that, the folder has to be there already. |

It says how many triangles it placed and how many the donor could give. This billboard can give 356.

Since 0.16.0, `fit` stops when the file at `-o` is there already. To try again with a changed model, add `--overwrite`.

- You still bump into the donor's shape, because its collision stays.
- Since 0.17.1, your model goes into the lower levels of detail in the same file too, simpler where there's room for fewer triangles. `mod pack` names a level that can't take it. That one stays the donor's. We haven't tried this in the game yet.
- In 0.17.0 and older you see the donor's own low-detail versions from farther away.
- A model with holes or hollows can show a folded triangle.
- Does `fit` refuse your `.obj` with `index 8 is out of range`, or another number? Get 0.17.1 or newer. Some Windows programs put an invisible mark at the start of the file, and older versions can't read that.

## From farther away

The game shows a simpler version of a model when you're farther away. Some of those are in the same file, and some are files of their own.

- **In the same file:** since 0.17.1, they follow your edit by themselves. `mod check` and `mod pack` name a level that can't follow. That one stays the game's own. We haven't tried this in the game yet. In 0.17.0 and older none of them change.
- **In other files:** you have to edit each one. A car part is three files, `x_hi`, `x_mid` and `x`. If you change only `x_hi`, the other two keep the game's shape. Since 0.17.1, `mod check` and `mod pack` tell you which ones in that archive your mod leaves out.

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

- Bone weights, tangents and vertex colours stay as they were. In a mesh with other triangles, the tangents are made from your UVs, and each vertex gets the colours of the closest old one. Every UV set the part has goes back in: keep all of its UV maps in their order, or only the first. If you change the UVs of a part with a normal map, its light can look wrong.
- A car's collision doesn't change. For the low-detail versions, see [From farther away](#from-farther-away).
- A part you pull far out can disappear early at the edge of the screen.
