# Install a mod

How to put a mod somebody else made into your game with vicerpf's window, and how to take it out again.

You need [vicerpf](install.md), and the game already has to run in your launcher.

Since 0.10.0. The window of 0.9.9 and older can't install a mod's zip. There you use [the command line](install-from-a-command-line.md).

## Install it

1. Download the mod. Leave the `.zip` zipped.
2. Close the game.
3. Double-click `vicerpf.exe` and click **Changes**.
4. The first time, it asks **Which launcher do you play with?** Click yours. For VODKA, type the folder with `vodka.exe` in it and click **Use this folder**.
5. If it warns that the mod loader is missing, click **Download the mod loader**. The game needs it to open mods. You do this once for each launcher.
6. Click **Install a mod...** and pick the zip. You can also drop the zip anywhere in the window.
7. Wait until it says **Installed** and the mod's name. A big archive takes a while.
8. Start the game in your launcher like normal.

<!-- picture: window-install-a-mod | The Changes panel with the launcher picked and one mod installed -->

You can drop more than one zip. They're installed one after another, and that's their load order too, unless a mod asks for another place.

If it says the mod was not installed, the same line says why. Nothing in your game has changed then. [A mod doesn't work](mod-problems.md) has the messages.

## The mod is for another game version

The window tells you and asks what to do. Click **Cancel** and look for a newer version of the mod first. If there isn't one, you can click **Install it anyway**. It may not work, or the game may not start with it.

## Remove a mod

1. Close the game.
2. Open vicerpf and click **Changes**.
3. Click **Uninstall** next to the mod, under **Installed mods**.

Your game folder was never changed, so there's nothing to put back. When the last mod is gone, the game reads only its own files.

## Get a newer version of a mod

Install the new zip like the first one. It replaces the old version and keeps its place in the load order. If the mod is in the list twice after that, uninstall the old one.

## After a game update

A mod is built from the game's files. When the game changes, the mods have to be made again.

1. Get [the newest vicerpf](install.md#update-vicerpf).
2. Open it and click **Changes**.
3. Click **Redeploy all**.

Get [the newest mod loader](mod-loader.md#get-it) too.

If the game still stops when it starts, uninstall the mods one at a time until it runs. The last one you removed needs a new version from its author.

If the update is in a new folder, see [The game is in a new folder](install.md#the-game-is-in-a-new-folder).

## Use another launcher

Click **Change** next to the launcher's name, under **Installed mods**, and pick the other one. Each launcher has its own mods folder, so the mods you have in the first one stay there. Install them again for the second one.

## Which mods work

vicerpf takes these, as a zip or a folder:

- mods made with vicerpf
- ragetools packages, with a `mod.json`
- LML packages, with an `install.xml`
- forge9 packages, with a `mod.toml`

The window takes only the zip. For a folder use [the command line](install-from-a-command-line.md).

An `.asi` or `.lua` mod is for ViceHook. A package made for OpenIV is for an older game and doesn't work in GTA VI.
