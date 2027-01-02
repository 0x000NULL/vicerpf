# Weapons from GTA V

Give one of the game's guns the looks of a GTA V gun, with its pictures and its magazine.

Since 0.19.0. We tried it in the game with three: GTA V's pistol in the place of a pistol and two SMGs, its carbine in the place of a rifle and its pump shotgun in the place of a shotgun. They were in the hand the right way round, whole and with their colours, and full after a reload. We haven't tried firing them or a save yet.

Type the commands on this page in the vicerpf folder. [Open a command line](install-from-a-command-line.md#open-a-command-line) shows how.

Look at the mod's license first. Many authors don't allow you to share a converted copy.

Did you make the gun yourself in Blender? Then use [Your own gun](own-gun.md).

## Pick the gun to replace

The new gun only looks different. It keeps the old one's name, damage, sound and animations, so pick one of the same kind. Its trigger goes where the old one has it, so the grip is in the hand.

`--to` takes the name of the gun's model, like `w_pi_duke_01`. If the name is wrong, the command stops and prints a list of them.

Guns of the game share parts, so other guns can change too. The command names each of them and the parts.

## Put it in

Unpack the mod first and leave its files together. The command reads the gun's other files from the folder of the `.ydr`: `w_pi_pistol_hi.ydr`, `w_pi_pistol.ytd`, `w_pi_pistol+hi.ytd`, and `w_pi_pistol_mag1.ydr` with its own `.ytd` for the magazine.

```bat
vicerpf gta5 weapon w_pi_pistol.ydr --game "D:\Games\GTA6" --to w_pi_duke_01 -o my_pistol
```

It prints the number of triangles, the guns that change and what it left out. The game folder is only read.

Then [install the folder](how-a-mod-is-laid-out.md#build-and-install-it):

```bat
vicerpf mod check "D:\Games\GTA6" my_pistol
vicerpf mod install "D:\Games\GTA6" my_pistol --mods "%LOCALAPPDATA%\larp\mods"
```

The name and the author are in `my_pistol\vicerpf-mod.json`. You can change them there. The check warns about each new picture. That's fine here. The install writes about 520 MB, because it makes a copy of `data.rpf` and of `ttdb_props.ttpf`.

## Limits

- The new gun is one part. Its slide, bolt and trigger don't move when it fires.
- The new magazine moves in a reload only if the old gun has a magazine of its own. If the old gun uses another gun's magazine, that one stays. The command says so. The magazines of the shotguns `w_sg_fortune_01`, `w_sg_girardi_01` and `w_sg_goodwin_01` have no bone that a reload moves.
- Grips, stocks and other parts named after the old gun, like `w_ar_duke_01_pgrip_01`, are gone from the new one. Other guns that can take those parts lose them too. The command names those guns.
- Sights and silencers with another name are still the game's own. They go on the new gun's top and its muzzle, and so does the flash of a shot. We measured that in the files and haven't looked at it in the game yet.
- Lamps and grips with another name stay about where the old gun has them, so they can be a bit off on the new one. On a shorter gun they can be in front of it.
- The game draws the cartridges of a gun itself. They go inside the new gun, with a small gap round them, so you don't see them, near or far away. If there is no room for them in it, the command says so and they can show. We measured that in the files of every stock gun and haven't looked at it in the game yet. A launcher's stay where they were.
- Glass and decals don't come over.
- A gun with a palette gets its normal finish. The green, gold and other finishes don't come over.
- The flare gun `w_lr_flaregun_01` and the `w_lr_speargun` can't be replaced yet.
- It can't add a gun under a new name yet.

## The command

| Command | Use it for | Since |
|---|---|---|
| `vicerpf gta5 weapon` | A GTA V gun in the place of one of the game's guns | Since 0.19.0 |

`vicerpf gta5 weapon --help` prints its options. [The reference](../REFERENCE.md) has every detail.
