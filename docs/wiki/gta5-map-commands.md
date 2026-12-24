# Map and model commands

Every option of the vicerpf commands that turn GTA V maps, collision and models into files for GTA VI.

For a whole map mod, start with [the guide](gta5-maps.md). It uses `gta5 addon-map`, which does the work of the other map commands in one go. The single steps are for people who build their own map package.

| Command | What it does | Since |
|---|---|---|
| `vicerpf gta5 addon-map` | [A map mod as one more place in GTA VI](#gta5-addon-map) | 0.11.0 |
| `vicerpf gta5 map` | [Lists what a map file places](#gta5-map) | 0.11.0 |
| `vicerpf gta5 place` | [Map files as GTA VI's, at a new spot](#gta5-place) | 0.11.0 |
| `vicerpf gta5 collision` | [Collision as GTA VI's](#gta5-collision) | 0.11.0 |
| `vicerpf gta5 model` | [A model as a `.glb`](#gta5-model) | 0.10.0 |
| `vicerpf gta5 prop` | [A model's shape in the place of a prop of the game](#gta5-prop) | 0.10.0 |

They read files of GTA V Legacy. Look at the mod's license first. Many authors don't allow you to share a converted copy.

## Options they all have

| Option | Default | What it does |
|---|---|---|
| `--exe <file>` | the game's executable in the game folder | The executable the keys are read from. |
| `--names <file>` | `VICERPF_NAMES`, else `names.txt` in vicerpf's data folder | The [name list](names.md). |
| `--json` | off | Writes the output as JSON. |
| `--layer <name>` | `victory` | `victory`, `larp`, `darner` or `vodka`. It picks the default mods folder. These six commands don't write there. |
| `-h`, `--help` | | Prints the options. |

A point is `x,y,z`, with commas and no spaces. Degrees are one number. Neither can go past 1,000,000. Both `--at=-2436,-5771,3.2` and `--at -2436,-5771,3.2` work.

| It says | What to do |
|---|---|
| `give three numbers with commas, none past 1000000: 1013.2,147.5,0.8` | Type x, y and z with commas and no spaces. |
| `give the degrees as one number, not past 1000000: 90` | Type a number, without a degree sign. |

## gta5 addon-map

Turns a GTA V map mod into one more place in GTA VI, as a pack and a package. Since 0.11.0.

```bat
vicerpf gta5 addon-map my-map --game "D:\Games\GTA6" --name my_place --at=-2436,-5771,3.2 -o my_place
```

**Input:** a folder with the mod's `.ymap`, `.ytyp`, `.ydr`, `.ytd` and `.ybn` files. Folders in it are read too. When two files have the same name, the first one counts. It doesn't look inside an `.rpf` or `.oiv`.

| Option | Default | Values |
|---|---|---|
| `--game <folder>` | required | The game folder. It is only read. |
| `--name <name>` | required | 1 to 24 of a to z, 0 to 9 and `_`. Every new file starts with it. |
| `--at <x,y,z>` | required | Where the map goes in GTA VI. |
| `-o`, `--out <folder>` | required | A new or empty folder, not in the game folder. The mod gets this folder's name. |
| `--from <x,y,z>` | the middle of the map, at its lowest height | The point of the GTA V map that lands on `--at`. |
| `--turn <degrees>` | 0 | Turns the map anticlockwise, seen from above. |
| `--skip <name>` | nothing | A file or folder of the mod to leave out. Capitals don't matter. Can be given more than once. |
| `--lamp <x,y,z>` | none | Hangs one of the game's ceiling lamps at a point of GTA VI. Can be given more than once. |

`--lamp` is not tried in the game yet. Give a point at the ceiling. A lamp lights about 5 m around it. In a run with such lamps put in by hand, some rooms stayed dark until the player had gone 400 m away and come back.

**It writes**

| File | What it is |
|---|---|
| `own\rpf\pack\v\v.rpf` | The pack with the props, the maps and the collision. Copy `own\rpf` into the mods folder. |
| `package` | A mod folder for `mod install`, with the pictures and the line that tells the game about the pack. |

The pack is always called `v`, so one map can be in the game at a time. `mod install` rebuilds two files for the package: `appdata0.rpf`, 9 KB, and the prop textures in `ttdb_props.ttpf`, 35 MB. It needs [mod loader](mod-loader.md) v0.2.6 or newer. With an older one the game stops at start.

**Example,** a garage. This is most of what it printed:

```
read 6 .ydrs, 1 .ybn, 1 .ymap, 1 .ytyp, 1 .ytd
my_place is in my_place: 14 new props, placed 42 times, 11 pictures, 1 collision file
  2 props with collision inside
  in GTA VI it goes from -2444.1,-5780.5,3.2 to -2427.9,-5761.5,9.7
  the point 828.1439,-1385.7759,25.118801 of the GTA V map is now at -2436,-5771,3.2, turned 0 degrees
  left out: 93 things of 52 models that are GTA V's own and not in the mod
  left out: 88 triangles of glass, decals and other see-through parts
```

`vicerpf mod check` on that package gave 0 errors and 12 warnings. The warnings say `no such texture, so it is added`. That is right for a new map.

**Limits**

- 100,000 things in the maps, and 100,000 placed props.
- 4,096 collision files and 512 MB of collision. An interior has a copy for each place it stands.
- A prop has up to 65,536 vertices and 65,535 triangles. Each part of a model with its own picture becomes a prop.
- Pictures are read up to 8192x8192 and come out at 2048x2048 at most.
- Glass, decals, leaves, railings and other see-through parts are left out. So are lights, doors that open, sounds and water.
- Models in a `.ydd` or `.yft`, far stand-ins, models that show only at some hours, and parts of an interior that are off at the start are left out.
- An interior comes as models and collision, not as rooms. It is dark, also by day.
- GTA V's own models are left out unless you [export them into the folder](gta5-maps.md#models-that-are-gta-vs-own). `--json` lists all their numbers. An exported model works without its `.ytyp`.

**Errors**

| It says | What to do |
|---|---|
| `it has no .ymap file, which says where the models stand` | Look for a `.ymap`. Without one it's a prop: see [`gta5 prop`](#gta5-prop). |
| `it has no .ymap file. Take the files out of its .rpf or .oiv first, and give that folder` | Take them out with OpenIV. |
| `no map file of it reads:` | It names the first file and why. Check that you have the version for GTA V Legacy. |
| `the maps place nothing that can be built` | It says what was left out and lists GTA V's own models. Export those. |
| `is there already: give -o a new folder` | Use another folder name. |
| `is in the game folder: give --out a folder outside it` | Write somewhere else. |
| `use 1 to 24 of a to z, 0 to 9 and _` | Pick another `--name`. |
| `has no folder or file of that name` | Check the name after `--skip`. |
| `leave some out with --skip` | The map is over a limit. The line has the number. |
| `the game's install.dat already has a pack of maps made with vicerpf: uninstall that mod first` | The game folder's own `appdata0.rpf` was changed. Put the original back. |

**Notes it prints**

| It says | What it means |
|---|---|
| `WARNING: the mod has no collision that fits, so you may fall through its floors` | No `.ybn` matches the map, and no model has collision inside. |
| `only 2 of 5 models have collision, so check the floors` | The rest can be walked through. |
| `reaches 141 m past the models` | That `.ybn` is most likely GTA V's own ground. Leave it out with `--skip`. |
| `it has collision inside, but its .ytyp does not name it, so you walk through it` | The mod didn't turn that model's collision on. |
| `no map of the mod places` | The model takes the place of one of GTA V's. Export the `.ymap` of GTA V that has it into the folder. |
| `so what they are on is plain grey` | Those pictures aren't in the mod. Add the `.ytd` that has them. |
| `is outside the map: --lamp takes a point of GTA VI` | The lamp is still made. Check the point against the box it prints. |

## gta5 map

Lists what a `.ymap` places and what a `.ytyp` describes. It only reads, and it doesn't need the game folder. Since 0.11.0.

```bat
vicerpf gta5 map my-map\garage.ymap my-map\garage.ytyp
```

**Input:** one or more `.ymap` and `.ytyp` files. It has no options of its own. `--json` gives everything in the files, one object for each file.

**Example**

```
garage.ymap: 1 entity
      1 garage_int (an interior)
garage.ytyp: 7 archetypes
  garage_door (.ydr), textures garage_txd, seen from 100 m
  garage_int (no model), textures none, seen from 30 m
    an interior: 107 entities, 2 rooms, 1 portal, 0 entity sets
```

An entity is one placed thing. An archetype is the description of a model. A portal is an opening between two rooms. An entity set is a part of an interior that can be on or off.

**Limits**

- A model has a name only when its file is in the same folder. Otherwise you see its number, as in `339 0x771EF3D3`.
- Parked cars, grass, lights and occluders, the shapes that hide what is behind them, are only counted.
- It reads the files as they are in the mod, not as XML, and up to 64 MB unpacked.

**Errors**

| It says | What to do |
|---|---|
| `a resource of version 13: give a .ymap or a .ytyp` | That is another kind of file, here a `.ytd`. |

## gta5 place

Turns `.ymap` and `.ytyp` files into GTA VI's `.zmap`, `.ztyp` and `.zmt`, at a new spot. Since 0.11.0. It doesn't convert models, textures or collision.

```bat
vicerpf gta5 place my-map\garage.ymap my-map\garage.ytyp --game "D:\Games\GTA6" --name my_place --at=-2436,-5771,3.2 -o placed
```

**Input:** all the `.ymap` and `.ytyp` files of the map at once, in the folder with the models. The names come from the files there.

| Option | Default | Values |
|---|---|---|
| `--game <folder>` | required | The game folder. The new files start from small ones of the game. It is only read. |
| `--name <name>` | required | a to z, 0 to 9 and `_`. Pick one the game doesn't have. That isn't checked. |
| `--at <x,y,z>` | required | Where the map goes in GTA VI. |
| `-o`, `--out <folder>` | required | Not in the game folder. It never writes over a file. |
| `--from <x,y,z>` | the middle of the map, at its lowest height | The point of the GTA V map that lands on `--at`. |
| `--turn <degrees>` | 0 | Turns the map anticlockwise, seen from above. |

**It writes**

| File | What it is |
|---|---|
| `<name>.ztyp` | The descriptions of the models. |
| `<name>.zmap` | What stands where. With more than 1,500 models it is split into `<name>_1.zmap`, `<name>_2.zmap` and so on. |
| `<interior>.zmt` | An interior, with its rooms and portals. |
| `<name>_interior_<interior>_milo_.zmap` | Where that interior stands. |

**Example.** This is most of what it printed:

```
placed\my_place.ztyp: 35280 bytes
placed\garage_int.zmt: 1904 bytes
placed\my_place_interior_garage_int_milo_.zmap: 6096 bytes
  6 archetypes, 0 entities
  interior garage_int: 1 room, 1 portal (1 to the outside), 0 entity sets, 14 entities
    its collision has to be garage_int.zbn: gta5 collision, without a spot. Add it to the same archive as garage_int.zmt, and vicerpf writes the list the game finds it by
  the map's .ybn files go with it when they get the same spot: --from=827.1903,-1386.5095,23.860544 --at=-2436,-5771,3.2 --turn=0
  not placed: 93 things the .ytyp files do not describe (GTA V's own, or of another mod)
```

The line with `--from`, `--at` and `--turn` is for [`gta5 collision`](#gta5-collision). Copy it, so the collision lands under the models.

**Limits**

- 1,000 interiors, placed up to 1,000 times. An interior has up to 31 rooms and 10,000 things. A portal needs four corners. One list, such as the things of one set, can have 4,000. All interiors together can have 50,000.
- Not placed: GTA V's own models, `.yft` models, far stand-ins, models that show only at some hours, parked cars, grass, lights, ladders and occluders.
- GTA V's flags don't come over. The command counts them.
- A house and a footbridge stood in the game where it put them, under larp.

An interior from this command, with its rooms and portals, is not tried in the game yet.

**Errors**

| It says | What to do |
|---|---|
| `give the map's .ytyp too: it says which models the .ymap places` | Add the `.ytyp` files. |
| `nothing in the .ymap files can be placed` | The map only has GTA V's own models, or the `.ytyp` is another one. |
| `use a to z, 0 to 9 and _` | Pick another `--name`. |
| `The file exists. (os error 80)` | Give `-o` a new folder. |
| `is in the game folder: give --out a folder outside it` | Write somewhere else. |

With only a `.ytyp` it writes the `.ztyp` and places nothing. That isn't an error.

## gta5 collision

Turns GTA V collision into a GTA VI `.zbn`, or puts it inside a GTA VI model. Since 0.11.0. It doesn't need the game folder.

```bat
vicerpf gta5 collision my-map\garage.ybn --from=828.1439,-1385.7759,25.118801 --at=-2436,-5771,3.2 --turn 90 -o garage.zbn
```

**Input:** a `.ybn`, or a `.ydr` with collision inside.

| Option | Default | Values |
|---|---|---|
| `-o`, `--out <file>` | required | The new `.zbn`. With `--into`, the new `.zdr`. |
| `--from <x,y,z>` | not moved | The point of the GTA V map that lands on `--at`. Give both or neither. For a `.ydr` it has to be `0,0,0`. |
| `--at <x,y,z>` | not moved | Where that point goes. |
| `--turn <degrees>` | 0 | Turns it about that point, anticlockwise seen from above. Needs `--at`. |
| `--into <file.zdr>` | none | A GTA VI model to put the collision in. Not with `--from`, `--at` or `--turn`. |

**It writes** one file, and it reads it back first. If a corner moved too far, it writes nothing.

**Example**

```
garage.zbn: 142 triangles (1 mesh)
  material 1: ROAD_CONCRETE, 46
  material 4: ROAD_TARMAC, 96
  left out: 8 triangles too thin to have a side
```

**With `--into`,** get the model out of the game or your mod with `cat --loose` first. The model doesn't change, and its old collision isn't used any more. The prop's `.ztyp` has to say that it has collision. The one from `gta5 place` does.

```bat
vicerpf cat --loose "D:\Games\GTA6/pack/shared_minigame000/shared_minigame000.rpf/levels/americas/props/minigame/td.rpf/td_resi_wall_rollerdoor_01.zdr" > door.zdr
vicerpf gta5 collision my-door.ydr --into door.zdr -o door-new.zdr
```

**Limits**

- It takes triangles, boxes, spheres, capsules, cylinders and discs. A disc becomes a flat cylinder.
- A material it doesn't know becomes `DEFAULT`. The output says `(a number vicerpf does not know)`.
- A mesh over 16,000 shapes is split. A file has up to 32,768 meshes.
- The input can be 64 MB unpacked. It needs 6 to 18 times that in memory.
- A house and a footbridge with collision from a `.ybn` held the player in the game, under larp.

Collision from a `.ydr`, and `--into`, are not tried in the game yet.

**Errors**

| It says | What to do |
|---|---|
| `this .ydr has no collision inside: look for a .ybn` | The collision is in another file, or there is none. |
| `the collision in a .ydr is around the model's own zero point, not the map's` | Use `--from=0,0,0`, with `--at` and `--turn` where the model stands. Or use `--into`. |
| `the collision in a .ydr already fits its model: leave out --from, --at and --turn with --into` | Leave those three out. |
| `the following required arguments were not provided:` and `--from <FROM>` | Give `--from` and `--at` together. |
| `give the .zbn file to write` | The name after `-o` has to end in `.zbn`. |
| `is there already: give another name` | It never writes over a file. |

## gta5 model

Turns a GTA V `.ydr` into a `.glb` you can open in Blender. Since 0.10.0. [Props from GTA V](gta5-props.md#open-the-model-in-blender) shows how to use it.

```bat
vicerpf gta5 model bridge.ydr -o bridge.glb --collision bridge_col.glb
```

**Input:** one `.ydr`. It doesn't need the game folder.

| Option | Default | Values |
|---|---|---|
| `-o`, `--out <file.glb>` | required | The new `.glb`, with the textures that are inside the `.ydr`. |
| `--collision <file.glb>` | none | Also writes the triangles of the collision to this file. |

**Example**

```
bridge.glb: 6568 triangles, 13880 vertices, 5 geometries, 5 textures
  left out: vertex colours: not converted yet
collision: 5112 triangles (180 of material 1, 4932 of material 56), in bridge_col.glb
```

**Limits:** only models that don't move, and only the most detailed level.

**Errors**

| It says | What to do |
|---|---|
| `not a .ydr of GTA V Legacy (resource version 165)` | It's another kind of file, or one for GTA V Enhanced. |
| `has no triangles of collision inside` | Leave out `--collision`. |
| `its pixels are not in the .ydr, look for a .ytd that has it` | Not an error. The texture is in a `.ytd` of the mod. |
| `give the .glb file to write` | The name has to end in `.glb`. |
| `is there already: give another name` | It never writes over a file. |

## gta5 prop

Puts the shape of a GTA V `.ydr` in the place of a prop of GTA VI. Since 0.10.0. [Props from GTA V](gta5-props.md) has the steps and how to pick a prop.

```bat
vicerpf gta5 prop my-door.ydr --game "D:\Games\GTA6" --into pack/shared_minigame000/shared_minigame000.rpf/levels/americas/props/minigame/td.rpf/td_resi_wall_rollerdoor_01.zdr -o mymod
```

**Input:** one `.ydr`.

| Option | Default | Values |
|---|---|---|
| `--game <folder>` | required | The game folder. It is only read. |
| `--into <path>` | required | The prop that gets the shape, by its path in the game folder. It has to have one part. |
| `-o`, `--out <folder>` | required | The mod folder to write. |

**It writes** the prop's `.zdr` under its game path in the mod folder.

**Example.** This is most of what it printed. The first line starts with the prop's path, cut short here:

```
...: 904 triangles, 2712 vertices, in 2 levels, written in mymod
  left out: diffuse textures and normal maps (2): the prop keeps its own
  left out: collision (816 triangles, 0 other shapes): the prop keeps its own
```

**Limits:** 65,536 vertices, 65,535 triangles, and up to 127 m from the model's origin. The prop keeps its textures, its collision and its draw distance.

**Errors**

| It says | What to do |
|---|---|
| `no archive file in this path` | Check the path after `--into`. `vicerpf find` prints it. |
| `parts, each with its own textures: give a prop with one` | Pick another prop. |
| `a prop takes 65,536 and 65,535` | Make the model simpler. |
| `is there already: give another folder` | It never writes over a file. |
