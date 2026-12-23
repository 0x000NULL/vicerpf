# From GTA V

What you can bring over from a GTA V mod today, and how.

Type the commands on this page in the vicerpf folder. [Open a command line](install-from-a-command-line.md#open-a-command-line) shows how.

| Part of the mod | Can it come over? |
|---|---|
| A car's handling | Yes, for a car GTA VI has. |
| A car | [Yes](gta5-cars.md), as a new car or as the body of one the game has. Since 0.10.0. |
| A model that doesn't move | [Yes](gta5-props.md), in the place of a prop the game has. Since 0.10.0. |
| Textures | [Yes](gta5-cars.md#textures), one by one onto the game's own. Since 0.10.0. |
| Maps, peds and weapons | Not yet. |
| Scripts | Not with vicerpf. They have to be written again for GTA VI. |

Look at the mod's license first. Many authors don't allow you to share a converted copy.

## See what is in a mod

```bat
vicerpf gta5 ls my-car-mod.oiv
```

You get every file with its kind and size, also the ones inside archives. An encrypted archive stops with an error.

In 0.9.9 an `.oiv` that also edits one of the game's own files stops with `an <add> without a source`. Unzip it and list the folder instead. Since 0.10.0, the `.oiv` works too.

## Bring over a car's handling

1. Find `handling.meta` in the GTA V mod.
2. Put its values on a GTA VI car. This one uses the banshee:

   ```bat
   vicerpf gta5 handling handling.meta --to banshee -o mymod
   ```

   If the file has more than one car, it stops and lists them. Add `--car` and a name from the list.

3. Read what it prints. It names the values it took and the ones it left out, with the reason.
4. Check it and [install the folder](how-a-mod-is-laid-out.md#build-and-install-it):

   ```bat
   vicerpf mod check "D:\Games\GTA6" mymod
   vicerpf mod init mymod --name "My handling" --author me --game "D:\Games\GTA6"
   vicerpf mod install "D:\Games\GTA6" mymod --mods "%LOCALAPPDATA%\larp\mods"
   ```

It writes a [patch](patches.md), so it works together with other mods that change other cars.

## Bring over a whole handling.meta

Since 0.10.0, `--game` in place of `--to` converts every car that GTA VI has too. 0.9.9 does one car at a time.

```bat
vicerpf gta5 handling handling.meta --game "D:\Games\GTA6" -o mymod
```

It lists which car went where, and the ones it left out with the reason. Then check and install the folder as above.

A car goes on the GTA VI car with the same name. If there is none, it can go on one with a name that is alike, and the list calls that a guess.

| Option | What it does |
|---|---|
| `--exact` | Leaves the guesses out. |
| `--pair dominator2=dominator7` | Puts a GTA V car on the GTA VI car you name. Give it once for each pair. |

A whole file hasn't been tried in the game. We only checked the packed file.

## The values it takes

There are 13 of them:

- mass and inertia
- `fInitialDriveMaxFlatVel` and drive bias
- brake force, brake bias and handbrake force
- steering lock
- traction bias and the loss of grip at low speed
- the suspension's upper limit, lower limit and height

It converts the units where the two games differ. `fInitialDriveMaxFlatVel` becomes metres per second, and the steering lock becomes radians.

The grip curve stays GTA VI's, because the two games don't store it the same way. So the car won't feel exactly like it did in GTA V.

## Limits

- Some GTA VI cars take their values from another car. If you change that other car, they all change. With `--game` the list names them.
- A car without its own values can't be changed this way. `mod check` says the path finds nothing.
- `fInitialDriveMaxFlatVel` is the speed the game's own drivers aim for. It doesn't cap the car.
- This was tried in the game with the banshee, under larp. `fInitialDriveMaxFlatVel`, mass, brake force, traction bias, low-speed grip, steering lock and handbrake were right. The other values are converted the same way but weren't read back in the game.
- Liveries, light tables and GTA V sound names don't come over.

## The commands

| Command | What it does |
|---|---|
| `vicerpf gta5 ls` | Lists what is in an `.oiv` package, an `.rpf` archive, a folder or one file. It doesn't need the game folder. |
| `vicerpf gta5 handling` | Puts one car's values from a `handling.meta` on the GTA VI car you name with `--to`. Since 0.10.0, `--game` converts the whole file. |

[Cars](gta5-cars.md#the-commands) and [props](gta5-props.md#the-commands) have their own commands.
