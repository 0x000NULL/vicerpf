# The mod loader

What `vicerpf_mods.dll` does, how to get it, and how to see if it works.

## What it does

vicerpf doesn't change the game's own archives. It writes changed copies into your mods folder. The mod loader sits in the same folder, and it makes the game open those copies in place of its own.

The game checks each archive's signature before it opens it, and a changed copy doesn't pass. So the loader turns that check off when it has to, in memory only. It doesn't change a file of the game. Without the loader the game doesn't use your mods.

It has nothing to do with ViceHook. You can use both.

## Get it

In the window, click **Player** or **Changes**. If the loader is missing, there's a warning with the button **Download the mod loader**.

From a command line:

```bat
vicerpf mod loader --mods "%LOCALAPPDATA%\larp\mods"
```

| Command | What it does |
|---|---|
| `vicerpf mod loader` | Downloads the mod loader, checks its hash and puts it in the mods folder. It asks first, `--yes` skips that. `--from` takes a loader file you already have. Since 0.20.0, it warns you before it replaces a loader it doesn't know, which can be a newer one. With `--yes` it still replaces it. |

You can also download `vicerpf_mods.dll` from [its releases](https://github.com/0x000NULL/vicerpf-modloader/releases) and put it in the mods folder yourself.

To get a newer one, run the same command again with the newest vicerpf.

Since 0.20.0, vicerpf gets mod loader 0.2.11, the newest one. 0.18.0 to 0.19.1 get 0.2.10. If you have one of those, get [the newest vicerpf](install.md#update-vicerpf) and run the command, or put 0.2.11 in by hand:

1. Close the game.
2. Download `vicerpf_mods.dll` from [the 0.2.11 release](https://github.com/0x000NULL/vicerpf-modloader/releases/tag/v0.2.11).
3. Put it in your mods folder, in place of the old one.

Don't run `vicerpf mod loader` from 0.18.0 to 0.19.1 after that. It puts 0.2.10 back. ViceHook's installer puts 0.2.11 over an older one too, since ViceHook 0.40.2. The installer of 0.40.1 leaves the new file alone. It says it's a build it doesn't know, and that's fine.

0.2.11 has two changes:

- It looks for the game folder in one more way, for launchers that run the game's `.exe` from another folder. Before that, the loader found your rebuilt archives there, but the game still opened its own. This is for VODKA Continued's Native renderer and for darner started from outside the game folder.
- It loads [a new loose `.ztyp`](loose-files.md#add-something-new).

If you don't need either of them, you can stay on 0.2.10.

## What's in the mods folder

| File or folder | What it is |
|---|---|
| `vicerpf_mods.dll` | The mod loader |
| `vicerpf_mods.log` | What the loader did the last time the game ran |
| `rpf` | The changed copies of the game's archives, and archives a mod adds |
| `loose` | Changed files that aren't in an archive |
| `vicerpf` | vicerpf's own list of your mods and their load order. Don't change it by hand. |

## Is it working?

Start the game, close it, and open `vicerpf_mods.log` in the mods folder with Notepad. These lines are good:

- `vicerpf_mods: 1 rebuilt files under`: it found your mods. The number is how many changed archives there are.
- `archive signature check off at`: the game will open them. `archive signature check already off` and `signature check left on` are fine too.
- `open`, and under it a line with `->`: the game asked for its own file and got yours.
- `the game opens its files from`: since 0.2.11, only with some launchers. It names the folder the loader took for the game's.

If there's no log at all, the loader didn't start. Check that the DLL is in the mods folder of the launcher you play with. [A mod doesn't work](mod-problems.md#what-the-loaders-log-says) has the bad lines.

## Where it has been tried

It has run in the game under larp, VODKA and VIctory. Under darner, one person told us it loads their mods. Nobody on this project has run it in the game there yet.

Under Coroq 1.5.1 it has loaded one loose file in the game, and a test build has loaded one rebuilt archive. You need mod loader 0.2.7 or newer there. [Launchers](launchers.md#coroq) has the steps and what hasn't been tried.

Mod loader 0.2.11 ran once under larp and once under VODKA 0.8.1, on copied saves. [Tested in the game](tested-in-game.md#each-kind-of-change) has what we saw. Those two launchers don't need the new way to find the game folder. We only checked that one with a test program that stands in for the game. We haven't run it with VODKA Continued or with darner. The person who reported the problem ran their own version of the fix in VODKA Continued's Native renderer, and ours has more on top. If your mods still do nothing there, please send the whole `vicerpf_mods.log` in [an issue](https://github.com/0x000NULL/vicerpf-modloader/issues).

On larp-more-better, a rebuilt archive needs mod loader 0.2.8 or newer. With 0.2.7 the game stops there before the start screen. We haven't run it there ourselves. The person who added it did, with builds made on the way to 0.2.8.

On larp-more-better 0.9.1, 0.2.8 isn't enough. With a rebuilt archive the game stops there with an error. Mod loader 0.2.10 changes how those archives are opened on 0.9.1. We only checked that outside the game, and nobody has run 0.2.10 on 0.9.1 yet, so we don't know if it's enough. 0.2.11 has the same change, and we haven't run it there either. vicerpf 0.18.0 to 0.19.1 get 0.2.10, so run `vicerpf mod loader` again. 0.17.1 gets 0.2.8. If the game still stops for you, please send the whole `vicerpf_mods.log` in [an issue](https://github.com/0x000NULL/vicerpf-modloader/issues).

0.2.10 has only run in the game under larp, on copied saves. We haven't run 0.2.10 or 0.2.11 on Coroq or on larp-more-better. If rebuilt files stop working on Coroq or larp-more-better 0.8.1, go back to 0.2.8 and please send the log. If you don't use larp-more-better 0.9.1 and don't need what's new in 0.2.11, you can stay on 0.2.8. There is no 0.2.9 to download.
