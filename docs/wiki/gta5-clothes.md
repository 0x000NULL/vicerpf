# Clothes from GTA V

Give Jason or Lucia a top, trousers or shoes out of a GTA V clothes mod.

Since next. We wore a top, trousers and shoes in the game, and bits of skin came through the top. We changed how the piece moves after that. The change is only checked against the files.

Type the commands on this page in the vicerpf folder. [Open a command line](install-from-a-command-line.md#open-a-command-line) shows how.

Look at the mod's license first. Many authors don't allow you to share a converted copy.

## What it does

The new piece takes the place of one of the game's own garments. Everyone who wears that garment gets it, people on the street too.

The name of the GTA V file says what it is:

| File | What it is | Can it go in? |
|---|---|---|
| `jbib_` or `uppr_` | A top | Yes |
| `lowr_` | Trousers | Yes |
| `feet_` | Shoes | Yes |
| `hair_`, `head_`, `berd_`, `hand_`, `teef_`, `accs_`, `task_`, `decl_` and `p_` files | Hair, hats, glasses, masks, bags and other extras | No |

## Put it in

Unpack the mod first and leave its files together. The command reads the `.ytd` beside the `.ydd`.

```bat
vicerpf gta5 clothes jbib_000_u.ydd --game "D:\Games\GTA6" --into jason -o my_top
```

It prints the garment it replaces, the size of both and what will look wrong. The game folder is only read.

- `--into lucia` is for Lucia. You can also give the name of the garment to replace.
- If the `.ydd` has no bones, the command stops and says so. Give it the `.yft` of the GTA V ped the piece is for, like `--yft mp_m_freemode_01.yft`.
- If the `.ydd` is a whole ped, the command lists its tops, trousers and shoes. Pick one with `--piece jbib_003_u`.

Then [install the folder](how-a-mod-is-laid-out.md#build-and-install-it):

```bat
vicerpf mod check "D:\Games\GTA6" my_top
vicerpf mod init my_top --name "My top" --author me --game "D:\Games\GTA6"
vicerpf mod install "D:\Games\GTA6" my_top --mods "%LOCALAPPDATA%\larp\mods"
```

The install writes about 5.5 GB, because it makes a copy of `packs.rpf` and of a file with pictures. A top, trousers and shoes can go in together, each as a folder of its own.

Wear the garment in the game to see it.

## Limits

- The piece has one picture. A mod's other colors each need a folder of their own.
- The skin under the new piece is hidden, and the rest of the skin shows. It is worked out on a ped that stands still, so in some poses a bit of skin can come through loose cloth.
- Loose trousers made for a man can still let skin through on Lucia.
- Clothes on Lucia were only checked on the files. We haven't seen them in the game yet.
- A top that covers the fingers wasn't tried.
- The piece moves with the skin under it, not with the bones of the GTA V mod. A wide coat or a skirt doesn't swing by itself.
- Some garments hide no skin in the game, like the boots that `--into lucia` takes. There the skin stays, and the command says so.
- The skin on shorts and on `uppr_` tops is part of the mod's picture, so it doesn't match Jason's or Lucia's.
- A garment has one version tucked in and one hanging out, and one for each way to wear a hood or a zip. Only the one you name is replaced.
- A few garments have styles with a picture of their own. Those get the new shape but keep the old picture. The garments that `jason` and `lucia` stand for don't have that. [The reference](../REFERENCE.md) names the ones we found.
- It can't add a garment beside the game's own yet.

## The command

| Command | Use it for | Since |
|---|---|---|
| `vicerpf gta5 clothes` | A GTA V top, trousers or shoes in the place of one of the game's garments | Since next |

`vicerpf gta5 clothes --help` prints its options. [The reference](../REFERENCE.md) has every detail.
