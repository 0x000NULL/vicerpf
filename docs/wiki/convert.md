# Convert files

`convert` takes files out of the game and turns them into kinds you can open: PNG, XML, glTF, Ogg. The files you get are also what you edit for [a mod](how-a-mod-is-laid-out.md).

Type the commands on this page in the vicerpf folder. [Open a command line](install-from-a-command-line.md#open-a-command-line) shows how.

| Command | What it does |
|---|---|
| `vicerpf convert` | Converts one file, one texture or a whole archive. |

```bat
vicerpf convert "D:\Games\GTA6\data.rpf\data\lang\american_final.rpf\sfh_taxi.zldbmt" -o "D:\converted"
```

`-o` is the folder to write to. Without it that's `out` in the folder you're in. Add `-r` to also convert the archives inside an archive.

## What you get

| In the game | You get | Can it go back? |
|---|---|---|
| Text table | JSON | Yes, see [Text and languages](text-and-languages.md) |
| Data file | XML | Yes, see [Data files](data-files.md) |
| Texture dictionary or store | A PNG for each texture | Yes, see [Textures](textures.md) |
| Sound pack | Ogg Opus, or WAV | Yes, see [Sounds](sounds.md) |
| Model | glTF, `.glb` | In part, see [Models](models.md) |
| Clip | glTF with a model, `.glb` | See [Animations](animations.md) |
| Script | C text and `.asm` | No, see [Scripts](scripts.md) |
| Collision, `.zbn` | glTF, `.glb` | No |
| Where people can walk, `.znv` | glTF, `.glb`, and JSON | In part: the JSON, [since 0.17.0](#four-more-kinds-since-0170) |
| Height map, `.zhdat` | PNG | Yes, [after 0.19.1](#more-kinds-after-0191) |
| Shader file, `.fxdb` | JSON | No |

## More kinds, since 0.15.0

vicerpf can put these back into the game's files after you edit them. None of them has been tried in the game yet, so keep a copy of your mods folder.

| In the game | You get | What you can change |
|---|---|---|
| Menu, `.gfx` | `.swf`, for a Flash tool | The movie. Its pictures are in the `.ztd` with the same name. |
| Animation network, `.mrf` | JSON | Everything. It says which animations a person plays and how they blend. |
| Frame filter, `.zfd` | JSON | Everything. It says how much each bone counts in a blend. |
| Things that break, `.zft` | JSON, beside the model | What it takes to break a piece, its health, and how far a door turns or slides |
| Particle effects, `.zpt` | JSON | The numbers and textures. You can't add or take out effects. |
| Cutscene animations, `.zad` | JSON, and `.glb` with `--clip` | The `.glb`, see [Animations](animations.md) |

Put the edited file in your mod under the name `convert` gave it.

## Four more kinds, since 0.17.0

These go back in too. You can change what the table says, and add or take out what kind of ground a piece is. In the audio settings you can also add a list of names at the end of `groups`. You can't add or take out anything else. None of them has been tried in the game yet.

You can add items to the audio settings too. Since 0.19.0. Put them at the end of `items`: `{"name": "my_car", "like": "banshee"}` is a copy of `banshee` under a new name. It starts from the game's own `banshee`, so your changes to `banshee` in the same file aren't in `my_car`. The audio config can't have new items. In the game under larp, a new car took the new item with its own name, from a mod packed with `--loose`. Nobody has listened to it yet.

| In the game | You get | What you can change |
|---|---|---|
| Where people can walk, `.znv` | JSON. The `.glb` beside it is only to look at. | What kind of ground a piece is (road, pavement, indoors, plants and so on), how deep its water is, how much room there is at its edges, and the height and direction of a climb or drop. A link to the next cell stays as it is. |
| Motion matcher, `.zmmd` | JSON | How much each bone counts when the game picks the next clip. `flags` 0 takes a part of a clip out of the choice. |
| Audio settings, `.dat<number>.rel` | JSON | The values of the audio config, which sound an item plays, which names are in a group, and an item's other bytes |
| Car part names and story places, the two `.zdatb` files | JSON | The names of the car parts, and the place, script and other bytes of the story's shops, activities and events |

Any other change stops `mod pack` with an error. What most of the bytes mean isn't known.

## More kinds, after 0.19.1

These go back in too. We tried all but the motions in the game on Jan 1. What we saw is under the table.

| In the game | You get | What you can change |
|---|---|---|
| Face shape, `.zfid` | JSON | How far each point of the face is moved, in metres. There's a limit to what the game can draw, see below. You can't add or take out rows. |
| Motions, `.zpm` | JSON | Which clip a motion plays and how long it is, how a point is shared between clips, and the `places` where each clip plays in full. You can't add or take out anything. |
| Cloth, ropes, small rigs and the shapes cloth bumps into, `.zsm` | JSON, and `.glb` to look at | How heavy it is (`weight`, or `mass` point by point), how long the links between points are (`lengths`), how far a joint turns (`min` and `max`), and where a shape is and how big. You can't add or take out anything. |
| Height map, `.zhdat` and the three `*heightmap*.dat` | PNG, 8-bit grey | The highest height of each cell. Lighter is higher. |
| Surface mask, `.zmsk` | PNG, 16-bit grey, and JSON to look at | Which kinds of deep surface each cell has. The bits are snow (1), quicksand (2), mud (4), scree (8), sand (16), dirt (32), algae (64), plastic (128), pom (256), gravel trap (512) and wet sand (1024). Add them up for more than one kind. |

Height maps and surface masks: keep the size of the image and its kind of grey, or you get an error with both. A height map tells the game how high things reach in each cell. It doesn't move the ground you see or the ground you stand on. Those are other files. The file also holds the lowest height of each cell, which the PNG doesn't show. It stays, but it comes down where you put the highest below it. In a surface mask, many cells share one value, so you can only change those together. The error names two pixels that have to be the same.

In the game, a height we changed in a `.zhdat` came back when a script asked for it. We haven't tried the three `*heightmap*.dat`. On a tile with sand, we put in mud, and the game then counted mud and no sand around the player. We couldn't tell from the pictures what that changes on screen.

Cloth: `weight` is the mass of the whole piece and `mass` is that of each point. Change one of the two, not both. The mesh, the coarse mesh and the ropes each have their own. A point with `null` is held and stays held. A row of `lengths` is two points and how far apart they are at rest. Only the third number can change. This doesn't change what you see when nothing moves: that model is another file. Which numbers say how stiff the cloth is isn't known, so you can't change those yet. Nothing goes back into hair. If your JSON is from 0.19.1 or older, run `vicerpf convert` again first, because `weight`, `mass` and `lengths` are new.

In the game, we made the links of two flags 1.5 times as long. One clearly hung longer than the same flag beside it. The other looked slack but not clearly longer. We haven't tried the other numbers, or clothes and cars.

Face shapes: the numbers go with the head's model. If you move a point of the head, change its row by the same amount, or the two no longer fit. Each head has four of these files: the plain one, `_lod`, `_lod2` and `_lod3`. The last three are for the face seen from further away, so change all four.

The game can only draw a face a little past the plain head it's made from. For a grown man that's about 2 cm to the sides, front and back, and 3 cm up and down. A nose that goes further comes out with a flat end. `mod pack` and `mod check` tell you how many points go too far, and by how much. We saw that on one face, standing still: a nose we made 5 cm longer came out about 2 cm longer.

Motions: the new clip has to be in the dictionary you name, and that dictionary has to be in the file's `dictionaries` list. Write the new clip's length in `seconds`. `mod pack` doesn't check either in the clip itself. About three in four clips of the game can't get a new length, and `mod pack` says so. Pick a new clip that is as long as the old one there. When two mods change the same clip, the later one counts, and `mod pack` says so. We haven't tried motions in the game yet.

## Only to look at

These can't go back in:

| In the game | You get |
|---|---|
| Clips as numbers, `.zcd` | JSON. It's about 20 times as big as the clip. |
| Pose sets, `.zpmd` | JSON |
| Rigs and joint limits, `.zrd`, `.zjd` | JSON |
| What moves faces, `.ztsl`, `.zcg`, `.zcps` | JSON |
| Which cloth goes with which model, `.zsmam` | JSON |
| Hair, `.zsm` | JSON and `.glb` |
| Air, ground and water, `.zsp` | JSON |
| Ray tracing, `.zbdr`, `.zbft`, `.zbdd` | JSON |
| Doors and steering wheels of cars, `.zasd` | JSON |
| Small tables, `.ztdup`, `.spsdb`, `imposterextents.dat` | JSON |

What some of the values mean isn't known. They show as a hash, a number or bytes.

## Convert into the same folder again

Since 0.16.0, `convert` leaves a file that is there with other contents, so it can't undo your edits. It names the file, counts it as failed and writes the rest. Add `--overwrite` to write over it:

```bat
vicerpf convert "D:\Games\GTA6\data.rpf\data\vehiclehandling.zmt" -o mymod --overwrite
```

That takes the game's version again, so your changes in that file are gone.

## Options

- `--dds` writes textures as DDS with all their sizes.
- `--wav` writes sounds as WAV.
- `--join`, `--skeleton` and `--clip` are for people and animations. [Models](models.md) and [Animations](animations.md) show how to use them. To add a clip to a model you converted before, also add `--overwrite`.
- `--face` adds the expressions of a head to its model, as shape keys. Only 201 heads have them, and changed expressions can't go back in. Since 0.15.0. The window can [play such a file](window.md#play-a-file-of-your-own) after you animate it in Blender.

For one texture of a store, put its name after the store:

```bat
vicerpf convert "D:\Games\GTA6\<path>.ttpf\<texture>" -o "D:\converted"
```

For all textures of a store, leave the name out. These two stores have liveries, stickers and other textures of the cars:

```bat
vicerpf convert "D:\Games\GTA6\data\ttdb\vehicles\ttdb_vehicles_loose_0_1.ttpf" -o "D:\textures"
vicerpf convert "D:\Games\GTA6\data\ttdb\vehicles\ttdb_vehicles_loose_1_1.ttpf" -o "D:\textures"
```

Together they gave us 10,388 PNGs and 2 DDS files. That is 2.3 GB and took about 15 minutes.

About half of these PNGs only have a number as their name. The others start with the car's name, if you made the [labels](names.md#give-textures-a-label) first.

## Read the last line

The last line counts each kind of file. It ends like this:

```text
0 entries not converted, 0 failed
```

*Not converted* means vicerpf has no other form for that kind of file. Use [`vicerpf extract`](browse-and-extract.md) to get it as it is. *Failed* means something went wrong, and the reason is above it.

## Limits

- Some textures have no PNG form, like cube maps and those with floating-point colors. They come out as DDS. Eight volume textures and one array don't convert.
- 2,045 sounds use two rare formats. Since 0.15.0 they come out, but [they can't go back in](sounds.md#limits).
- Hair on people is a simple stand-in.
- You get the most detailed version of a model, not the ones for far away.
