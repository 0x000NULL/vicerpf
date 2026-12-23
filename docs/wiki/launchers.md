# Launchers

Where mods go for each launcher, and how to tell vicerpf which one you use.

## The mods folder

| Launcher | Mods folder |
|---|---|
| VIctory | `%LOCALAPPDATA%\victory\mods`, or `%VICTORY_HOME%\mods` if you set `VICTORY_HOME` |
| larp | `%LOCALAPPDATA%\larp\mods` |
| darner | `%LOCALAPPDATA%\darner\mods`, or `%DARNER_HOME%\mods` if you set `DARNER_HOME` |
| VODKA | the `mods` folder next to `vodka.exe` |

You can paste a path like `%LOCALAPPDATA%\larp\mods` into the address bar of File Explorer.

You don't have to put mods there yourself. vicerpf does it.

## In the window

Since 0.10.0, the window asks **Which launcher do you play with?** when you open **Changes** the first time. It says **(found)** next to the ones it sees on your PC. For VODKA, a folder window opens. Pick the folder with `vodka.exe` in it. On Linux and macOS, type the folder and click **Use this folder** instead. It remembers your pick, and **Change** lets you pick another one.

In 0.9.9 and older the window uses VIctory's folder. For another launcher you start it from [a command line](install-from-a-command-line.md#open-a-command-line):

```bat
vicerpf gui "D:\Games\GTA6" --layer larp
```

## From a command line

Give the folder with `--mods`, or the launcher's name with `--layer`:

```bat
vicerpf mod list --mods "D:\VODKA\mods"
vicerpf mod list --layer larp
```

`--layer` knows `victory`, `larp`, `darner` and `vodka`. For `vodka` it needs `LARP_MODS_DIR` set to the mods folder, so `--mods` is easier.

## Another launcher

If yours isn't in the table, look on its page for where its mods folder is. Then give that folder with `--mods`. That works for the window too:

```bat
vicerpf gui "D:\Games\GTA6" --mods "D:\my-launcher\mods"
```

The launcher has to load `.dll` or `.asi` mods from that folder, because [the mod loader](mod-loader.md) is one. The loader has been run in the game under larp, VODKA and VIctory only.

## You make a launcher

[For launcher makers](../LAUNCHERS.md) shows how your launcher can install mods with vicerpf.
