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
| Shader file, `.fxdb` | JSON | No |

## Options

- `--dds` writes textures as DDS with all their sizes.
- `--wav` writes sounds as WAV.
- `--join`, `--skeleton` and `--clip` are for people and animations. [Models](models.md) and [Animations](animations.md) show how to use them.

For one texture of a store, put its name after the store:

```bat
vicerpf convert "D:\Games\GTA6\<path>.ttpf\<texture>" -o "D:\converted"
```

## Read the last line

The last line counts each kind of file. It ends like this:

```text
0 entries not converted, 0 failed
```

*Not converted* means vicerpf has no other form for that kind of file. Use [`vicerpf extract`](browse-and-extract.md) to get it as it is. *Failed* means something went wrong, and the reason is above it.

## Limits

- Some textures have no PNG form, like cube maps and those with floating-point colors. They come out as DDS. Eight volume textures and one array don't convert.
- 2,045 sounds use two rare formats that don't convert.
- Hair on people is a simple stand-in.
- You get the most detailed version of a model, not the ones for far away.
