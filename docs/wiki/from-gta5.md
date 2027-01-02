# GTA 5 mods in GTA 6: what converts, what doesn't

GTA V mods don't run in GTA VI as they are. Cars, vans, bikes, helicopters, planes, boats, peds, guns, maps and handling can be converted. Scripts can't, and it's all early.

The easy way is the window: drop the mod, press one button and start the game. [Add a GTA 5 mod to GTA 6 in the window](gta5-window.md) shows it. Since 0.12.0.

| Part of the mod | Can it come over? | Tried in the game |
|---|---|---|
| Add-on car | Yes, as a new car: [Add a GTA 5 car to GTA 6](gta5-cars.md). Since 0.10.0, but the guide needs 0.11.0. | Three cars, driven |
| Add-on van | Yes, as a new van: [Add a GTA 5 van or motorbike to GTA 6](gta5-bikes-vans.md). Since 0.11.0. | One van, driven |
| Add-on motorbike | Yes, as a new bike, on the same page. Since 0.11.0. | Two bikes, driven. An earlier build of one stood on its nose the first time it was spawned. |
| Helicopter, plane or boat | Yes, as a new one, with the commands: [Car commands](gta5-car-commands.md#gta5-addon). Not in the window yet. Since 0.19.0. If you made a helicopter or a plane with 0.19.0, uninstall it, convert it again with 0.19.1 or newer, then install the new one. | Two helicopters flew about as fast and as high as the game's own `maverick`. On one, the blurred blades of the `maverick` showed over its own. Since 0.20.0, a new helicopter with more than two blades has no blur. We tried one with four blades, and only its own showed. With 0.19.1, two helicopters with GTA V's handling flew slower than the game's `maverick`, and slowly lost height with the game's pilot. That came from GTA V's mass. Since 0.20.0, a new one keeps the game's own mass, and the one we tried was as fast and held its height as well as the game's own. So if you made a helicopter with 0.19.1 or before from a mod with a `handling.meta`, uninstall it, convert it again, then install the new one. One jet flew about as fast and as high as the game's own `shamal`. One plane with a tail wheel flew about as fast as the game's own `duster`. One boat drove on the water about as fast as the game's own `squalo`. Loose things of the `squalo`, like fishing rods, hung in the air above it. Since 0.20.0, a new one doesn't have them. So if you have such a boat, uninstall it, convert it again, then install the new one. One jet ski drove on the water about as fast as the game's own `seashark`. |
| Semi truck or trailer | Yes, as a new one, with the commands: [Car commands](gta5-car-commands.md#gta5-addon). A trailer needs one axle. Trailers with two axles can't be converted yet. The command takes a truck with two axles for a car. It doesn't stop, but it isn't made for that. Not in the window yet. Since 0.19.0. If you made a trailer with 0.19.0, uninstall it, convert it again with 0.19.1 or newer, then install the new one. | One of each, next to the game's own. We drove the semi truck for a few seconds without a trailer. We haven't pulled a converted boat trailer in the game yet, and that's the only kind 0.19.1 can make. |
| Quad | Yes, as a new one, with the commands: [Car commands](gta5-car-commands.md#gta5-addon), `gta5 addon --to blazer4`. Not in the window yet. Since 0.20.0. | One, next to the game's own. It had its own body, and the rider sat right on it. It drove 19 m in 5 seconds, like the game's own. |
| Add-on ped | Yes, as a new ped: [Add a GTA 5 ped to GTA 6](gta5-peds.md). Since 0.11.0. | 30 peds, spawned in one run |
| Map mod | Yes, at a spot you pick: [Add a GTA 5 map mod to GTA 6](gta5-maps.md). Since 0.11.0. | One garage. Also a house and a footbridge made step by step. |
| One model that doesn't move | Yes, in the place of a prop the game has: [Props](gta5-props.md). Since 0.10.0. | A few models |
| Car handling | Yes, on a car the game has: [Handling](gta5-handling.md). Since 0.9.9. | One car. Seven of the values were read back. |
| Textures | Yes, one by one onto the game's own: [Textures](gta5-car-commands.md#gta5-textures). Since 0.10.0. | Pictures we made, on two vehicles, with an earlier build |
| Weapon | Yes, in the place of one of the game's guns, with a command: [Weapons](gta5-weapons.md). Not in the window yet. Since 0.19.0. | We tried it in the game with one gun: GTA V's pistol in the place of the Duke 1922 Pistol and a micro SMG. It was in the hand, whole and with its colours, and the Duke was full after a reload. We haven't tried firing it, a save, or another GTA V gun yet. |
| Scripts: `.asi`, `.dll`, `.lua` | No. They have to be written again for GTA VI. | |
| Sounds, liveries and tuning parts | No. | |

The runs were under larp. [Tested in the game](tested-in-game.md) has the dates.

## What kind of file it can be

The window takes a `.zip`, an `.oiv`, a `dlc.rpf` or a folder of any of these mods as it is, but [it refuses most downloaded maps](gta5-window.md#maps) in this version. [`gta5 convert`](#vicerpf-gta5-convert) takes them as you downloaded them too, also a `.rar` or `.7z`. Since 0.19.0. For the other commands it depends on the kind:

| What you have | What to do for the other commands |
|---|---|
| A `.zip` | A ped mod goes in as it is. Unzip a car, van, bike or map first. |
| An `.oiv` package | A ped mod goes in as it is. For the others, take the files out first. |
| A `dlc.rpf` | A ped mod goes in as it is. For the others, take the files out with OpenIV first. |
| A `.rar` or `.7z` | Unpack it first. |
| Files from GTA V Enhanced | They stop with an error. Get the Legacy version of the mod. |
| An encrypted archive | It can't be read. Take the files out with the tool you use for GTA V mods. Since 0.12.0, `gta5 ls` and `gta5 addon-ped` leave it out with a warning if the mod has other files they can read. |

See what is in a mod before you start. This doesn't need the game:

```bat
vicerpf gta5 ls my-car-mod.oiv
```

You get every file with its kind and size, also the ones inside archives. A `.zip` works since 0.11.0. Type it in the vicerpf folder. [Open a command line](install-from-a-command-line.md#open-a-command-line) shows how.

In 0.9.9 an `.oiv` that also edits one of the game's own files stops with `an <add> without a source`. Unzip it and list the folder instead. Since 0.10.0, the `.oiv` works too.

| You see | It is |
|---|---|
| `vehicles.meta` and `.yft` files | an add-on car, van or bike |
| `.yft` files and no `vehicles.meta` | a car that replaces one of GTA V's. `gta5 addon` makes a new car with its body. Everything else is the GTA VI car's. Since 0.13.0. We tried three in the game: a four-door car, a two-door car and a motorbike. All three drive. [Car commands](gta5-car-commands.md#a-mod-that-replaces-a-car) has more. |
| `.ydd` and `.ytd` files | a ped, or only clothes for one |
| `.ymap` or `.ymap.xml` files, with `.ydr` or `.ybn` | a map |
| `.ydr` files, or the `.yft` of an object that can break, and no map | a prop or a building that the mod changes in GTA V. It becomes a new model at your spot, and GTA VI's own stay as they are. Since 0.20.0. Two boxes of our own, both `.ydr`, were seen in the game on larp. We haven't tried a `.yft` or someone else's mod there yet. [Map mods](gta5-maps.md#a-mod-that-only-changes-a-prop-or-a-building) has more. |
| only a `handling.meta` | handling |
| `.asi`, `.dll`, `.lua` or `.cs` | a script |

## What you lose

- **Cars, vans and bikes:** the sound, tuning parts, liveries and wraps. The new car has the tuning parts of the GTA VI car it's built on, but not its sound settings. The game gives it its default ones. We haven't checked what they sound like. For a new bike, the shop doesn't offer parts that have a model, like mudguards and exhausts. The lamps of cars and vans are much dimmer than on the game's own, and some stay dark.
- **Peds:** hats and glasses. Hair that is see-through in GTA V is cut along its strands, since 0.12.0. Before that it's solid. A cap logo has no see-through parts.
- **Maps:** see-through parts, decals, most lights, doors that open, sounds and water. Since 0.12.0, an interior gets plain ceiling lamps where the mod has a light under the ceiling. Since 0.14.0, rooms that are still dark get some too. Models that are GTA V's own aren't in the mod, so they're left out until you add them.
- **Weapons:** the finishes other than the normal one, glass and decals. The slide and other parts don't move when it fires. Sights and silencers are the GTA VI ones.
- **Handling:** the grip curve. The two games store it in different ways.

Each command says what it left out. Read that before you install.

## Before you start

- Look at the mod's license first. Many authors don't allow you to share a converted copy.
- A new car, ped or map needs [mod loader](mod-loader.md) v0.2.6 or newer. vicerpf 0.11.0 and newer get one that is new enough.
- Installing a car needs about 2 GB of free space, or 6 GB in 0.16.0 and older. The commands only read the game folder, they never change it.
- One converted map can be in the game at a time. All converted peds go in one pack.

## The commands

[Car commands](gta5-car-commands.md), [ped commands](gta5-ped-commands.md) and [map and model commands](gta5-map-commands.md) do one kind each and have every option.

### `vicerpf gta5 convert`

It takes a mod as you downloaded it: a `.zip`, `.rar`, `.7z`, `.oiv`, a `.rpf` that isn't encrypted, or a folder. It finds what is in it and makes a folder for each car, van, bike, map or handling. All peds go in one folder. Then it prints the command that puts it in the game. It needs a new, empty folder for `-o`. Since 0.19.0.

```bat
vicerpf gta5 convert "C:\Downloads\my car.rar" --game "C:\Games\GTA6" -o converted
```

`.rar` and `.7z` need the `tar` that Windows 11 has. To make only one thing of a mod, add `--pick` and its name.
