# Install and update vicerpf

How to get vicerpf on your PC, what its first start does, and how to get a newer version.

## What you need

- Windows 10 or 11. There are builds for Linux and macOS too.
- GTA VI for Xbox Series, version 1.0.2.1. That's the folder with `game_scarlett_master.exe` in it.

vicerpf reads the keys from your own copy of the game. It doesn't come with any game files.

## Install it

1. Go to the [releases](https://github.com/0x000NULL/vicerpf/releases/latest) and download the zip for your PC.
2. Right-click it and click **Extract All**.
3. Open the folder you get, and the one inside it.
4. Double-click `vicerpf.exe`.
5. When it asks, pick your game folder. It remembers it.

There is no setup to run. To remove vicerpf, uninstall your mods first, then delete the folder. Its name list and settings are in `%LOCALAPPDATA%\vicerpf`. Delete that too.

| Your computer | File |
|---|---|
| Windows, most PCs | `vicerpf-v<version>-windows-x64.zip` |
| Windows on ARM | `vicerpf-v<version>-windows-arm64.zip` |
| Linux | `vicerpf-v<version>-linux-x64.tar.gz` or `-linux-arm64.tar.gz` |
| Mac | `vicerpf-v<version>-macos-arm64.tar.gz` for Apple chips, `-macos-x64.tar.gz` for Intel |

If Windows shows a blue warning, read [Check your download](check-your-download.md) first.

## The first start

The game's archives store a number for each file, not its name. vicerpf can make a list of the names from your game. You only need it to look for files and to change them. To install a mod you can skip it.

With no list yet, the window asks at the top:

| Button | What it does |
|---|---|
| **Build it from the game's files** | Makes the list from your own files. It downloads nothing. |
| **Build it and add ViceViewerVI's list** | Also downloads a public name list from GitHub, from the ViceViewerVI project. More files have a name then. |

With the second one, nearly all the names were there after about 5 minutes on a fast PC. You do this once. Until then files show as codes. You can go on working, and even install a mod.

Click **Show them** when the line says that new names are ready. With the second button, vicerpf then looks for the last few names, and **Show them** comes back once when it has them.

Closing the window stops it. If you hadn't seen **Show them** yet, click the same button again next time. If you had, only the last few names are missing, and the window doesn't ask again. To get them, click **Tools**, then **Build name list**. That makes the whole list again, which took about 9 minutes on our PC.

If it can't make the list, the line says why. Click the button again.

In 0.19.1 and older, vicerpf starts the list by itself, with the public list in it. There's also a black window there. Leave it open, because vicerpf closes when you close it. Since next, the black window only shows for a moment, when you double-click `vicerpf.exe`.

## Update vicerpf

Nothing checks for updates by itself. You can look at the [releases](https://github.com/0x000NULL/vicerpf/releases/latest), or ask vicerpf:

1. Open the vicerpf folder. Click the address bar, type `cmd` and press Enter.
2. Type `vicerpf update` and press Enter.
3. If there's a newer version, it asks before it downloads. Type `y`.
4. Close vicerpf. Unpack the new zip like the first time.
5. Use the `vicerpf.exe` in the new folder, and delete the old folder. Since next, the window is a second file, `vicerpf-app.exe`. Keep both in that folder.

Your mods, your game folder pick and your name list stay. They aren't in the vicerpf folder.

| Command | What it does |
|---|---|
| `vicerpf update` | Says if a newer vicerpf is out. If you say yes, it downloads it, checks its hash and saves it in the folder you're in. It doesn't replace the vicerpf you have. |

## The game is in a new folder

vicerpf keeps opening the folder you picked first, as long as it's there. To pick another one:

1. Close vicerpf.
2. Paste `%LOCALAPPDATA%\vicerpf` into the address bar of a File Explorer window and press Enter.
3. Delete `app.json` and `gui-folder.txt` there. Versions up to 0.19.1 only have the second one.
4. Start vicerpf. It asks for the folder again.
