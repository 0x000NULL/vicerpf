# Your own gun

Make a gun in Blender and put it in the place of one of the game's guns. You don't need a file from GTA V.

Since next. We tried it in the game with one pistol in the place of the Duke 1922 Pistol. It was in the hand, whole and with its colours, and full after a reload. We haven't tried firing it, the moving slide, a long gun or another stock gun yet.

Type the commands on this page in the vicerpf folder. [Open a command line](install-from-a-command-line.md#open-a-command-line) shows how.

## Pick the gun to replace

The new gun only looks different. It keeps the old one's name, damage, sound and animations, so pick one of the same kind and about the same size.

`--to` takes the name of the gun's model, like `w_pi_duke_01`. If the name is wrong, the command stops and prints a list of them.

## Make it in Blender

1. Build it in metres. A pistol is about 0.2 long.
2. Point the barrel along X, with the top of the gun up (Z).
3. Name the objects. The names tell vicerpf what each part is:

| Name | What it is | Do you need it? |
|---|---|---|
| `body` | Everything that doesn't move | Yes |
| `slide` | The part that moves back when it fires | No |
| `magazine` or `mag` | The part that comes out in a reload | No |
| `trigger` | The trigger. Its middle goes where the old gun's trigger is | Yes, or a `grip` |
| `grip` | An empty for the place of the hand. Leave it out when there is a `trigger` | No |
| `muzzle` | An empty at the end of the barrel, for the flash and a silencer. Without it they go to the middle of what is farthest in front | No |
| `sight` | An empty where an optic stands. Without it an optic goes on top of the gun | No |

- An object under one of these in the outliner belongs to it. So a front sight that is a child of `slide` moves with it.
- The place for the hand is near the top of the grip, not in its middle. On `w_pi_duke_01` it is 5.0 cm behind the middle of the trigger and 2.3 cm under it. An empty that is lower puts the gun too high. From left to right it goes in the middle of the gun, else the gun is that much to the side.
- It doesn't matter where the gun stands in Blender. The command moves it to the hand.
- A number at the end is fine, like `slide.001`. Two objects can have the same part.
- An object with another name is a fixed part of the body. The command names it.

For the colours, use a Principled BSDF with a plain color, or with pictures in Base Color, Roughness and Normal. Save the pictures as PNG and give the object a UV map.

## Export it

1. Click **File**, **Export**, **glTF 2.0**.
2. Pick **glTF Binary (.glb)** as the format.
3. Open **Data**, **Mesh** and tick **Apply Modifiers** if the gun has any.
4. Leave **Compression** off.

## Put it in

```bat
vicerpf weapon replace my_pistol.glb --game "D:\Games\GTA6" --to w_pi_duke_01 -o my_pistol
```

It prints the number of triangles, the guns that change and what it left out. Guns of the game share parts, so other guns can change too. The game folder is only read.

Then [install the folder](how-a-mod-is-laid-out.md#build-and-install-it):

```bat
vicerpf mod check "D:\Games\GTA6" my_pistol
vicerpf mod install "D:\Games\GTA6" my_pistol --mods "%LOCALAPPDATA%\larp\mods"
```

The check warns about each new picture. That's fine here. The install writes about 520 MB, because it makes a copy of `data.rpf` and of `ttdb_props.ttpf`.

## What it says

| Message | What to do |
|---|---|
| `no object is called body` | Name the main part `body`. The message lists the names you have. |
| `nothing says where the hand goes` | Name the trigger `trigger`, or add an empty called `grip` at the place the message says. |
| `is not a PNG` | Save the picture as PNG and export again. |
| `it has no UV map` | Give the object a UV map, or take the picture out of its material. |
| `warning: the gun is 1820.0 cm long` | A unit is a metre. Scale the gun and apply the scale. |
| `warning: ... Its barrel has to point along X` | Turn the gun. |
| `warning: the gun lies on its side` | Turn it around the barrel. |
| `warning: the gun points backwards` or `is upside down` | Its magazine is on the other side of the trigger than the old gun's. Turn it. A gun without a `trigger` doesn't get this one. |
| `no place was found where the new gun and its magazine cover them` | The game draws the cartridges itself, and they can show on this gun. Run the magazine up into the slide and make the grip about 5 cm from front to back. |

With a warning it still writes the folder. The others stop it.

## Limits

- The slide and the trigger move only if the old gun has its own. If not, they are fixed parts of the body, and the command says so.
- The magazine moves in a reload only if the old gun has a magazine of its own. If the old gun uses another gun's magazine, that one stays.
- Lamps and front grips stay about where the old gun has them, so they can be a bit off on the new one. On a shorter gun they can be in front of it.
- We measured the places of the flash, silencers and sights in the files and haven't looked at them in the game yet.
- From far away you get the same mesh as close up. So keep it light. Each part can have up to 65,535 triangles.
- The material is solid. Glass and see-through places aren't.
- Metal and plastic look the same for now. Only the roughness comes over.
- The flare gun `w_lr_flaregun_01` and the `w_lr_speargun` can't be replaced yet.
- It can't add a gun under a new name yet.

## The command

| Command | Use it for | Since |
|---|---|---|
| `vicerpf weapon replace` | Your own gun in the place of one of the game's guns | Since next |

`vicerpf weapon replace --help` prints its options. [The reference](../REFERENCE.md) has every detail.
