# Cars from GTA V

Add a GTA V car to GTA VI as a new car, or put its body on a car the game has.

Since 0.10.0. 0.9.9 only takes a car's [handling](from-gta5.md#bring-over-a-cars-handling).

The car commands are early. A car can come out with parts missing or in the wrong color. Read [the limits](#limits) first.

Type the commands on this page in the vicerpf folder. [Open a command line](install-from-a-command-line.md#open-a-command-line) shows how.

Look at the mod's license first. Many authors don't allow you to share a converted copy.

## Before you start

- A new car needs version 0.2.6 of [the mod loader](mod-loader.md#get-it). With 0.2.5 or older it doesn't load, and the game can stop at start. Run `vicerpf mod loader --mods "%LOCALAPPDATA%\larp\mods"` again to get the new one.
- Installing a new car rebuilds `packs.rpf` and `data.rpf`, so keep about 6 GB free on the drive with your mods folder.
- The game has room for 23 more cars than it has.
- A new car needs an add-on car, with its `vehicles.meta` and its `.yft` files. A mod that only replaces one of GTA V's cars often has no `vehicles.meta`, and then `gta5 addon` stops.
- If the car is in a `dlc.rpf`, take its files out with OpenIV first.

## Add a car

1. Unpack the whole mod in a folder, such as `my-car`. The files can be anywhere in it.
2. Convert it. The new car is built on one of the game's cars, the banshee here:

   ```bat
   vicerpf gta5 addon my-car --to banshee --name mycar --shown "My Car" --game "D:\Games\GTA6" -o mymod
   ```

   If the folder has more than one car, it stops and lists them. Add `--car` and a name from the list.

3. Read the lines that start with `will look wrong`. They say how far off the wheels and doors are, and what is missing.
4. Install it:

   ```bat
   vicerpf mod check "D:\Games\GTA6" mymod
   vicerpf mod install "D:\Games\GTA6" mymod --mods "%LOCALAPPDATA%\larp\mods"
   ```

   `mod check` warns that some files are new in the archive. That is right for a new car.

5. Spawn it by its `--name`. In ViceMenu that is **Spawn by name or key (type it)**.

The game's own cars stay as they are.

| Option | What it does |
|---|---|
| `--to` | The game's car to build on. For now that is `banshee`. With `--body` it can be any car without a folding roof. |
| `--name` | The name you spawn it by: 1 to 15 small letters, digits and `_`. |
| `--shown` | The name players see, in English only. |
| `--colour` | The body color, like `C81E1E`. |
| `--body` | A folder with three models you converted yourself: `mycar.zft`, `mycar_mid.zft` and `mycar_hi.zft`. |
| `--mods` | Your mods folder. It stops if a mod in there already has the name. |

## Put the body on a car the game has

This changes the game's own car, so every one of them gets the new body.

We haven't tried this in the game yet. We only drove converted bodies as new cars. A prop we packed as loose files came out all black, so this may happen to the car too.

1. Convert the body. The long folder name is where the banshee is in the game:

   ```bat
   vicerpf gta5 body my-car.yft --hi my-car_hi.yft --donor banshee --game "D:\Games\GTA6" -o mybody\levels.rpf\levels\americas\vehicles\vehicles_cars_sport.rpf
   ```

2. Read the lines it prints. They say how well the car fits and what will look wrong.
3. Check the folder:

   ```bat
   vicerpf mod check "D:\Games\GTA6" mybody
   ```

4. Pack it as [loose files](loose-files.md). Without `--loose` vicerpf rebuilds `levels.rpf`, which is 76 GB.

   ```bat
   vicerpf mod pack "D:\Games\GTA6" mybody -o "%LOCALAPPDATA%\larp\mods\loose\mybody" --loose
   ```

For the zion2, use `--donor zion2` and end the folder name in `vehicles_cars_convertible.rpf`.

The body is made bigger or smaller to fit the wheels, and the command prints how much. A banshee with its hardtop on still shows that roof.

## Copy a car of the game (early)

`vicerpf car copy` adds one of the game's cars again under a new name.

A copy has none of the stock car's wraps. 86 of the 327 cars wear one as they spawn, so their copy can have a different color. A copy of the banshee came out black and didn't take paint in our test.

We haven't checked the color of the others.

The caddy2 has no wraps:

```bat
vicerpf car copy caddy2 mycaddy --shown "My Caddy" --game "D:\Games\GTA6" -o mycopy
```

Then check and install the folder, as for a GTA V car.

It stops for a car it can't copy and says why. Pick another one then.

## Textures

A converted car uses the textures of the car it is built on. Its trim takes one spot of them, so new textures don't give it its own look.

`vicerpf gta5 textures` is for changing the textures of the game's cars. It puts the ones of a mod in their place:

```bat
vicerpf gta5 textures my-car.ytd --map names.txt --game "D:\Games\GTA6" -o mytextures
```

`names.txt` says which GTA V texture takes the place of which GTA VI texture, one a line, with a comma between them. `vicerpf refs "D:\Games\GTA6" <path of the model>` lists the textures a GTA VI car uses. [Build its index first](search.md#see-what-uses-a-file). Many cars share textures, so a changed one shows on all of them.

Then give the folder a name, check it and install it:

```bat
vicerpf mod init mytextures --name my-textures --game "D:\Games\GTA6"
vicerpf mod check "D:\Games\GTA6" mytextures
vicerpf mod install "D:\Games\GTA6" mytextures --mods "%LOCALAPPDATA%\larp\mods"
```

Installing writes each texture store it changes again as a whole. The ones for vehicles are 195 to 890 MB.

On a painted part your colors may not show. We tried one picture on two vehicles, and the color showed on one.

Without `--map` it turns a whole `.ytd` into a `.ztd`.

## Open the car in Blender

```bat
vicerpf gta5 car my-car.yft -o my-car.glb
```

You get the body, the wheels, the doors and the extra parts. Textures that aren't in the `.yft` are listed by name.

## Limits

- Parts of a converted body can come out black or in another color.
- The lights of a converted car haven't been tested.
- A new car has the sound, collision, wheels and tuning parts of the car it is built on.
- Liveries, wraps, badges, decals, dials and number plates don't come over.
- The banshee and the zion2 have no rear doors, so the rear doors of a four-door car stay shut.
- `--to stanier` and `--donor stanier` still work, but they aren't right yet. On a test car in the game the windows couldn't be seen.
- Files from GTA V Enhanced stop with an error.
- Bodies made from three add-on cars have been driven in the game under larp. They were added as new cars, built on the banshee. `gta5 addon` making the body by itself hasn't been tried in the game yet.

## The commands

| Command | What it does |
|---|---|
| `vicerpf gta5 addon` | Turns a GTA V add-on car into a mod that adds it as a new car. |
| `vicerpf gta5 body` | Puts a GTA V car's body on the banshee or the zion2. |
| `vicerpf gta5 car` | Turns a `.yft` into a `.glb`. |
| `vicerpf gta5 textures` | Turns a `.ytd` into a `.ztd`, or with `--map` into pictures for the game's texture stores. |
| `vicerpf car copy` | Adds one of the game's cars again under a new name. |
